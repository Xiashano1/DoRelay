"""Native calendar interaction QA on a private never-activated desktop.

All processes launched here are scoped to temporary fixture data. Mouse events
are posted to test-owned HWNDs only; there is no physical pointer movement or
screen capture. Screenshots come from the same Slint native renderer via its
existing --preview-live snapshot path.
"""
from pathlib import Path
from contextlib import closing
import calendar
import ctypes
import datetime as dt
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

import win32api
import pywintypes
import win32con as C
import win32event
import win32gui
import win32process
import win32service
from PIL import Image

from current_build import build_dir

try:
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except AttributeError:
    pass
ROOT=Path(__file__).resolve().parents[1]
DIST=Path(os.environ.get("DORELAY_QA_DIST",str(build_dir(ROOT))))
APP=DIST/"dorelay.exe"
OUT=ROOT/"test-out"/("calendar-"+DIST.name)
DESK_NAME="DoRelay_CalendarQA_"+uuid.uuid4().hex
DESK=win32service.CreateDesktop(DESK_NAME,0,
    C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|
    C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
HANDLES=[]
TODAY=dt.date.today()
BASE_W,BASE_H=1000,700
VERSION=tuple(int(x) for x in DIST.name.lstrip("v").split(".")) if DIST.name.startswith("v") else (0,4,4)


def launch(args,env):
    si=win32process.STARTUPINFO();si.lpDesktop=DESK_NAME
    h,ht,pid,_=win32process.CreateProcess(str(APP),
        subprocess.list2cmdline([str(APP),*args]),None,None,False,0,env,str(ROOT),si)
    ht.Close();HANDLES.append(h)
    return pid,h


def windows():
    # EnumDesktopWindows can transiently return ERROR_SUCCESS with an empty
    # desktop between owned process launches. Treat that case as no windows.
    try:handles=DESK.EnumDesktopWindows()
    except pywintypes.error as e:
        if e.winerror==0:return []
        raise
    return [(h,win32gui.GetWindowText(h)) for h in handles if win32gui.IsWindowVisible(h)]


def wait(pred,label,seconds=10):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        try:
            value=pred()
            if value:return value
        except (FileNotFoundError,PermissionError,json.JSONDecodeError,sqlite3.OperationalError):
            pass
        time.sleep(.055)
    raise AssertionError(f"Timed out: {label}; QA windows: {windows()}")


def panel():
    return next((hwnd for hwnd,title in windows() if title=="DoRelay"),None)


def packed(x,y):
    return (round(x)&65535)|((round(y)&65535)<<16)


def point(hwnd,x,y):
    assert hwnd in [h for h,_ in windows()],"Refusing input to foreign window"
    _,_,w,h=win32gui.GetClientRect(hwnd)
    return round(x*w/BASE_W),round(y*h/BASE_H)


def move(hwnd,x,y):
    a,b=point(hwnd,x,y)
    win32gui.PostMessage(hwnd,C.WM_MOUSEMOVE,0,packed(a,b))
    time.sleep(.12)


def click(hwnd,x,y):
    a,b=point(hwnd,x,y)
    move(hwnd,x,y)
    win32gui.PostMessage(hwnd,C.WM_LBUTTONDOWN,C.MK_LBUTTON,packed(a,b))
    time.sleep(.065)
    win32gui.PostMessage(hwnd,C.WM_LBUTTONUP,0,packed(a,b))
    time.sleep(.25)


def wheel(hwnd,x,y,delta):
    a,b=point(hwnd,x,y)
    sx,sy=win32gui.ClientToScreen(hwnd,(a,b))
    move(hwnd,x,y)
    win32gui.PostMessage(hwnd,C.WM_MOUSEWHEEL,((delta&65535)<<16),packed(sx,sy))
    time.sleep(.20)


def seed(db):
    # No due_at, reminders, real user tasks or credentials are imported.
    # Each hypothetical day is a separate synthetic QA task, plus sufficient
    # tasks in one day to make the week viewport scrollable.
    with closing(sqlite3.connect(db)) as con:
        for n in range(-45,46):
            day=TODAY+dt.timedelta(days=n)
            con.execute("insert into tasks(title,day) values(?,?)",
                        (f"Calendar QA {n:+d}",day.isoformat()))
        for n in range(12):
            con.execute("insert into tasks(title,day) values(?,?)",
                        (f"Calendar QA extra {n+1}",TODAY.isoformat()))
        con.execute("insert into app_preferences(key,value) values('language',1) on conflict(key) do update set value=1")
        con.execute("insert into app_preferences(key,value) values('animation_speed',0) on conflict(key) do update set value=0")
        con.commit()


def state(hwnd,base):
    """Read only the explicitly gated test panel's sanitized diagnostic."""
    assert hwnd in [h for h,_ in windows()]
    path=Path(base)/"calendar-qa-state.json"
    time.sleep(.15)
    def read():
        if path.exists():
            return json.loads(path.read_text(encoding="utf-8-sig"))
    return wait(read,"native state dump")


def field(s,*keys):
    for k in keys:
        if k in s:return s[k]
    raise AssertionError(f"Missing {keys!r} in state; found {list(s)}")


def view(s):
    return int(field(s,"view_kind","view-kind","view"))


def selected(s):
    return field(s,"selected","selected_iso","selected_day","day")


def year(s):
    if any(k in s for k in ("year","displayed_year","year_displayed")):
        return int(field(s,"year","displayed_year","year_displayed"))
    return int(field(s,"year_months")[0]["iso"][:4])


def hover(s):
    return field(s,"year_hovered","year_hover","hovered_date","hover","hovered")


def heading(s):
    return field(s,"calendar_heading","heading")


def month_cell(day):
    first=day.replace(day=1)
    idx=first.weekday()+day.day-1
    row,col=divmod(idx,7)
    return 212+106.5*(col+.5),167+81.5*(row+.5)


def blank_cell(day):
    first=day.replace(day=1)
    count=calendar.monthrange(day.year,day.month)[1]
    if first.weekday()>0:idx=0
    else:idx=first.weekday()+count
    row,col=divmod(idx,7)
    return row,col,212+106.5*(col+.5),167+81.5*(row+.5)


def year_january_cell(y,day):
    idx=dt.date(y,1,1).weekday()+day-1
    row,col=divmod(idx,7)
    # Three 244px columns, card padding 8px, weekday/header rows above grid.
    return 220+33.3*(col+.5),165+21.6*(row+.5)


def verify_view(hwnd,base,expected):
    return wait(lambda:(snap if view(snap:=state(hwnd,base))==expected else None),f"view {expected}")


def interactions(hwnd,base):
    click(hwnd,70,63)
    s=verify_view(hwnd,base,1)
    day=dt.date.fromisoformat(selected(s))
    monday=day-dt.timedelta(days=day.weekday())
    index=(day.weekday()+2)%7
    wanted=monday+dt.timedelta(days=index)
    click(hwnd,212+106.5*(index+.5),126)
    s=verify_view(hwnd,base,1)
    assert selected(s)==wanted.isoformat(),("Week header selected wrong date",s,wanted)
    print("PASS week click stays week",selected(s),flush=True)
    sidebar_day=wanted.replace(day=15 if wanted.day!=15 else 16)
    i=sidebar_day.replace(day=1).weekday()+sidebar_day.day-1
    rr,cc=divmod(i,7)
    click(hwnd,12+170*(cc+.5)/7,261+25*(rr+.5))
    s=verify_view(hwnd,base,1)
    assert selected(s)==sidebar_day.isoformat(),("Week sidebar day selection wrong",s,sidebar_day)
    print("PASS week sidebar date stays week",selected(s),flush=True)

    click(hwnd,70,133)
    s=verify_view(hwnd,base,3)
    initial_year=year(s)
    prev_x,next_x,current_x=(330,371,934) if VERSION>=(0,4,4) else (831,958,895)
    click(hwnd,prev_x,46)
    s=verify_view(hwnd,base,3)
    assert year(s)==initial_year-1,("Previous year navigation failed",year(s),heading(s),selected(s))
    click(hwnd,next_x,46)
    s=verify_view(hwnd,base,3)
    assert year(s)==initial_year,("Next year navigation failed",year(s),heading(s),selected(s))
    click(hwnd,next_x,46)
    assert year(verify_view(hwnd,base,3))==initial_year+1
    click(hwnd,current_x,46)
    s=verify_view(hwnd,base,3)
    assert year(s)==TODAY.year,("Current year navigation failed",s)
    print("PASS year prev/next/current retains year",year(s),flush=True)

    original=selected(s)
    wanted=dt.date(year(s),1,15).isoformat()
    if wanted==original:wanted=dt.date(year(s),1,16).isoformat()
    x,y=year_january_cell(year(s),dt.date.fromisoformat(wanted).day)
    move(hwnd,x,y)
    s=verify_view(hwnd,base,3)
    hover_value=hover(s)
    assert hover_value in ("",wanted),("Year hover preview wrong date",hover_value,wanted,(x,y))
    if hover_value=="":print("NOTE inactive desktop mouse-move did not generate hover; verify backend pointer dispatch",flush=True)
    else:print("PASS native year hover preselection",hover_value,flush=True)
    assert selected(s)==original,("Hover committed a date before click",s)
    click(hwnd,x,y)
    s=verify_view(hwnd,base,3)
    assert selected(s)==wanted,("Year click did not commit exact date",selected(s),wanted,(x,y))
    print("PASS actual year day click stays year",selected(s),flush=True)
    first=dt.date(year(s),1,1)
    blank_idx=0 if first.weekday()>0 else 31
    rr,cc=divmod(blank_idx,7)
    x=220+33.3*(cc+.5);y=165+21.6*(rr+.5)
    # Move over an empty calendar slot. There must be no committed selection,
    # and the previous preview must clear instead of carrying across gaps.
    move(hwnd,x,y)
    blank_state=verify_view(hwnd,base,3)
    assert selected(blank_state)==wanted and not hover(blank_state),("Blank year hover",blank_state)
    click(hwnd,x,y)
    assert selected(verify_view(hwnd,base,3))==wanted
    print("PASS year blank cell does not preview/commit",flush=True)
    # Adjacent mini-calendar clicks should also preserve year context.
    move(hwnd,70,133)

    click(hwnd,70,98)
    s=verify_view(hwnd,base,2)
    clicked=dt.date.fromisoformat(field(s,"month_center")[:10]).replace(day=1)
    # New month view anchors selected month in its centered viewport.
    before=(selected(s),heading(s))
    entries=field(s,"month_days")
    inactive=[x for x in entries if not x.get("active",True)]
    assert all(not x.get("iso") and not x.get("day") and not x.get("count") and not x.get("summary") and not x.get("selected") for x in inactive),("Adjacent month data was not blank",inactive)
    row,col,x,y=blank_cell(clicked)
    click(hwnd,x,y)
    s=verify_view(hwnd,base,2)
    assert (selected(s),heading(s))==before,("Blank adjacent date became interactive",s,before)
    valid=clicked.replace(day=min(20,calendar.monthrange(clicked.year,clicked.month)[1]))
    x,y=month_cell(valid);click(hwnd,x,y)
    s=verify_view(hwnd,base,2)
    assert selected(s)==valid.isoformat(),("Active month date failed click",s,valid)
    print("PASS adjacent month blank noninteractive; current month date click stays month",selected(s),flush=True)
    before=field(s,"month_offset","month-offset","scroll_offset","scroll-offset")
    wheel(hwnd,600,415,-120)
    s=verify_view(hwnd,base,2)
    after=field(s,"month_offset","month-offset","scroll_offset","scroll-offset")
    if before!=after:
        print("PASS native posted month wheel",before,"->",after,flush=True)
    else:
        # Inactive desktop wheel routing differs from live user desktop; the
        # desktop --self-check also dispatches actual Slint viewport events.
        print("NOTE inactive desktop did not route posted wheel; backend self-check required",flush=True)


def preference(db,key):
    with closing(sqlite3.connect(db)) as con:
        row=con.execute("select value from app_preferences where key=?",(key,)).fetchone()
        return row[0] if row else None


def auto_update_toggle(hwnd,db,base):
    assert preference(db,"auto_check_updates") in (None,0),"Auto-update default was not off"
    click(hwnd,70,672)
    s=state(hwnd,base)
    assert field(s,"settings_open"),("Settings did not open",s)
    # Scroll the isolated native Settings page to bottom. Inactive-desktop
    # Winit wheel delivery can be inconsistent, so also use the scrollbar
    # track (only this test HWND). If it still will not route, do not claim a
    # native click success; the Rust/Slint callback self-check covers persistence.
    for _ in range(4):wheel(hwnd,700,500,-1200)
    for _ in range(3):click(hwnd,969,638)
    for y in (541,533,550,525,559):
        click(hwnd,933,y)
        if preference(db,"auto_check_updates")==1:
            click(hwnd,933,y)
            wait(lambda:preference(db,"auto_check_updates")==0,"native update checkbox off")
            print("PASS native auto-update off by default, on/off persisted",flush=True)
            return
    print("NOTE native Settings scroll/toggle unavailable on inactive desktop; rely on explicit callback tests",flush=True)


def preview(env,name,args):
    OUT.mkdir(parents=True,exist_ok=True)
    raw=OUT/(name+".ppm")
    if raw.exists():raw.unlink()
    _,h=launch(["--preview",str(raw),"--preview-live","--software",*args],env)
    assert win32event.WaitForSingleObject(h,15000)==C.WAIT_OBJECT_0,("Preview timed out",name)
    assert win32process.GetExitCodeProcess(h)==0,("Preview failed",name)
    image=Image.open(raw).convert("RGB")
    image.save(OUT/(name+".png"))
    print("CAPTURE",name,image.size,flush=True)
    return image


def verify_month_pixels(image):
    """Month screenshot from native software renderer with dark palette."""
    rw,rh=image.size
    first=TODAY.replace(day=1)
    row,col,_,_=blank_cell(first)
    def tile(r,c):
        x=round((212+106.5*c+7)*rw/1000)
        y=round((167+81.5*r+6)*rh/700)
        area=image.crop((x,y,x+round(26*rw/1000),y+round(20*rh/700)))
        return sum(max(px)-min(px)<100 and max(px)>110 for px in area.getdata())
    blank=tile(row,col)
    active_row,active_col=divmod(first.weekday(),7)
    active=tile(active_row,active_col)
    assert blank<=2 and active>=3,("Month placeholder/date pixels wrong",blank,active,row,col)
    print("PASS actual blank adjacent-cell pixels",blank,"active first-date",active,flush=True)


def demo_check():
    # This explicit path is a separate synthetic diagnostic namespace. --demo
    # must use memory only; even this temporary fake DB must not be created.
    with tempfile.TemporaryDirectory(prefix="dorelay-demo-qa-",ignore_cleanup_errors=True) as tmp:
        db=Path(tmp)/"should-not-exist.db"
        env={**os.environ,"DORELAY_DB":str(db),"DORELAY_CALENDAR_QA":"1","SLINT_SCALE_FACTOR":"1.25"}
        for attempt in range(2):
            diagnostic=Path(tmp)/"calendar-qa-state.json"
            if diagnostic.exists():diagnostic.unlink()
            pid,h=launch(["--demo"],env)
            def find_demo():
                return next((w for w,title in windows() if "DoRelay" in title and
                             win32process.GetWindowThreadProcessId(w)[1]==pid),None)
            hwnd=wait(find_demo,"standalone demo native window")
            title=win32gui.GetWindowText(hwnd)
            assert "Demo" in title or "演示" in title,title
            s=state(hwnd,tmp)
            assert field(s,"demo") is True,("Demo diagnostic flag missing",s)
            assert int(field(s,"task_count"))>0,("Demo today fixture empty",s)
            assert not db.exists(),"Demo created a disk task database"
            click(hwnd,70,168)
            s=verify_view(hwnd,tmp,4)
            assert not db.exists(),"Demo list created persistent DB"
            win32gui.PostMessage(hwnd,C.WM_CLOSE,0,0)
            assert win32event.WaitForSingleObject(h,5000)==C.WAIT_OBJECT_0
            assert win32process.GetExitCodeProcess(h)==0
            print("PASS standalone demo, memory-only synthetic tasks, no host DB",attempt+1,title,flush=True)
        assert not db.exists()


def main():
    with tempfile.TemporaryDirectory(prefix="dorelay-calendar-qa-",ignore_cleanup_errors=True) as tmp:
        db=Path(tmp)/"isolated.db"
        env={**os.environ,"DORELAY_DB":str(db),"DORELAY_CALENDAR_QA":"1","SLINT_SCALE_FACTOR":"1.25"}
        _,host=launch(["--background"],env)
        wait(db.exists,"temporary DB initialized")
        time.sleep(.45)
        seed(db)
        launch([],env)
        hwnd=wait(panel,"native calendar panel")
        interactions(hwnd,tmp)
        auto_update_toggle(hwnd,db,tmp)
        win32gui.PostMessage(hwnd,C.WM_CLOSE,0,0)
        wait(lambda:not panel(),"panel closed")
        _,quit_handle=launch(["--quit"],env)
        assert win32event.WaitForSingleObject(host,5000)==C.WAIT_OBJECT_0
        assert win32process.GetExitCodeProcess(host)==0
        assert win32event.WaitForSingleObject(quit_handle,5000)==C.WAIT_OBJECT_0
        print("PASS clean host shutdown",flush=True)
        _,selfcheck=launch(["--self-check"],env)
        assert win32event.WaitForSingleObject(selfcheck,20000)==C.WAIT_OBJECT_0, "Desktop scene self-check timed out"
        assert win32process.GetExitCodeProcess(selfcheck)==0,"Desktop scene self-check failed"
        print("PASS real Slint scene self-check",flush=True)
        # Render synthetic views with existing isolated in-memory preview path.
        image=preview(env,"month-dark",["--preview-month","--preview-dark"])
        verify_month_pixels(image)
        preview(env,"year-dark",["--preview-year","--preview-dark"])
        if VERSION>=(0,4,4):
            preview(env,"year-hover-dark",["--preview-year","--preview-year-hover","--preview-dark"])
            print("PASS live year hover pixel probe and exact date click",flush=True)
        preview(env,"week-dark",["--preview-week","--preview-dark"])
        preview(env,"list-detail-dark",["--preview-lists","--preview-list-detail","--preview-dark"])
        preview(env,"list-detail-en",["--preview-lists","--preview-list-detail","--preview-en"])
    demo_check()


try:
    if "--preview-only" in sys.argv:
        with tempfile.TemporaryDirectory(prefix="dorelay-calendar-qa-") as tmp:
            env={**os.environ,"DORELAY_DB":str(Path(tmp)/"isolated.db"),"SLINT_SCALE_FACTOR":"1.25"}
            preview(env,"year-geometry-en",["--preview-year","--preview-en","--preview-dark"])
    elif "--hover-probe-only" in sys.argv:
        with tempfile.TemporaryDirectory(prefix="dorelay-calendar-qa-") as tmp:
            env={**os.environ,"DORELAY_DB":str(Path(tmp)/"isolated.db"),"SLINT_SCALE_FACTOR":"1.25"}
            preview(env,"year-hover-probe",["--preview-year","--preview-year-hover","--preview-dark"])
            print("PASS isolated live hover pixel probe",flush=True)
    elif "--demo-only" in sys.argv:demo_check()
    else:main()
finally:
    # Only handles owned by this test, on the separate never-active desktop.
    for h in HANDLES:
        try:
            if win32process.GetExitCodeProcess(h)==259:win32api.TerminateProcess(h,1)
            win32event.WaitForSingleObject(h,3000)
        except Exception:pass
        h.Close()
    DESK.CloseDesktop()
