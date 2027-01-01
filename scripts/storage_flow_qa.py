"""Windows data-location integration test. Private desktop; synthetic LOCALAPPDATA only."""
from pathlib import Path
import json, os, subprocess, sys, tempfile, time, uuid, sqlite3
import win32gui, win32process, win32service, win32con as C, win32event, pywintypes

ROOT=Path(__file__).resolve().parents[1]
BIN=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else ROOT/"target"/"release"
APP=BIN/"dorelay.exe"
name="DoRelay_ProfileQA_"+uuid.uuid4().hex
desk=win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
handles=[]
def launch(args,env):
    si=win32process.STARTUPINFO();si.lpDesktop=name
    h,ht,pid,_=win32process.CreateProcess(str(APP),subprocess.list2cmdline([str(APP),*map(str,args)]),None,None,False,0,env,str(ROOT),si)
    ht.Close();handles.append(h);return pid,h
def windows():
    try:return desk.EnumDesktopWindows()
    except pywintypes.error as e:
        if not e.winerror:return []
        raise
def wait(test,why):
    until=time.monotonic()+14
    while time.monotonic()<until:
        value=test()
        if value:return value
        time.sleep(.08)
    raise AssertionError(why+" / "+repr([win32gui.GetWindowText(h) for h in windows()]))
def exited(h):return win32event.WaitForSingleObject(h,0)==0
def answer(pid,button):
    dlg=wait(lambda:next((h for h in windows() if win32process.GetWindowThreadProcessId(h)[1]==pid and win32gui.GetClassName(h)=="#32770" and "Confirm data deletion" in win32gui.GetWindowText(h)),None),"Expected the final deletion dialog")
    assert win32gui.SendMessage(dlg,0x0400,0,0)&0xffff==C.IDNO,"No must be default"
    win32gui.PostMessage(dlg,C.WM_COMMAND,button,win32gui.GetDlgItem(dlg,button))
def main():
  with tempfile.TemporaryDirectory(prefix="dorelay-profileqa-") as tmp:
    temp=Path(tmp); base=temp/"AppData"; chosen=temp/"选中的目录 with spaces";chosen.mkdir()
    db=base/"DoRelay"/"dorelay.sqlite3"; new=chosen/db.name
    keep=chosen/"not-dorelay.txt";keep.write_text("keep")
    env={**os.environ,"LOCALAPPDATA":str(base)};env.pop("DORELAY_DB",None);env.pop("DAYCUE_DB",None)
    mcp=subprocess.Popen([str(BIN/"dorelay-mcp.exe")],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8")
    seq=0
    def rpc(method,params,notify=False):
        nonlocal seq
        seq+=1;q={"jsonrpc":"2.0","method":method,"params":params}
        if not notify:q["id"]=seq
        mcp.stdin.write(json.dumps(q)+"\n");mcp.stdin.flush()
        if notify:return
        while True:
            line=mcp.stdout.readline();assert line,"server exited"
            reply=json.loads(line)
            if reply.get("id")==seq:
                assert "error" not in reply and not reply["result"].get("isError"),reply
                return reply["result"]
    def call(tool,args):return json.loads(rpc("tools/call",{"name":tool,"arguments":args})["content"][0]["text"])
    try:
        rpc("initialize",{"protocolVersion":"2025-06-18","clientInfo":{"name":"profile-fixture","version":"1"},"capabilities":{}})
        rpc("notifications/initialized",{},True);tools={t["name"] for t in rpc("tools/list",{})["tools"]};assert len(tools)==27 and {"add_task","list_tasks","list_daily_habits"}<=tools
        task=call("add_task",{"title":"synthetic storage fixture","date":"2032-12-22"})
        assert db.is_file()
        _,host=launch(["--background"],env);time.sleep(1);assert not exited(host)
        _,move=launch(["--relocate-data",db,chosen],env)
        wait(lambda:exited(move),"move exited");assert win32process.GetExitCodeProcess(move)==0
        wait(lambda:exited(host),"old host stopped")
        assert not db.exists() and new.exists()
        assert json.loads((base/"DoRelay"/"data-location.json").read_text("utf-8"))==str(chosen)
        same=call("list_tasks",{"date":"2032-12-22"});assert len(same)==1 and same[0]["id"]==task["id"]
        call("update_task",{"id":task["id"],"revision":task["revision"],"title":"updated on new disk"})
        with sqlite3.connect(f"{new.as_uri()}?mode=ro",uri=True) as conn: assert conn.execute("select title from tasks").fetchone()[0]=="updated on new disk"
        conn.close()
        print("PASS: old desktop stopped, new desktop launched, same live MCP sees migrated data, new writes target only new DB",flush=True)
        _,quit_h=launch(["--quit"],env);wait(lambda:exited(quit_h),"quit");
        pid,h=launch(["--uninstall-data"],env);answer(pid,C.IDNO);wait(lambda:exited(h),"keep");assert win32process.GetExitCodeProcess(h)==0 and new.is_file()
        pid,h=launch(["--uninstall-data"],env);answer(pid,C.IDYES);wait(lambda:exited(h),"delete");assert win32process.GetExitCodeProcess(h)==0 and not new.exists() and keep.exists()
        print("PASS: real native confirmation defaults to No, retain and delete paths, unrelated file untouched",flush=True)
    finally:
        mcp.stdin.close();mcp.wait(timeout=5)
        _,h=launch(["--quit"],env);wait(lambda:exited(h),"final quit")
if __name__=="__main__":
    try:main()
    finally:
        for h in handles:h.Close()
        desk.CloseDesktop()
