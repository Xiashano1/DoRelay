"""Optional Windows integration QA (pywin32 + psutil).
Uses a NEW, never-activated Windows desktop and a temporary task DB. Never switches the user's desktop or sends input to their windows.
"""
from pathlib import Path
from contextlib import closing
import win32api,win32gui,win32con as C,win32process,win32event,win32service,psutil
import os, subprocess, tempfile, time, json, datetime as dt, sqlite3,uuid
root=Path(__file__).resolve().parents[1]; dist=Path(os.environ.get("DORELAY_QA_DIST", str(root/"dist/v0.1.0")));app=dist/"dorelay.exe";mcp=dist/"dorelay-mcp.exe"
name="DoRelay_QA_"+uuid.uuid4().hex
desk=win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
handles=[];owned=set()
def start(args,env):
    si=win32process.STARTUPINFO();si.lpDesktop=name
    h,ht,pid,tid=win32process.CreateProcess(str(app),subprocess.list2cmdline([str(app),*args]),None,None,False,0,env,str(root),si)
    ht.Close();handles.append(h);owned.add(pid);return pid
def windows():
    acc=[]
    def collect(hwnd,_):
        if win32gui.IsWindowVisible(hwnd):acc.append((hwnd,win32gui.GetWindowText(hwnd)))
        return True
    for h in desk.EnumDesktopWindows(): collect(h,None)
    return acc
def wait(pred,seconds=12):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        res=pred()
        if res:return res
        time.sleep(.1)
    raise RuntimeError("Timeout; QA desktop titles: "+repr([s for _,s in windows()]))
def find(exact):return next((h for h,t in windows() if t==exact),None)
base=None
with tempfile.TemporaryDirectory(prefix="dorelay-flow-") as tmp:
    db=Path(tmp)/"isolated.db";env={**os.environ,"DORELAY_DB":str(db)}
    try:
        base=start(["--background"],env);wait(db.exists);time.sleep(.5)
        uiqa=os.environ.get("DORELAY_UI_QA")=="1"
        if uiqa:
            with closing(sqlite3.connect(db)) as con:
                con.execute("insert into tasks(title,day) values(?,?)",("GUI QA",dt.date.today().isoformat()))
                con.commit()
        t0=time.perf_counter();start([],env) # normal launch signals the existing scheduler to open its native panel
        panel=wait(lambda:find("DoRelay · 任务接力"));owned.add(win32process.GetWindowThreadProcessId(panel)[1])
        print(f"Normal launch until visible window: {1000*(time.perf_counter()-t0):.0f} ms",flush=True);time.sleep(1); hosted=psutil.Process(base).memory_info(); panelmem=psutil.Process(win32process.GetWindowThreadProcessId(panel)[1]).memory_info(); print(f"Measured while dashboard open (host + panel): RSS sum {(hosted.rss + panelmem.rss) / 1048576:.2f} MiB; private sum {(hosted.private + panelmem.private) / 1048576:.2f} MiB", flush=True)
        if os.environ.get("DORELAY_GPU_QA")=="1":
            pid=win32process.GetWindowThreadProcessId(panel)[1]
            p=psutil.Process(pid)
            try:
                mods=[Path(m.path).name for m in p.memory_maps(grouped=True) if any(k in Path(m.path).name.lower() for k in ("opengl","oglv","ig9icd","igxelpicd","atio","d3d","dxgi"))]
                print("Trial renderer modules:",mods,flush=True)
            except (psutil.Error,OSError) as err: print("Renderer modules unavailable:",str(err),flush=True)
            try:
                query=f"Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -Filter \"Name LIKE 'pid_{pid}_%'\" | Select-Object Name,DedicatedUsage,SharedUsage | ConvertTo-Json -Compress"
                details=subprocess.check_output(["powershell","-NoProfile","-Command",query],text=True,encoding="utf-8",timeout=8)
                print("GPU process counters:",details.strip() or "no matching counter",flush=True)
            except Exception as err: print("GPU counter unavailable:",str(err),flush=True)
        if uiqa:
            # Post only to this test-owned HWND on the separate desktop.
            def click(x,y):
                l,t,r,b=win32gui.GetClientRect(panel)
                pos=win32api.MAKELONG(round(x*r/850), round(y*b/610))
                win32gui.PostMessage(panel,C.WM_MOUSEMOVE,0,pos);time.sleep(.06)
                win32gui.PostMessage(panel,C.WM_LBUTTONDOWN,C.MK_LBUTTON,pos);time.sleep(.05)
                win32gui.PostMessage(panel,C.WM_LBUTTONUP,0,pos);time.sleep(.16)
            def check():
                with closing(sqlite3.connect(db)) as con:
                    return con.execute("select done,clock,rev from tasks where title='GUI QA'").fetchone()
            click(316,229); wait(lambda:check()[0]==1,4)
            click(772,154); wait(lambda:check()[0]==0 and check()[2]>=3,4)
            print("PASS: real standalone GUI checkbox and undo through targeted HWND clicks; text entry is left to GUI callback/interactive test",flush=True)
        t0=time.perf_counter();win32gui.PostMessage(panel,C.WM_CLOSE,0,0);wait(lambda:not find("DoRelay · 任务接力"))
        wait(lambda:not psutil.Process(base).children())
        idle=psutil.Process(base).memory_info(); print(f"Panel close until process gone: {1000*(time.perf_counter()-t0):.0f} ms; host RSS {idle.rss/1048576:.2f} MiB; private {idle.private/1048576:.2f} MiB",flush=True)
        tasktime=dt.datetime.now();args={"title":"隔离桌面通知测试","date":tasktime.strftime("%Y-%m-%d"),"time":tasktime.strftime("%H:%M")}
        reqs=[{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"qa","version":"1"},"capabilities":{}}},{"jsonrpc":"2.0","method":"notifications/initialized","params":{}},{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_task","arguments":args}}]
        if os.environ.get("DORELAY_QA_BATCH")=="1":
            reqs[-1]["params"]={"name":"add_tasks_batch","arguments":{"date":args["date"],"tasks":[{"title":args["title"],"time":args["time"]},{"title":"Batch QA untimed"}],"request_id":"window-flow-batch"}}
        proc=subprocess.Popen([str(mcp)],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf-8")
        try:
            for i,req in enumerate(reqs):
                proc.stdin.write(json.dumps(req)+"\n");proc.stdin.flush()
                if i!=1:
                    while True:
                        resp=json.loads(proc.stdout.readline())
                        if resp.get("id")==req["id"]:break
                    assert "result" in resp and not resp["result"].get("isError"),resp
        finally:proc.stdin.close();proc.wait(timeout=4)
        rem=wait(lambda:find("DoRelay · 到点提醒"));owned.add(win32process.GetWindowThreadProcessId(rem)[1]);win32gui.PostMessage(rem,C.WM_CLOSE,0,0)
        wait(lambda:not find("DoRelay · 到点提醒"));wait(lambda:not psutil.Process(base).children())
        with closing(sqlite3.connect(db)) as con:assert con.execute("select notified,done from tasks where title=?", (args["title"],)).fetchone()==(1,0)
        print("PASS: normal launch => panel visible; close => native UI process released; MCP add => due reminder appeared; dismiss => persisted acknowledgment, task still pending; no UI child remained.")
    finally:
        if base and psutil.pid_exists(base):
            for p in psutil.Process(base).children(recursive=True):
                try:
                    if Path(p.exe()).resolve()==app.resolve():p.terminate()
                except psutil.Error:pass
        for h in handles:
            try:
                if win32process.GetExitCodeProcess(h)==259:win32api.TerminateProcess(h,0)
                win32event.WaitForSingleObject(h,3000)
            except Exception:pass
            h.Close()
        desk.CloseDesktop()
