# SPDX-License-Identifier: GPL-3.0-only
"""Click all four language choices on a never-activated Windows desktop.
Uses only a private, temporary DoRelay profile; no global mouse, user settings
or real task data. The independent --self-check dispatches native tray menu IDs.
"""
from contextlib import closing
from pathlib import Path
import ctypes, json, os, sqlite3, subprocess, sys, tempfile, time, uuid
import win32api, win32con as C, win32event, win32gui as G, win32process as P, win32service as S, pywintypes
ROOT=Path(__file__).resolve().parents[1]
EXE=Path(sys.argv[1]).resolve(strict=True)
ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
name="DoRelayLang"+uuid.uuid4().hex
desk=S.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
handles=[]
def start(args,env):
    si=P.STARTUPINFO();si.lpDesktop=name
    h,t,pid,_=P.CreateProcess(str(EXE),subprocess.list2cmdline([str(EXE),*args]),None,None,False,0,env,str(ROOT),si)
    t.Close();handles.append(h);return h,pid
def panels():
    try:ws=desk.EnumDesktopWindows()
    except pywintypes.error as e:
        if e.winerror==0:return []
        raise
    return [w for w in ws if G.IsWindowVisible(w) and G.GetClassName(w)=="Window Class" and G.GetWindowText(w)=="DoRelay"]
def wait(f,label,n=8):
    last=None;t=time.monotonic()+n
    while time.monotonic()<t:
        try:
            val=f()
            if val:return val
        except (FileNotFoundError,sqlite3.OperationalError,json.JSONDecodeError,pywintypes.error) as e:last=e
        time.sleep(.04)
    if "state" in globals():
        try:
            st=state(); print("Diagnostic:",[(k,st.get(k)) for k in ("settings_open","lang_mode","view_kind")], "private panels",[(int(w),G.GetClientRect(w)) for w in panels()],flush=True)
        except Exception:pass
    raise AssertionError(("timeout",label,last))
def click(w,x,y):
    assert w in panels()
    scale=G.GetClientRect(w)[2]/1000.0
    pt=win32api.MAKELONG(round(x*scale),round(y*scale))
    for m,v in [(C.WM_MOUSEMOVE,0),(C.WM_LBUTTONDOWN,C.MK_LBUTTON),(C.WM_LBUTTONUP,0)]:
        G.PostMessage(w,m,v,pt);time.sleep(.055)
def candidate_image(w):
    # Synthetic QA window only; never inspect/capture the input desktop or a
    # daily window, and never save a screenshot from that desktop.
    import win32ui
    from PIL import Image,ImageStat
    assert w in panels()
    source=G.GetWindowDC(w);win=win32ui.CreateDCFromHandle(source);mem=win.CreateCompatibleDC()
    try:
        x,y,r,b=G.GetWindowRect(w);wid=r-x;hei=b-y
        bitmap=win32ui.CreateBitmap();bitmap.CreateCompatibleBitmap(win,wid,hei);old=mem.SelectObject(bitmap)
        try:
            ctypes.windll.user32.PrintWindow(ctypes.c_void_p(int(w)),ctypes.c_void_p(mem.GetSafeHdc()),2)
            img=Image.frombuffer('RGB',(wid,hei),bitmap.GetBitmapBits(True),'raw','BGRX',0,1)
            origin=G.ClientToScreen(w,(0,0));_,_,w0,h0=G.GetClientRect(w)
            img=img.crop((origin[0]-x,origin[1]-y,origin[0]-x+w0,origin[1]-y+h0))
            return img
        finally:
            mem.SelectObject(old);G.DeleteObject(bitmap.GetHandle())
    finally:
        mem.DeleteDC();win.DeleteDC();G.ReleaseDC(w,source)
def lost(h):return win32event.WaitForSingleObject(h,0)==C.WAIT_OBJECT_0
try:
    with tempfile.TemporaryDirectory(prefix="dorelay-calendar-qa-lang-",ignore_cleanup_errors=True) as t:
        path=Path(t); db=path/"test.sqlite3"; state_file=path/"calendar-qa-state.json"
        env=dict(os.environ,DORELAY_DB=str(db),LOCALAPPDATA=t,DORELAY_CALENDAR_QA="1",SLINT_BACKEND="winit-software")
        def state():return json.loads(state_file.read_text(encoding="utf-8"))
        def mode():
            with closing(sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)) as c:
                row=c.execute("select value from app_preferences where key='lang_mode'").fetchone()
            return None if row is None else row[0]
        def begin():
            h,pid=start([],env)
            w=wait(lambda:next(iter(panels()),None),"real panel")
            wait(state,"state");time.sleep(.5)
            return h,pid,w
        h,pid,w=begin();_,_,width,height=G.GetClientRect(w)
        scale=G.GetClientRect(w)[2]/1000.0; width/=scale;height/=scale
        st=state();assert st["lang_mode"]==0 and st["theme_mode"]==0
        l=ctypes.windll.kernel32.GetUserDefaultUILanguage()
        os_en=(l&0x3ff)!=4;os_hant=(l&0x3ff)==4 and (l>>10) in (1,3,5)
        assert (st["english"],st["traditional"])==(os_en,os_hant)
        print("MEASURE actual-client, logical, dpi:",G.GetClientRect(w),width,height,ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(int(w))),flush=True)
        def open_settings():
            click(w,65,height-67)
            wait(lambda:state()["settings_open"],"open settings");time.sleep(.25)
        open_settings()
        print("PASS fresh profile follows Windows; native panel",width,height,flush=True)
        right=int(os.environ.get("DORELAY_QA_LAST_LANG_X",str(round(width)-83)))
        y=int(os.environ.get("DORELAY_QA_LANG_Y","130"))
        for v in (3,2,1,0):
            if os.environ.get("DORELAY_QA_DIAG")=="1":
                candidate_image(w).save(ROOT/"test-out"/("qa-052-language-before-"+str(v)+".png"))
            click(w,right-78*(3-v),y)
            en,hant=(os_en,os_hant) if v==0 else (v==3,v==2)
            def matches():
                s=state()
                return mode()==v and s["lang_mode"]==v and (s["english"],s["traditional"])==(en,hant)
            wait(matches,f"clicked {v} at {right-78*(3-v)},{y}")
            # Follow-up input, not just reading a setting: the About and
            # Settings actions still work; no popup traps subsequent clicks.
            # Do not confuse a stale persisted setting for a live navigation test.
            print("Input selection acknowledged:",v,"client:",G.GetClientRect(w),flush=True)
            time.sleep(.22)
            click(w,70,62)
            wait(lambda:not state()["settings_open"],"navigate away after switch")
            open_settings()
            assert w in panels()
            print("PASS direct selection, relocalized, navigated away and back without restart:",v,flush=True)
        G.PostMessage(w,C.WM_CLOSE,0,0);wait(lambda:not panels(),"panel close");assert not lost(h)
        start([],env);w=wait(lambda:next(iter(panels()),None),"reopen through saved tray host")
        wait(lambda:state()["lang_mode"]==0,"loaded default on reopen")
        q,_=start(["--quit"],env);wait(lambda:lost(h) and lost(q) and not panels(),"graceful tray host quit")
        assert P.GetExitCodeProcess(h)==0 and P.GetExitCodeProcess(q)==0
        # Boot a brand-new host, not just reopening the old window.
        h,pid,w=begin();assert state()["lang_mode"]==0 and mode()==0
        q,_=start(["--quit"],env);wait(lambda:lost(h) and lost(q) and not panels(),"quit after full restart")
        assert P.GetExitCodeProcess(h)==0 and P.GetExitCodeProcess(q)==0
        print("PASS close to tray, reopen, quit host, cold start and quit again; saved system mode retained",flush=True)
finally:
    # Only our explicit temp-profile host processes can be stopped here.
    if any(not lost(h) for h in handles):
        try:
            q,_=start(["--quit"],env)
            win32event.WaitForSingleObject(q,2500)
            for h in handles:win32event.WaitForSingleObject(h,1000)
        except OSError:pass
    for h in handles:
        if not lost(h):win32api.TerminateProcess(h,1)
        h.Close()
    desk.CloseDesktop()
