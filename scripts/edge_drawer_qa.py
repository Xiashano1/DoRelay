"""Native edge drawer integration QA on a never-activated Windows desktop.

Uses only synthetic tasks in an isolated temporary database; the real pointer
and all user windows remain untouched. The drawer's explicit QA-only cursor
message substitutes pointer coordinates, while actual WM_TIMER/WM_LBUTTON*
messages, native geometry, GDI painting, SQLite and host IPC are exercised.
"""
from pathlib import Path
from contextlib import closing
import ctypes
import datetime as dt
import json
import os
import sqlite3
import struct
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import uuid

import psutil
import win32api
import win32con as C
import win32event
import win32gui
import win32process
import win32service
import win32ui
from PIL import Image, ImageDraw

from current_build import build_dir

# Match physical coordinates used by native WM_* screen messages at non-100% DPI.
try:
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except AttributeError:
    pass
ROOT = Path(__file__).resolve().parents[1]
DIST = Path(os.environ.get("DORELAY_QA_DIST", str(build_dir(ROOT))))
APP, MCP = DIST / "dorelay.exe", DIST / "dorelay-mcp.exe"
OUT = ROOT / "test-out" / DIST.name.replace("v","edge-v",1)
CLASS_NAME = "DoRelayEdgeDrawerV1"
CURSOR_QA = C.WM_APP + 220
DESK_NAME = "DoRelay_EdgeQA_" + uuid.uuid4().hex
DESK = win32service.CreateDesktop(
    DESK_NAME,
    0,
    C.DESKTOP_CREATEWINDOW | C.DESKTOP_CREATEMENU | C.DESKTOP_READOBJECTS |
    C.DESKTOP_WRITEOBJECTS | C.DESKTOP_ENUMERATE,
    None,
)
HANDLES = []
TODAY = dt.date.today().isoformat()
TOMORROW = (dt.date.today() + dt.timedelta(days=1)).isoformat()


def launch(args, env):
    si = win32process.STARTUPINFO()
    si.lpDesktop = DESK_NAME
    h, ht, pid, _ = win32process.CreateProcess(
        str(APP), subprocess.list2cmdline([str(APP), *args]), None, None,
        False, 0, env, str(ROOT), si,
    )
    ht.Close()
    HANDLES.append(h)
    return pid, h


def windows():
    return [
        h for h in DESK.EnumDesktopWindows()
        if win32gui.GetClassName(h) == CLASS_NAME
    ]


def drawer():
    found = windows()
    assert len(found) <= 1, "Duplicate drawer HWNDs"
    return found[0] if found else None


def wait(predicate, label, seconds=9):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.045)
    seen = [(h, win32gui.IsWindowVisible(h), win32gui.GetWindowRect(h)) for h in windows()]
    raise AssertionError(f"Timed out: {label}; QA window state: {seen}")


def pref(db, key):
    with closing(sqlite3.connect(db)) as con:
        row = con.execute("select value from app_preferences where key=?", (key,)).fetchone()
        return row[0] if row else None


def task_done(db):
    with closing(sqlite3.connect(db)) as con:
        return con.execute("select done from tasks where title='Drawer QA today'").fetchone()[0]


def change_prefs(db, env, values):
    # Preference changes normally signal the host via IPC. An isolated MCP
    # write generates the identical notification without reproducing Rust's hash.
    with closing(sqlite3.connect(db)) as con:
        con.executemany(
            "insert into app_preferences(key,value) values(?,?) "
            "on conflict(key) do update set value=excluded.value",
            values.items(),
        )
        con.commit()
    mcp_add(env, "QA preference-notification fixture", TOMORROW)


def mcp_add(env, title, date):
    messages = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "clientInfo": {"name": "edge-qa", "version": "1"}, "capabilities": {}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "add_task", "arguments": {"title": title, "date": date}}},
    ]
    p = subprocess.Popen([str(MCP)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, text=True, encoding="utf-8",
                         creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        for request in messages:
            p.stdin.write(json.dumps(request) + "\n")
            p.stdin.flush()
            if "id" not in request:
                continue
            while True:
                line = p.stdout.readline()
                assert line, "MCP exited early"
                result = json.loads(line)
                if result.get("id") == request["id"]:
                    assert "result" in result and not result["result"].get("isError"), result
                    break
        p.stdin.close()
        assert p.wait(timeout=5) == 0
    finally:
        if p.poll() is None:
            p.kill()
            p.wait(timeout=5)


def packed(x, y):
    return (round(x) & 65535) | ((round(y) & 65535) << 16)


def ptr(hwnd, x, y, held=0):
    # QA-only message never changes physical cursor position.
    win32gui.PostMessage(hwnd, CURSOR_QA, held, packed(x, y))


def dpi(hwnd):
    try:
        return (ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(int(hwnd))) or 96)/96
    except AttributeError:
        return 1.0


def pos(hwnd, logical_x, logical_y):
    scale = dpi(hwnd)
    return round(logical_x * scale), round(logical_y * scale)


def click(hwnd, logical_x, logical_y):
    x, y = pos(hwnd, logical_x, logical_y)
    sx, sy = win32gui.ClientToScreen(hwnd, (x, y))
    ptr(hwnd, sx, sy)
    win32gui.PostMessage(hwnd, C.WM_MOUSEMOVE, 0, packed(x, y))
    time.sleep(.09)
    ptr(hwnd, sx, sy, 1)
    win32gui.PostMessage(hwnd, C.WM_LBUTTONDOWN, C.MK_LBUTTON, packed(x, y))
    time.sleep(.065)
    ptr(hwnd, sx, sy, 2)
    win32gui.PostMessage(hwnd, C.WM_LBUTTONUP, 0, packed(x, y))


def rect(hwnd):
    return win32gui.GetWindowRect(hwnd)


def region_box(hwnd):
    # New implementation holds the native HWND at invariant full size while
    # its real Win32 region clips away off-monitor pixels. Read that region's
    # bounding box rather than confusing raw HWND bounds with visible extent.
    gdi=ctypes.windll.gdi32
    gdi.CreateRectRgn.restype=ctypes.c_void_p
    h=gdi.CreateRectRgn(0,0,0,0)
    if not h:return None
    try:
        rg=ctypes.c_void_p(h)
        result=ctypes.windll.user32.GetWindowRgn(ctypes.c_void_p(int(hwnd)),rg)
        if result==0:return None
        box=(ctypes.c_long*4)()
        kind=gdi.GetRgnBox(rg,ctypes.byref(box))
        return tuple(box) if kind in (2,3) else (0,0,0,0)
    finally:gdi.DeleteObject(ctypes.c_void_p(h))


def visible_rect(hwnd):
    l,t,r,b=rect(hwnd)
    local=region_box(hwnd)
    if local is None:return l,t,r,b
    x,y,xx,yy=local
    return (l+x,t+y,l+xx,t+yy)


def expanded(hwnd):
    if not win32gui.IsWindowVisible(hwnd):
        return False
    l,t,r,b = visible_rect(hwnd)
    wl,wt,wr,wb=rect(hwnd)
    return min(r-l,b-t)>120*dpi(hwnd) and abs((r-l)-(wr-wl))<=2 and abs((b-t)-(wb-wt))<=2


def thin(hwnd):
    if not win32gui.IsWindowVisible(hwnd):
        return False
    l,t,r,b = visible_rect(hwnd)
    return (min(r-l,b-t) <= max(5*dpi(hwnd), 6)
            and max(r-l,b-t) <= round(116*dpi(hwnd)))


def dimensions(hwnd):
    if not win32gui.IsWindowVisible(hwnd):
        return (0,0)
    l,t,r,b=visible_rect(hwnd)
    return (r-l,b-t)


def rounded_region(hwnd):
    gdi=ctypes.windll.gdi32
    user=ctypes.windll.user32
    gdi.CreateRectRgn.restype=ctypes.c_void_p
    rg=gdi.CreateRectRgn(0,0,0,0)
    assert rg, "Could not allocate region"
    try:
        handle=ctypes.c_void_p(int(hwnd))
        region=ctypes.c_void_p(rg)
        result=user.GetWindowRgn(handle,region)
        assert result in (2,3),f"Missing native rounded clipping region: {result}"
        w,h=dimensions(hwnd)
        included=lambda x,y: bool(gdi.PtInRegion(region,x,y))
        assert included(w//2,h//2),"Window center clipped unexpectedly"
        corners=[included(0,0),included(w-1,0),included(0,h-1),included(w-1,h-1)]
        assert not all(corners),f"No actual corner clipped: {corners}"
        print("PASS actual rounded HWND region",corners,flush=True)
    finally:
        gdi.DeleteObject(ctypes.c_void_p(rg))


def clipping_mask(hwnd,w,h):
    """Use exact native region rectangles, not drawn/fabricated corner styling."""
    gdi=ctypes.windll.gdi32
    gdi.CreateRectRgn.restype=ctypes.c_void_p
    region=gdi.CreateRectRgn(0,0,0,0)
    assert region
    rg=ctypes.c_void_p(region)
    try:
        result=ctypes.windll.user32.GetWindowRgn(ctypes.c_void_p(int(hwnd)),rg)
        assert result in (2,3),("Native clip region unavailable",result)
        size=gdi.GetRegionData(rg,0,None)
        assert size>=32,"Invalid native region data"
        raw=ctypes.create_string_buffer(size)
        assert gdi.GetRegionData(rg,size,raw)==size
        header_size,_,n,_,_,_,_,_=struct.unpack_from("<IIIIiiii",raw.raw)
        assert header_size>=32 and header_size+n*16<=size
        mask=Image.new("L",(w,h),0)
        draw=ImageDraw.Draw(mask)
        for i in range(n):
            l,t,r,b=struct.unpack_from("<iiii",raw.raw,header_size+i*16)
            if l<r and t<b:
                draw.rectangle((l,t,r-1,b-1),fill=255)
        return mask
    finally:
        gdi.DeleteObject(rg)


def capture_on_desktop(hwnd,name,allow_flat=False):
    # PrintWindow targets the QA HWND only, not the screen or active desktop.
    # Switching thread association is not switching or activating input desktops.
    hdc=None;source=None;mem=None;bitmap=None
    try:
        DESK.SetThreadDesktop()
        l,t,r,b=rect(hwnd);w,h=r-l,b-t
        if not w or not h:return None
        mask=clipping_mask(hwnd,w,h)
        hdc=win32gui.GetWindowDC(hwnd)
        source=win32ui.CreateDCFromHandle(hdc)
        mem=source.CreateCompatibleDC()
        bitmap=win32ui.CreateBitmap()
        bitmap.CreateCompatibleBitmap(source,w,h)
        mem.SelectObject(bitmap)
        # PrintWindow synchronously asks the destination HWND to render.
        result=ctypes.windll.user32.PrintWindow(
            ctypes.c_void_p(int(hwnd)),ctypes.c_void_p(mem.GetSafeHdc()),2)
        assert result, "Native PrintWindow did not render QA window"
        image=Image.frombuffer("RGB",(w,h),bitmap.GetBitmapBits(True),"raw","BGRX",0,1)
        if not allow_flat:
            assert len(image.getcolors(w*h) or [])>8,"QA HWND rendered flat/blank"
        OUT.mkdir(parents=True,exist_ok=True)
        path=OUT/(name+".png")
        image.putalpha(mask)
        bounds=mask.getbbox()
        assert bounds,"No visible native region to capture"
        image=image.crop(bounds)
        image.save(path)
        print("CAPTURE",path, image.size,flush=True)
        return path
    finally:
        if mem is not None:mem.DeleteDC()
        if bitmap is not None:win32gui.DeleteObject(bitmap.GetHandle())
        if hdc:win32gui.ReleaseDC(hwnd,hdc)


def capture(hwnd,name,allow_flat=False):
    assert hwnd in windows(),"Refusing screenshot of non-QA window"
    result=[]; errors=[]
    def worker():
        try:result.append(capture_on_desktop(hwnd,name,allow_flat))
        except BaseException as e:errors.append(e)
    t=threading.Thread(target=worker,daemon=True)
    t.start();t.join(5)
    assert not t.is_alive(),"QA PrintWindow timed out"
    if errors:raise errors[0]
    return result[0]


def frame_stats(start,first,last,frames):
    # These are observable HWND extent changes, not GPU/DWM present timing.
    gaps=[b[0]-a[0] for a,b in zip(frames,frames[1:])]
    ordered=sorted(gaps)
    return {
        "first_ms":round(1000*(first-start),1),
        "full_ms":round(1000*(last-start),1),
        "travel_ms":round(1000*(last-first),1),
        "distinct_intermediate_frames":len(frames),
        "median_extent_gap_ms":round(statistics.median(gaps),1) if gaps else None,
        "p95_extent_gap_ms":round(ordered[min(len(ordered)-1,int(len(ordered)*.95))],1) if gaps else None,
        "max_extent_gap_ms":round(max(gaps),1) if gaps else None,
    }


def watch_expansion(hwnd,point,animate,side=3):
    initial=dimensions(hwnd)
    first=None
    start=time.perf_counter()
    ptr(hwnd,*point)
    deadline=start+6
    intermediate=[]
    perpendicular=1 if side in (1,2) else 0
    expected=round((382 if perpendicular==1 else 344)*dpi(hwnd))
    while time.perf_counter()<deadline:
        now=time.perf_counter()
        size=dimensions(hwnd)
        if first is None and size!=initial:first=now
        if size==(round(344*dpi(hwnd)),round(382*dpi(hwnd))):
            if animate:
                assert intermediate, "Animation enabled but no intermediate native geometry sampled"
                assert all(abs(size[perpendicular]-expected)<=2 for _,size in intermediate
                           if size[1-perpendicular]>=round(18*dpi(hwnd))),(
                    "Perpendicular dimension changed during slide",intermediate,expected)
            else:
                assert not intermediate, ("Reduced motion still animated",intermediate)
            assert first is not None
            assert first-start<0.5,"Hover approach took more than 500ms to respond"
            stats=frame_stats(start,first,now,intermediate)
            print("PASS expansion geometry", "animated" if animate else "instant",stats,flush=True)
            time.sleep(.065)
            return stats
        if size!=initial and size!=(0,0) and not thin(hwnd):
            raw=rect(hwnd)
            assert (raw[2]-raw[0],raw[3]-raw[1])==(round(344*dpi(hwnd)),round(382*dpi(hwnd))),("Native card resized during expansion",raw)
            if not intermediate or size!=intermediate[-1][1]:
                intermediate.append((round(1000*(now-start),2),size))
        time.sleep(.002)
    raise AssertionError("Drawer never fully expanded")


def watch_collapse(hwnd,full_hide=False,side=3,animate=True):
    wait(lambda:dimensions(hwnd)==(round(344*dpi(hwnd)),round(382*dpi(hwnd))),"full extent before collapse")
    time.sleep(.065)
    start_size=dimensions(hwnd)
    start=time.perf_counter()
    away(hwnd)
    first=None
    intermediate=[]
    perpendicular=1 if side in (1,2) else 0
    while time.perf_counter()-start<6:
        now=time.perf_counter()
        size=dimensions(hwnd)
        if size!=start_size and first is None:first=now
        if (size==(0,0) if full_hide else thin(hwnd)):
            assert first is not None
            if animate:
                assert intermediate,"No intermediate collapse dimensions sampled"
                assert all(abs(dim[perpendicular]-start_size[perpendicular])<=2 for _,dim in intermediate
                           if dim[1-perpendicular]>=round(18*dpi(hwnd))),(
                    "Collapse changes perpendicular size",intermediate)
            else:assert not intermediate,("Reduced-motion collapse animated",intermediate)
            stats=frame_stats(start,first,now,intermediate)
            print("PASS collapse geometry", "animated" if animate else "instant",stats,flush=True)
            return stats
        if size!=start_size and size!=(0,0) and not thin(hwnd):
            raw=rect(hwnd)
            assert (raw[2]-raw[0],raw[3]-raw[1])==start_size,("Native card resized during collapse",raw)
            if not intermediate or size!=intermediate[-1][1]:
                intermediate.append((round(1000*(now-start),2),size))
        time.sleep(.002)
    raise AssertionError("Drawer did not collapse")


def center(hwnd):
    l,t,r,b = visible_rect(hwnd)
    return (l+r)//2,(t+b)//2


def workarea(hwnd):
    mon = win32api.MonitorFromPoint(center(hwnd), C.MONITOR_DEFAULTTONEAREST)
    return win32api.GetMonitorInfo(mon)["Work"]


def away(hwnd):
    l,t,r,b = workarea(hwnd)
    wl,wt,wr,wb = rect(hwnd)
    # Farthest corner from the panel; move well inside work area.
    xc,yc = center(hwnd)
    x = r-32 if xc < (l+r)//2 else l+32
    y = b-32 if yc < (t+b)//2 else t+32
    ptr(hwnd,x,y)
    return x,y


def pin(hwnd):
    time.sleep(.23)  # Do not click while the native slide is still settling.
    l,t,r,b = rect(hwnd)
    click(hwnd, (r-l)/dpi(hwnd)-25, 24)


def drag(hwnd, side, db):
    assert expanded(hwnd)
    lx,ly = pos(hwnd, 35, 25)
    sx,sy = win32gui.ClientToScreen(hwnd, (lx,ly))
    l,t,r,b = workarea(hwnd)
    w,h = rect(hwnd)[2]-rect(hwnd)[0],rect(hwnd)[3]-rect(hwnd)[1]
    # Desired panel origin touches the target work-area edge.
    # Mouse anchor stays 35px,25px inside title bar.
    if side == 1:
        tx,ty = l+lx,(t+b-h)//2+ly
    elif side == 2:
        tx,ty = r-w+lx,(t+b-h)//2+ly
    elif side == 3:
        tx,ty = l+(r-l-w)//3+lx,t+ly
    else:
        tx,ty = (l+r-w)//2+lx,(t+b-h)//2+ly
    ptr(hwnd,sx,sy,1)
    win32gui.PostMessage(hwnd,C.WM_LBUTTONDOWN,C.MK_LBUTTON,packed(lx,ly))
    time.sleep(.10)
    for fraction in (0.24,0.5,0.76,1):
        x=round(sx+(tx-sx)*fraction)
        y=round(sy+(ty-sy)*fraction)
        ptr(hwnd,x,y,1)
        # Coordinates are recalculated against live window origin.
        cx,cy=win32gui.ScreenToClient(hwnd,(x,y))
        win32gui.PostMessage(hwnd,C.WM_MOUSEMOVE,C.MK_LBUTTON,packed(cx,cy))
        time.sleep(.10)
    # Hover magnet persists across separate entry/exit thresholds. Move in
    # from outside the threshold, hold capture, then release while biased.
    if side:
        scale=dpi(hwnd)
        def move_gap(logical):
            off=round(logical*scale)
            x,y=tx,ty
            if side==1:x+=off
            elif side==2:x-=off
            else:y+=off
            ptr(hwnd,x,y,1)
            cx,cy=win32gui.ScreenToClient(hwnd,(x,y))
            win32gui.PostMessage(hwnd,C.WM_MOUSEMOVE,C.MK_LBUTTON,packed(cx,cy))
            time.sleep(.18)
            wl,wt,wr,wb=rect(hwnd)
            distance={1:wl-l,2:r-wr,3:wt-t}[side]
            return distance/scale,(x,y)
        distance,_=move_gap(64)
        assert distance>=50,("Magnet did not exit at 64 logicalpx",side,distance)
        distance,_=move_gap(20)
        assert distance<=9,("Magnet did not settle before release",side,distance)
        distance,_=move_gap(40)
        assert distance<26,("Magnet hysteresis failed",side,distance)
        distance,_=move_gap(64)
        assert distance>=50,("Magnet hysteresis exit failed",side,distance)
        distance,(tx,ty)=move_gap(20)
        assert distance<=9,("Magnet re-entry failed",side,distance)
        print("PASS magnetic preview and hysteresis",side,round(distance,1),flush=True)
        if side==3:capture(hwnd,"snap-candidate-en-light")
    ptr(hwnd,tx,ty,2)
    cx,cy=win32gui.ScreenToClient(hwnd,(tx,ty))
    win32gui.PostMessage(hwnd,C.WM_LBUTTONUP,0,packed(cx,cy))
    wait(lambda:pref(db,"edge_placement_side")==side,f"snap side {side}")
    wait(lambda:expanded(hwnd),f"expanded after snap side {side}")
    time.sleep(.20) # magnetic release settles to exact edge in 150ms
    wl,wt,wr,wb=rect(hwnd)
    delta = {0:0,1:abs(wl-l),2:abs(wr-r),3:abs(wt-t)}[side]
    assert delta <= max(3*dpi(hwnd),4), (side,rect(hwnd),(l,t,r,b))
    print("PASS snap and persistence",side,rect(hwnd),flush=True)


def extreme_drag(hwnd,db,side,corner=None):
    # Move all the way to one physical pixel inside the monitor edge rather
    # than aligning the card itself to the edge. This deliberately overshoots
    # the raw panel rect by hundreds of pixels, reproducing the user's issue.
    assert expanded(hwnd)
    mon=win32api.MonitorFromWindow(hwnd,C.MONITOR_DEFAULTTONEAREST)
    ml,mt,mr,mb=win32api.GetMonitorInfo(mon)["Monitor"]
    l,t,r,b=workarea(hwnd)
    lx,ly=pos(hwnd,35,25)
    sx,sy=win32gui.ClientToScreen(hwnd,(lx,ly))
    if side==1:edge=(ml+1,(mt+mb)//2)
    elif side==2:edge=(mr-1,(mt+mb)//2)
    else:edge=((ml+mr)//2,mt+1)
    ptr(hwnd,sx,sy,1)
    win32gui.PostMessage(hwnd,C.WM_LBUTTONDOWN,C.MK_LBUTTON,packed(lx,ly))
    time.sleep(.10)
    def move(x,y):
        ptr(hwnd,x,y,1)
        cx,cy=win32gui.ScreenToClient(hwnd,(x,y))
        win32gui.PostMessage(hwnd,C.WM_MOUSEMOVE,C.MK_LBUTTON,packed(cx,cy))
        time.sleep(.12)
    for k in (.25,.55,.8,1):
        move(round(sx+(edge[0]-sx)*k),round(sy+(edge[1]-sy)*k))
    if corner=="bottom_right":final=(mr-1,mb-1)
    elif corner=="top_left":final=(ml+1,mt+1)
    elif corner=="top_right":final=(mr-1,mt+1)
    else:final=edge
    if final!=edge:
        for k in (.3,.65,1):
            move(round(edge[0]+(final[0]-edge[0])*k),
                 round(edge[1]+(final[1]-edge[1])*k))
    ptr(hwnd,*final,held=2)
    cx,cy=win32gui.ScreenToClient(hwnd,final)
    win32gui.PostMessage(hwnd,C.WM_LBUTTONUP,0,packed(cx,cy))
    wait(lambda:pref(db,"edge_placement_side")==side,
         f"signed overshoot side {side}, corner={corner}")
    # Snap animation may still be settling. Persisted coords must be the
    # exact final anchored placement, and eventually the HWND must match.
    def settled():
        wl,wt,wr,wb=rect(hwnd)
        expected={1:wl==l,2:wr==r,3:wt==t}[side]
        return (expected and (wl,wt)==(pref(db,"edge_placement_x"),pref(db,"edge_placement_y")))
    wait(settled,f"extreme snap exact geometry {side}/{corner}")
    print("PASS extreme screen-edge drag",side,corner,final,rect(hwnd),flush=True)


def animation_modes(hwnd,db,env,approach):
    # Isolated persisted rows simulate the preferences requested by native
    # Settings. Check read-back and actual native travel, not just toggles.
    reports={}
    for speed in (0,1,2,3):
        change_prefs(db,env,{"animation_speed":speed,"reduced_motion":0 if speed else 1})
        time.sleep(.12) # host receives the same ordinary IPC change event
        assert pref(db,"animation_speed")==speed
        opened=watch_expansion(hwnd,approach,speed!=0)
        closed=watch_collapse(hwnd,full_hide=True,animate=speed!=0)
        reports[speed]=(opened,closed)
        print("PASS animation_mode",speed,opened,closed,flush=True)
    for direction in (0,1):
        travel=[reports[s][direction]["travel_ms"] for s in (0,1,2,3)]
        assert travel[0]<=5 and travel[1]>15 and travel[2]>travel[1]+15 and travel[3]>travel[2]+15,(
            "Expected increasing off/fast/medium/slow travel",direction,travel)
    print("PASS animation speed ordering",reports,flush=True)
    # Slow mode allows enough time to re-enter an in-flight collapsing
    # drawer. Verify reversal shares the current extent, not a new animation
    # starting at zero or a sudden jump to its expanded state.
    watch_expansion(hwnd,approach,True)
    full=dimensions(hwnd)[1]
    away(hwnd)
    start=time.perf_counter()
    initial=None
    while time.perf_counter()-start<3:
        h=dimensions(hwnd)[1]
        if .40*full<h<.75*full:
            initial=h
            ptr(hwnd,*approach)
            break
        time.sleep(.002)
    assert initial is not None,"Did not intercept slow collapse mid-flight"
    heights=[initial]
    deadline=time.perf_counter()+4
    while time.perf_counter()<deadline:
        h=dimensions(hwnd)[1]
        assert h>0,"Slow reversal unexpectedly closed completely"
        if h!=heights[-1]:heights.append(h)
        if h==full:break
        time.sleep(.002)
    assert heights[-1]==full and min(heights)<initial,("Did not reverse smoothly",heights)
    assert max(abs(a-b) for a,b in zip(heights,heights[1:]))<.45*full,(
        "Unexpected full-size animation jump",heights)
    print("PASS slow mid-collapse reversal",heights,flush=True)
    pin(hwnd);wait(lambda:pref(db,"edge_pinned")==1,"pin after reversal")
    away(hwnd);time.sleep(.75)
    assert expanded(hwnd),"Pinned after reversal did not hold"
    pin(hwnd);wait(lambda:pref(db,"edge_pinned")==0,"unpin after reversal")
    watch_collapse(hwnd,full_hide=True,animate=True)
    # Legacy database had only reduced_motion. Removing the new row tests
    # actual fallback instead of merely setting matching modern values.
    with closing(sqlite3.connect(db)) as con:
        con.execute("delete from app_preferences where key='animation_speed'")
        con.execute("insert into app_preferences(key,value) values('reduced_motion',1) "
                    "on conflict(key) do update set value=1")
        con.commit()
    mcp_add(env,"QA legacy preference notification",TOMORROW)
    time.sleep(.15)
    watch_expansion(hwnd,approach,False)
    watch_collapse(hwnd,full_hide=True,animate=False)
    print("PASS legacy reduced_motion fallback",flush=True)


def measure_idle(pid):
    process = psutil.Process(pid)
    mem = process.memory_info()
    cpu0 = process.cpu_times().user + process.cpu_times().system
    started = time.perf_counter()
    time.sleep(2.0)
    cpu1=process.cpu_times().user + process.cpu_times().system
    elapsed=time.perf_counter()-started
    print(f"Drawer host idle RSS={mem.rss/1048576:.2f} MiB, private={mem.private/1048576:.2f} MiB, CPU={(cpu1-cpu0)/elapsed*100:.2f}% over {elapsed:.1f}s",flush=True)


def save_trace(tmp):
    # Drawer drop flushes the buffered trace, and re-creating a drawer starts
    # a new QA trace. Save the first complete trace before re-enabling.
    trace=Path(tmp)/"edge-qa-frames.csv"
    if not trace.exists():return
    import csv
    with trace.open(encoding="utf-8-sig",newline="") as f:
        rows=list(csv.DictReader(f))
    if not rows:return
    OUT.mkdir(parents=True,exist_ok=True)
    (OUT/"frame-trace.csv").write_bytes(trace.read_bytes())
    for speed in (1,2,3):
        frames=[x for x in rows if int(x["speed"])==speed and 0<float(x["fraction"])<1]
        if not frames:continue
        for key in ("draw_us","region_us","paint_us"):
            vals=[int(x[key]) for x in frames]
            print("TRACE",speed,key,"n",len(vals),"median",statistics.median(vals),
                  "p95",sorted(vals)[int((len(vals)-1)*.95)],"max",max(vals),flush=True)
        gaps=[]
        for a,b in zip(rows,rows[1:]):
            if (int(a["speed"])==int(b["speed"])==speed and a["side"]==b["side"]
                and 0<float(a["fraction"])<1 and 0<float(b["fraction"])<1
                and a["fraction"]!=b["fraction"]):
                gaps.append(int(b["elapsed_us"])-int(a["elapsed_us"]))
        if gaps:
            print("TRACE",speed,"frame_gap_us","n",len(gaps),"median",statistics.median(gaps),
                  "p95",sorted(gaps)[int((len(gaps)-1)*.95)],"max",max(gaps),flush=True)


def resize_border(hwnd, db, grip, dx, dy, lose_capture=False):
    # Real WM mouse sequence on the isolated desktop: never position the user's pointer.
    l,t,r,b=rect(hwnd); s=dpi(hwnd)
    gx,gy=grip
    x=l+round(3*s) if gx<0 else r-round(4*s) if gx>0 else (l+r)//2
    y=t+round(3*s) if gy<0 else b-round(4*s) if gy>0 else (t+b)//2
    # Rounded corners have a transparent outer radius; use 5 DIPs at a corner.
    if gx and gy:
        x=l+round(5*s) if gx<0 else r-round(5*s)
        y=t+round(5*s) if gy<0 else b-round(5*s)
    def send(kind,mk,x,y):
        cx,cy=win32gui.ScreenToClient(hwnd,(x,y))
        win32gui.PostMessage(hwnd,kind,mk,packed(cx,cy))
    ptr(hwnd,x,y,1);send(C.WM_LBUTTONDOWN,C.MK_LBUTTON,x,y); time.sleep(.10)
    for k in (.25,.6,1.0):
        tx=x+round(dx*s*k); ty=y+round(dy*s*k)
        ptr(hwnd,tx,ty,1);send(C.WM_MOUSEMOVE,C.MK_LBUTTON,tx,ty);time.sleep(.07)
    if lose_capture:
        win32gui.PostMessage(hwnd,C.WM_CAPTURECHANGED,0,0);time.sleep(.08)
        ptr(hwnd,tx,ty,0)
    else:
        ptr(hwnd,tx,ty,0);send(C.WM_LBUTTONUP,0,tx,ty)
    wait(lambda:pref(db,"edge_width_dip") is not None,"first resize persisted")
    time.sleep(.13)
    print("PASS resize",grip,(dx,dy),rect(hwnd),
          (pref(db,"edge_width_dip"),pref(db,"edge_height_dip")),flush=True)
    assert pref(db,"edge_pinned")==1
    return rect(hwnd)

def habits_resize(hwnd,db,env,host):
    change_prefs(db,env,{"edge_fully_hidden":1,"edge_pinned":1,"show_completed":1})
    wait(lambda:expanded(hwnd),"pinned expanded for resize")
    yesterday=(dt.date.today()-dt.timedelta(days=1)).isoformat()
    with closing(sqlite3.connect(db)) as con:
        # Synthetic only; previous-day check must remain intact after this day's toggle.
        labels=(["Read for ten minutes","Water the plants","Practice a sketch","Plan tomorrow"]
                if "--sample-en" in sys.argv else ["阅读十分钟","照料绿植","画一张速写","写下明日计划"])
        ids=[]
        for label in labels:
            item=con.execute("insert into habits(title,start_day) values(?,?)",(label,yesterday)).lastrowid
            con.execute("insert into habit_schedule values(?,?,1)",(item,yesterday))
            ids.append(item)
        hid=ids[0]
        con.execute("insert into habit_checks values(?,?)",(hid,yesterday))
        con.commit()
    def checked(date):
        with closing(sqlite3.connect(db)) as con:
            return con.execute("select count(*) from habit_checks where habit_id=? and day=?",
                               (hid,date)).fetchone()[0]
    def dims():return(pref(db,"edge_width_dip"),pref(db,"edge_height_dip"))
    # Both task and habit have overlapping numeric ids. Neither tab may accidentally edit the other.
    en="--sample-en" in sys.argv
    change_prefs(db,env,{"language":int(en),"lang_mode":3 if en else 1,"dark":int(not en),"theme_mode":1 if en else 2})
    click(hwnd,186,20);wait(lambda:pref(db,"edge_habits_tab")==1,"daily tab persisted")
    capture(hwnd,"daily-habits-before")
    assert checked(yesterday)==1 and checked(TODAY)==0 and task_done(db)==0
    click(hwnd,23,84);wait(lambda:checked(TODAY)==1,"daily check-in")
    assert checked(yesterday)==1 and task_done(db)==0
    image_path=capture(hwnd,"daily-habits-"+("en-light" if en else "zh-dark"))
    if "--verify-font" in sys.argv:
        # Pixel-diff the exact same row's text only. Do not mistake a changed
        # selection colour, icon, title, time or unrelated text for a working font.
        from PIL import ImageChops
        # Use the chooser's OS-localized family name, not a foreign alias:
        # Windows zh-CN commonly enumerates "宋体", rather than "SimSun".
        dc=win32gui.GetDC(0);families=set()
        try:win32gui.EnumFontFamilies(dc,None,lambda f,*_:families.add(f.lfFaceName) or 1)
        finally:win32gui.ReleaseDC(0,dc)
        options=["Courier New","Consolas","Georgia"] if en else ["宋体","SimSun","楷体","KaiTi","Microsoft JhengHei UI"]
        face=next((f for f in options if f in families),None)
        assert face,"No installed contrast font for this QA test"
        def face_pref(value):
            with closing(sqlite3.connect(db)) as con:
                con.execute("insert into app_text_preferences(key,value) values('ui_font',?) "
                            "on conflict(key) do update set value=excluded.value",(value,))
                con.commit()
            mcp_add(env,"Synthetic font preference signal",TOMORROW)
            time.sleep(.65)
        scale=dpi(hwnd);box=tuple(round(v*scale) for v in (44,67,270,102))
        before=Image.open(image_path).convert("RGB").crop(box)
        face_pref(face)
        after=Image.open(capture(hwnd,"font-"+("en" if en else "zh"))).convert("RGB").crop(box)
        diff=ImageChops.difference(before,after)
        changed=sum(diff.convert("L").point(lambda n:255 if n else 0).histogram()[1:])
        assert changed>75,("Selected native font produced no observable glyph change",face,changed)
        face_pref("")
        print("PASS native drawer font changed actual row glyphs",face,changed,"pixels",flush=True)
    click(hwnd,23,84);wait(lambda:checked(TODAY)==0,"daily undo")
    click(hwnd,76,20);wait(lambda:pref(db,"edge_habits_tab")==0,"today tab persisted")
    click(hwnd,23,84);wait(lambda:task_done(db)==1,"normal task marked")
    assert checked(TODAY)==0
    click(hwnd,186,20);wait(lambda:pref(db,"edge_habits_tab")==1,"daily tab again")
    for side in (0,1,2,3):
        drag(hwnd,side,db)
        l,t,r,b=rect(hwnd);s=dpi(hwnd);xdir=-1 if side==2 else 1
        a=resize_border(hwnd,db,(xdir,1),xdir*20,16,lose_capture=side==2)
        assert abs((a[2]-a[0])-(r-l)-round(20*s))<=2 and abs((a[3]-a[1])-(b-t)-round(16*s))<=2,(a,(l,t,r,b))
        assert (a[2] if side==2 else a[0])==(r if side==2 else l) and a[1]==t
        assert pref(db,"edge_placement_side")==side
        assert abs(dims()[0]*s-(a[2]-a[0]))<=2 and abs(dims()[1]*s-(a[3]-a[1]))<=2
    # The minimum is honored when the pointer goes far through the opposite corner.
    a=resize_border(hwnd,db,(1,1),-1500,-1500)
    assert dims()==(260,210),dims()
    capture(hwnd,"daily-min-size")
    saved=dims(); coords=rect(hwnd)
    change_prefs(db,env,{"edge_enabled":0});wait(lambda:not drawer(),"disable with saved state")
    change_prefs(db,env,{"edge_enabled":1});h=wait(drawer,"restore drawer")
    wait(lambda:expanded(h),"restore open")
    assert dims()==saved and rect(h)==coords and pref(db,"edge_habits_tab")==1,(rect(h),coords,dims())
    click(h,23,84);wait(lambda:checked(TODAY)==1,"restored tab is really Daily")
    assert task_done(db)==1 and checked(yesterday)==1
    pin(h);wait(lambda:pref(db,"edge_pinned")==0,"unpin resized drawer")
    away(h);wait(lambda:not win32gui.IsWindowVisible(h),"fully hidden after resizing")
    wl,wt,wr,wb=workarea(h)
    ptr(h,(coords[0]+coords[2])//2,wt+2)
    wait(lambda:expanded(h),"edge approach restores resized daily drawer")
    # The real desktop and physical keyboard are never touched. Drive the
    # registered hotkey message through the real, isolated host thread.
    tid,_=win32process.GetWindowThreadProcessId(h)
    def panel_open():
        return any(win32gui.IsWindowVisible(w) and win32gui.GetWindowText(w)=="DoRelay"
                   for w in DESK.EnumDesktopWindows())
    assert not panel_open()
    for expected in [True,False]:
        win32api.PostThreadMessage(tid,C.WM_HOTKEY,0x4411,((0x20<<16)|3))
        wait(lambda:bool(panel_open())==expected,"hotkey opens/closes panel",15)
    print("PASS native hotkey-message handling toggles main panel (no physical keyboard synthesis)",flush=True)
    _,quit_handle=launch(["--quit"],env)
    assert win32event.WaitForSingleObject(host,5000)==C.WAIT_OBJECT_0
    assert win32process.GetExitCodeProcess(host)==0
    assert win32event.WaitForSingleObject(quit_handle,5000)==C.WAIT_OBJECT_0
    print("PASS native daily/today isolation, day-specific history, undo, four dock modes, capture loss, min size, size/tab persistence, hot-zone and graceful exit",flush=True)

def main():
    with tempfile.TemporaryDirectory(prefix="dorelay-edge-qa-",ignore_cleanup_errors=True) as tmp:
        db=Path(tmp)/"isolated.db"
        env={**os.environ,"DORELAY_DB":str(db),"DORELAY_EDGE_QA":"1"}
        pid,host=launch(["--background"],env)
        wait(db.exists,"isolated database created")
        time.sleep(.45)
        assert drawer() is None,"Feature should default off"
        mcp_add(env,"Drawer QA today",TODAY)
        change_prefs(db,env,{"edge_enabled":1,"edge_fully_hidden":0,"edge_pinned":0,
                            "show_completed":1,"reduced_motion":0,"dark":1,"language":0})
        hwnd=wait(drawer,"drawer created on enabling")
        assert win32process.GetWindowThreadProcessId(hwnd)[1]==pid,"Unexpected extra drawer process"
        away(hwnd)
        wait(lambda:thin(hwnd),"animated collapse to thin edge")
        print("PASS default off, enable creates only host-owned window, thin edge visible",visible_rect(hwnd),flush=True)
        if "--habits-resize" in sys.argv:
            return habits_resize(hwnd,db,env,host)
        if "--frame-rate" in sys.argv:
            import csv
            hot=center(hwnd)
            approach=(hot[0],workarea(hwnd)[1]+round(3*dpi(hwnd)))
            observations={fps:[] for fps in (30,60,120)}
            for fps in (30,60,120):
                change_prefs(db,env,{"animation_speed":3,"animation_fps":fps,"edge_fully_hidden":1})
                wait(lambda:not win32gui.IsWindowVisible(hwnd),"hidden at selected frame rate")
                for _ in range(2):
                    observations[fps].append(watch_expansion(hwnd,approach,True))
                    observations[fps].append(watch_collapse(hwnd,full_hide=True))
            measure_idle(pid)
            change_prefs(db,env,{"edge_enabled":0});wait(lambda:not drawer(),"flush trace/destroy drawer")
            trace=Path(tmp)/"edge-qa-frames.csv"
            rows=list(csv.DictReader(trace.read_text(encoding="utf-8-sig").splitlines()))
            report={}
            for fps in (30,60,120):
                # The monitor-side geometry observer measures the visible window directly;
                # older QA binaries may not include the optional per-frame diagnostics column.
                view_gaps=[m["median_extent_gap_ms"] for m in observations[fps] if m["median_extent_gap_ms"]]
                assert len(view_gaps)>=2,(fps,view_gaps)
                report[fps]=statistics.median(view_gaps)
                print("Visible frame cadence",fps,"target; median ms",report[fps],flush=True)
                if not rows or "fps" not in rows[0]:
                    continue
                gaps=[]
                for a,b in zip(rows, rows[1:]):
                    if (a["fps"]==b["fps"]==str(fps) and a["speed"]==b["speed"]=="3"
                            and 0<float(a["fraction"])<1 and 0<float(b["fraction"])<1
                            and a["fraction"]!=b["fraction"]):
                        gaps.append((int(b["elapsed_us"])-int(a["elapsed_us"]))/1000.)
                assert len(gaps)>=8,(fps,gaps)
                print("Internal frame trace",fps,"target; samples",len(gaps),"median ms",statistics.median(gaps),flush=True)
            assert report[60]<report[30]*.8 and report[120]<report[60]*.8,("frame settings indistinguishable",report)
            OUT.mkdir(parents=True,exist_ok=True)
            (OUT/"frame-rate-qa.csv").write_bytes(trace.read_bytes())
            (OUT/"frame-rate-observations.json").write_text(json.dumps(observations,indent=2),encoding="utf-8")
            _,quit_handle=launch(["--quit"],env)
            assert win32event.WaitForSingleObject(host,5000)==C.WAIT_OBJECT_0
            print("PASS selectable 30/60/120 cadence",report,flush=True)
            return
        if "--trace-only" in sys.argv:
            hot=center(hwnd)
            approach=(hot[0]+round(100*dpi(hwnd)),workarea(hwnd)[1]+round(10*dpi(hwnd)))
            change_prefs(db,env,{"edge_fully_hidden":1})
            wait(lambda:not win32gui.IsWindowVisible(hwnd),"trace-only fully hidden")
            animation_modes(hwnd,db,env,approach)
            change_prefs(db,env,{"edge_enabled":0})
            wait(lambda:not drawer(),"trace-only drawer dropped")
            time.sleep(.1)
            save_trace(tmp)
            _,quit_handle=launch(["--quit"],env)
            assert win32event.WaitForSingleObject(host,5000)==C.WAIT_OBJECT_0
            assert win32process.GetExitCodeProcess(host)==0
            assert win32event.WaitForSingleObject(quit_handle,5000)==C.WAIT_OBJECT_0
            print("PASS trace-only graceful host shutdown",flush=True)
            return
        hot=center(hwnd)
        capture(hwnd,"thin-zh-dark",allow_flat=True)
        # Approach 10 logical px inward and outside the narrow visible strip.
        approach=(hot[0]+round(100*dpi(hwnd)),workarea(hwnd)[1]+round(10*dpi(hwnd)))
        ptr(hwnd,*approach,held=1)
        time.sleep(.75)
        assert thin(hwnd),"Dragging over a collapsed strip opened it"
        watch_expansion(hwnd,approach,True)
        time.sleep(.20)
        rounded_region(hwnd)
        capture(hwnd,"expanded-zh-dark")
        pin(hwnd);wait(lambda:pref(db,"edge_pinned")==1,"pin persisted")
        away(hwnd);time.sleep(.85)
        assert expanded(hwnd),"Pinned panel unexpectedly collapsed"
        click(hwnd,22,85)
        wait(lambda:task_done(db)==1,"click completes the real synthetic task")
        print("PASS hover, pin stays expanded, task completion persisted",flush=True)
        # Clicking a completed row restores it, even after programmatic data refresh.
        time.sleep(.22)
        click(hwnd,22,85)
        wait(lambda:task_done(db)==0,"click completed task restores it")
        mcp_add(env,"计划整理项目文档",TODAY)
        mcp_add(env,"阅读与复盘 · QA 示例",TODAY)
        mcp_add(env,"Review calendar plan",TODAY)
        time.sleep(.25)
        capture(hwnd,"expanded-zh-dark")
        pin(hwnd);wait(lambda:pref(db,"edge_pinned")==0,"unpin persisted")
        watch_collapse(hwnd,side=3)
        ptr(hwnd,*center(hwnd))
        started=time.perf_counter()
        while time.perf_counter()-started<5:
            w,h=dimensions(hwnd)
            if 40*dpi(hwnd)<h<340*dpi(hwnd) and w>=340*dpi(hwnd):
                capture(hwnd,"slide-mid-zh-dark")
                break
            if expanded(hwnd):break
            time.sleep(.008)
        wait(lambda:expanded(hwnd),"reopen for drag")
        change_prefs(db,env,{"dark":0,"language":1})
        time.sleep(.25)
        capture(hwnd,"expanded-en-light")
        # Pin while checking physical snapping to avoid mouse-leave during a drag.
        pin(hwnd);wait(lambda:pref(db,"edge_pinned")==1,"pin before dragging")
        for side in (0,1,2,3):
            drag(hwnd,side,db)
            if side in (1,2):
                pin(hwnd);wait(lambda:pref(db,"edge_pinned")==0,"unpin side test")
                watch_collapse(hwnd,side=side)
                edge_x,edge_y=center(hwnd)
                wl,wt,wr,wb=workarea(hwnd)
                approach_side=(wl+round(10*dpi(hwnd)) if side==1
                               else wr-1-round(10*dpi(hwnd)),
                               edge_y+round(100*dpi(hwnd)))
                watch_expansion(hwnd,approach_side,True,side=side)
                pin(hwnd);wait(lambda:pref(db,"edge_pinned")==1,"re-pin side test")
        for side,corner in ((2,None),(2,"bottom_right"),(1,None),(1,"top_left"),(3,None),(3,"top_right")):
            extreme_drag(hwnd,db,side,corner)
        drag(hwnd,3,db) # restore a centered top span for full-hide approach checks
        pin(hwnd);wait(lambda:pref(db,"edge_pinned")==0,"unpin after drag")
        away(hwnd);wait(lambda:thin(hwnd),"thin strip after drag")
        hot=center(hwnd)
        change_prefs(db,env,{"edge_fully_hidden":1})
        wait(lambda:not win32gui.IsWindowVisible(hwnd),"fully hidden leaves no strip")
        l,t,r,b=workarea(hwnd)
        # A different part of the same monitor edge must not activate the panel.
        remote=(l+2,hot[1]) if hot[0]>(l+r)//2 else (r-3,hot[1])
        ptr(hwnd,*remote);time.sleep(.9)
        assert not win32gui.IsWindowVisible(hwnd),"Wrong edge segment triggered drawer"
        # Full-hide mode must also accept the same 10px inward approach outside
        # the strip center, yet never trigger a remote part of the same edge.
        approach=(hot[0]+round(100*dpi(hwnd)),t+round(10*dpi(hwnd)))
        watch_expansion(hwnd,approach,True)
        watch_collapse(hwnd,full_hide=True)
        print("PASS full hide, limited trigger zone, repeated opening and closing",flush=True)
        animation_modes(hwnd,db,env,approach)
        measure_idle(pid)
        change_prefs(db,env,{"edge_enabled":0})
        wait(lambda:not drawer(),"disable destroys drawer HWND")
        assert not psutil.Process(pid).children(),"Disabled feature left a child process"
        print("PASS disable destroys drawer; no extra process",flush=True)
        time.sleep(.1)
        save_trace(tmp)
        saved=(pref(db,"edge_placement_x"),pref(db,"edge_placement_y"))
        change_prefs(db,env,{"edge_enabled":1,"edge_fully_hidden":0,"edge_pinned":1})
        hwnd=wait(drawer,"recreated drawer")
        wait(lambda:expanded(hwnd),"restored expanded drawer")
        assert rect(hwnd)[:2]==saved,(rect(hwnd),saved)
        print("PASS disable/re-enable restores the saved docking coordinates",flush=True)
        change_prefs(db,env,{"edge_enabled":0})
        wait(lambda:not drawer(),"disable before exit")
        _,quit_handle=launch(["--quit"],env)
        assert win32event.WaitForSingleObject(host,5000)==C.WAIT_OBJECT_0
        assert win32process.GetExitCodeProcess(host)==0
        assert win32event.WaitForSingleObject(quit_handle,5000)==C.WAIT_OBJECT_0
        print("PASS graceful host shutdown",flush=True)


try:
    main()
finally:
    # Only handles belonging to processes launched by this script, on this
    # isolated desktop, can be terminated on failure.
    for h in HANDLES:
        try:
            if win32process.GetExitCodeProcess(h)==259:
                win32api.TerminateProcess(h,1)
            win32event.WaitForSingleObject(h,3000)
        except Exception:
            pass
        h.Close()
    DESK.CloseDesktop()
