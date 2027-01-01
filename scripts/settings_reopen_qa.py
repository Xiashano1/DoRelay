# SPDX-License-Identifier: GPL-3.0-only
"""Click the real top-left hamburger in a native panel using a temporary SQLite
profile, close it, reopen, click again. No physical input, desktop activation,
user tasks, or OS settings. A toggle back to 0 proves restoration into the UI."""
from pathlib import Path
from contextlib import closing
import ctypes, os, sqlite3, subprocess, sys, tempfile, time, uuid
import win32api, win32con as C, win32event, win32gui as G, win32process as P, win32service as S, pywintypes
try:ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except AttributeError:pass
root=Path(__file__).resolve().parents[1]
exe=Path(sys.argv[1] if len(sys.argv)>1 else root/'target/release/dorelay.exe').resolve(strict=True)
name='DoRelayPanel'+uuid.uuid4().hex
desk=S.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
# Optional: pass a pre-v0.5 MCP executable to construct an authentic previous schema.
# The old and current binaries see only generated data in the temporary profile.
def mcp_reader(binary, env, seed=False):
    import json
    proc = subprocess.Popen([str(binary)], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, encoding="utf-8", text=True)
    seq = 0
    def req(method, params, notification=False):
        nonlocal seq
        seq += 1
        body={"jsonrpc":"2.0","method":method,"params":params}
        if not notification: body["id"] = seq
        proc.stdin.write(json.dumps(body)+"\n");proc.stdin.flush()
        if notification:return
        reply=json.loads(proc.stdout.readline())
        assert reply["id"]==seq and "error" not in reply
        return reply["result"]
    try:
        req("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"upgrade-test","version":"1"}})
        req("notifications/initialized",{},True)
        assert "list_tasks" in {t["name"] for t in req("tools/list",{})["tools"]}
        if seed:
            assert not req("tools/call",{"name":"add_task","arguments":{"title":"Fixture only","date":"2040-02-01"}}).get("isError")
        rows=req("tools/call",{"name":"list_tasks","arguments":{"date":"2040-02-01"}})
        assert not rows.get("isError") and json.loads(rows["content"][0]["text"])[0]["title"]=="Fixture only"
    finally:
        proc.stdin.close()
        try: proc.wait(timeout=4)
        except subprocess.TimeoutExpired: proc.kill(); proc.wait()
def until(fn):
    deadline=time.monotonic()+12
    while time.monotonic()<deadline:
        try:
            value=fn()
            if value:return value
        except (sqlite3.OperationalError, pywintypes.error):pass
        time.sleep(.09)
    raise AssertionError('No matching isolated panel or expected persisted preference')
def visible(pid):
    return [w for w in desk.EnumDesktopWindows() if G.IsWindowVisible(w) and P.GetWindowThreadProcessId(w)[1]==pid and G.GetWindowText(w)=='DoRelay' and G.GetClassName(w)=='Window Class']
try:
    with tempfile.TemporaryDirectory(prefix='dorelay-settings-native-') as tmp:
        db=Path(tmp)/'fixture.sqlite3'
        env=dict(os.environ,DORELAY_DB=str(db),LOCALAPPDATA=tmp,SLINT_SCALE_FACTOR='1')
        legacy=Path(sys.argv[2]).resolve(strict=True) if len(sys.argv)>2 else None
        if legacy:
            mcp_reader(legacy,env,True)
            with closing(sqlite3.connect(db)) as con:
                assert con.execute("pragma user_version").fetchone()==(1,)
                assert not con.execute("select 1 from sqlite_schema where name='app_text_preferences'").fetchone()
                con.execute("insert into app_preferences(key,value) values('snooze_minutes',30)")
                con.commit()
                second=Path(tmp)/"mcp-first.sqlite3"
                with closing(sqlite3.connect(second)) as dest: con.backup(dest)
            if len(sys.argv)>3:
                broken=Path(sys.argv[3]).resolve(strict=True)
                si=P.STARTUPINFO();si.lpDesktop=name
                handle,thread,pid,_=P.CreateProcess(str(broken),subprocess.list2cmdline([str(broken),"--panel","--software"]),None,None,False,0,env,str(root),si)
                thread.Close()
                try:
                    def error_dialog():
                        return next((w for w in desk.EnumDesktopWindows() if P.GetWindowThreadProcessId(w)[1]==pid and G.IsWindowVisible(w) and G.GetClassName(w)=="#32770" and any("no such table: app_text_preferences" in G.GetWindowText(c) for c in children(w))),None)
                    def children(w):
                        handles=[]
                        G.EnumChildWindows(w,lambda child,_:handles.append(child) or True,None)
                        return handles
                    dlg=until(error_dialog)
                    G.PostMessage(dlg,C.WM_CLOSE,0,0)
                    print("PASS v0.5.0 repro: exact missing-table startup dialog on authentic old DB",flush=True)
                finally:
                    if win32event.WaitForSingleObject(handle,2500)!=0:win32api.TerminateProcess(handle,1);win32event.WaitForSingleObject(handle,2000)
                    handle.Close()
            mcp_reader(exe.with_name("dorelay-mcp.exe"),dict(env,DORELAY_DB=str(second)))
            with closing(sqlite3.connect(second)) as con:
                assert con.execute("select count(*) from app_text_preferences").fetchone()==(0,)
            print("PASS independent MCP-first upgrade on authentic legacy schema",flush=True)
        def read(k):
            if not db.is_file():return None
            with closing(sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)) as con:
                val=con.execute('select value from app_preferences where key=?',(k,)).fetchone()
                return val[0] if val is not None else None
        for expected in (1,0):
            si=P.STARTUPINFO();si.lpDesktop=name
            h,ht,pid,tid=P.CreateProcess(str(exe),subprocess.list2cmdline([str(exe),'--panel','--software']),None,None,False,0,env,str(root),si)
            ht.Close()
            try:
                w=until(lambda:next(iter(visible(pid)),None))
                time.sleep(.75)
                # Root padding 12; first action is a 32x32 fold button.
                pos=win32api.MAKELONG(28,26)
                assert w in visible(pid)
                G.PostMessage(w,C.WM_MOUSEMOVE,0,pos);time.sleep(.08)
                G.PostMessage(w,C.WM_LBUTTONDOWN,C.MK_LBUTTON,pos);time.sleep(.07)
                G.PostMessage(w,C.WM_LBUTTONUP,0,pos)
                until(lambda:read('sidebar_collapsed')==expected)
                G.PostMessage(w,C.WM_CLOSE,0,0)
                assert win32event.WaitForSingleObject(h,5000)==0 and P.GetExitCodeProcess(h)==0
                print('PASS real pointer -> saved sidebar_collapsed='+str(expected)+' after opening temp profile',flush=True)
            finally:
                if P.GetExitCodeProcess(h)==259:win32api.TerminateProcess(h,1);win32event.WaitForSingleObject(h,2000)
                h.Close()
        if legacy:
            mcp_reader(exe.with_name("dorelay-mcp.exe"),env)
            with closing(sqlite3.connect(db)) as con:
                assert con.execute("select count(*) from app_text_preferences").fetchone()==(0,)
                assert con.execute("PRAGMA integrity_check").fetchone()==("ok",)
            assert read("snooze_minutes")==30
            print("PASS real panel twice then MCP, original task and settings intact",flush=True)
finally:desk.CloseDesktop()
