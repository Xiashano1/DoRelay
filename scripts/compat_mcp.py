"""Test DoRelay's database compatibility against a fake legacy profile.

Optional --legacy-v01 and --legacy-v02 point to early DayCue preview server
binaries. Without them, this creates a synthetic schema-v1 database instead.
All paths used for data are inside a new temporary QA directory.
"""
from current_build import build_dir
import argparse, datetime as dt, json, os, pathlib, sqlite3, subprocess, tempfile
from contextlib import closing
root=pathlib.Path(__file__).resolve().parents[1]
parser=argparse.ArgumentParser()
parser.add_argument("server", nargs="?", type=pathlib.Path, default=build_dir(root)/"dorelay-mcp.exe")
parser.add_argument("--legacy-v01", type=pathlib.Path)
parser.add_argument("--legacy-v02", type=pathlib.Path)
opts=parser.parse_args()
if bool(opts.legacy_v01)!=bool(opts.legacy_v02):parser.error("Provide both legacy binaries or neither")
new=opts.server.resolve()
base_env={k:v for k,v in os.environ.items() if k.upper() not in ("DORELAY_DB","DAYCUE_DB")}
def call(exe,name,args,env):
    p=subprocess.Popen([str(exe.resolve())],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8")
    def rpc(request):
        p.stdin.write(json.dumps(request)+"\n");p.stdin.flush()
        if "id" not in request:return
        while True:
            line=p.stdout.readline()
            if not line:raise RuntimeError(p.stderr.read())
            obj=json.loads(line)
            if obj.get("id")==request["id"]:
                assert "error" not in obj,obj
                r=obj["result"];assert not r.get("isError"),r
                return r
    try:
        rpc({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"compat-fixture","version":"1"},"capabilities":{}}})
        rpc({"jsonrpc":"2.0","method":"notifications/initialized","params":{}})
        r=rpc({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}})
        return json.loads(r["content"][0]["text"])
    finally:
        p.stdin.close()
        try:p.wait(timeout=5)
        except subprocess.TimeoutExpired:p.kill();p.wait()
with tempfile.TemporaryDirectory(prefix="dorelay-compat-") as tmp:
    test_root=pathlib.Path(tmp)
    profile=test_root/"old-profile"
    legacy=profile/"DayCue"/"daycue.sqlite3"
    current=profile/"DoRelay"/"dorelay.sqlite3"
    old_env={**base_env,"LOCALAPPDATA":str(profile),"DAYCUE_DB":str(legacy)}
    new_env={**base_env,"LOCALAPPDATA":str(profile)}
    day=(dt.date.today()+dt.timedelta(days=1)).isoformat()
    if opts.legacy_v01:
        old=call(opts.legacy_v01,"add_task",{"title":"Legacy fixture","date":day},old_env)
    else:
        legacy.parent.mkdir(parents=True)
        with closing(sqlite3.connect(legacy)) as db:
            db.execute("CREATE TABLE tasks (id INTEGER PRIMARY KEY AUTOINCREMENT,title TEXT NOT NULL,day TEXT NOT NULL,clock TEXT,due_at INTEGER,done INTEGER NOT NULL DEFAULT 0,notified INTEGER NOT NULL DEFAULT 0,rev INTEGER NOT NULL DEFAULT 1)")
            db.execute("INSERT INTO tasks(title,day) VALUES(?,?)",("Legacy fixture",day))
            db.execute("PRAGMA user_version=1")
            db.commit()
        old={"id":1,"revision":1}
    assert legacy.is_file() and not current.exists()
    view=call(new,"get_next_task",{"date":day},new_env)
    assert view["next"]["id"]==old["id"] and view["current"] is None
    pin=call(new,"set_focus_task",{"date":day,"id":old["id"],"revision":old["revision"],"focus_revision":view["focus_revision"]},new_env)
    batch=call(new,"add_tasks_batch",{"date":day,"tasks":[{"title":"New fixture"}],"request_id":"compat"},new_env)
    assert not current.exists(),"DoRelay ignored the existing legacy database"
    if opts.legacy_v01:
        assert len(call(opts.legacy_v01,"list_tasks",{"date":day},old_env))==2
        assert len(call(opts.legacy_v02,"list_tasks",{"date":day},old_env))==2
        call(opts.legacy_v02,"set_task_done",{"id":old["id"],"revision":old["revision"],"done":True},old_env)
    else:
        call(new,"set_task_done",{"id":old["id"],"revision":old["revision"],"done":True},new_env)
    future=call(new,"get_next_task",{"date":day},new_env)
    assert future["pin"] is None and future["next"]["id"]==batch[0]["id"]
    with closing(sqlite3.connect(legacy)) as db:
        assert db.execute("pragma user_version").fetchone()==(1,)
        assert db.execute("select count(*) from tasks").fetchone()==(2,)
    fresh=test_root/"fresh-profile"
    fresh_env={**base_env,"LOCALAPPDATA":str(fresh)}
    assert call(new,"list_tasks",{"date":day},fresh_env)==[]
    assert (fresh/"DoRelay"/"dorelay.sqlite3").is_file() and not (fresh/"DayCue").exists()
    assert len(call(new,"list_tasks",{"date":day},{**fresh_env,"DAYCUE_DB":str(legacy)}))==2
    explicit=test_root/"explicit.sqlite3"
    assert call(new,"list_tasks",{"date":day},{**fresh_env,"DAYCUE_DB":str(legacy),"DORELAY_DB":str(explicit)})==[]
    assert explicit.is_file()
    print("PASS: fake profile legacy default used in place, new default on fresh profile, DORELAY_DB precedence, DAYCUE_DB alias, schema version and tasks retained.")
    if opts.legacy_v01:print("PASS: two real early preview binaries retain read/write compatibility.")
