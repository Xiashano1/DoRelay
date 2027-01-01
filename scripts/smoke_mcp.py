"""Exercise the released MCP server over stdio against a fresh throwaway DB."""
from current_build import build_dir
import json, os, pathlib, subprocess, tempfile, sys, datetime as dt
root=pathlib.Path(__file__).resolve().parents[1]
exe=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else build_dir(root)/"dorelay-mcp.exe"
with tempfile.TemporaryDirectory(prefix="dorelay-mcp-") as tmp:
    env={**os.environ,"DORELAY_DB":str(pathlib.Path(tmp)/"test.sqlite3")}
    proc=subprocess.Popen([str(exe)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8",env=env)
    seq=0
    def rpc(name,params,notify=False):
        global seq
        seq+=1; body={"jsonrpc":"2.0","method":name,"params":params}
        if not notify: body["id"]=seq
        proc.stdin.write(json.dumps(body,ensure_ascii=False)+"\n");proc.stdin.flush()
        if notify:return
        while True:
            line=proc.stdout.readline()
            if not line:raise RuntimeError("MCP server closed")
            data=json.loads(line)
            if data.get("id")==seq:
                assert "error" not in data,data
                return data["result"]
    def call(name,args,ok=True):
        r=rpc("tools/call",{"name":name,"arguments":args})
        assert bool(r.get("isError",False)) != ok,r
        return json.loads(r["content"][0]["text"]) if ok else r
    try:
        init=rpc("initialize",{"protocolVersion":"2025-06-18","clientInfo":{"name":"dorelay-smoke","version":"1"},"capabilities":{}})
        assert "tools" in init["capabilities"],init
        rpc("notifications/initialized",{},True)
        tools=rpc("tools/list",{})
        assert {t["name"] for t in tools["tools"]}=={"list_tasks","add_task","update_task","set_task_done","snooze_task","add_tasks_batch","get_next_task","set_focus_task","clear_focus_task","get_planning_context","get_planning_guide","update_tasks_batch"}|{"get_task_lists","get_list_items","create_task_list","rename_task_list","remove_task_list","add_list_item","update_list_item","delete_list_item"}|{"list_daily_habits","list_habit_definitions","create_habit","rename_habit","set_habit_archived","set_habit_done","get_habit_history"}
        day="2030-03-01"; t=call("add_task",{"title":"原生任务","date":day,"time":"08:30"}); assert t["id"]>0
        u=call("update_task",{"id":t["id"],"revision":t["revision"],"title":"更新后的任务"})
        call("update_task",{"id":t["id"],"revision":t["revision"],"title":"stale"},ok=False)
        assert call("list_tasks",{"date":day})[0]["title"]=="更新后的任务"
        s=call("snooze_task",{"id":u["id"],"revision":u["revision"],"minutes":10}); assert s["due_at"]
        d=call("set_task_done",{"id":s["id"],"revision":s["revision"],"done":True});assert d["done"]
        assert call("list_tasks",{"date":s["date"]})[0]["done"] is True
        call("add_task",{"title":"invalid","date":"2030-02-30"},ok=False)
        today=dt.date.today().isoformat()
        before=call("list_tasks",{"date":today})
        call("add_tasks_batch",{"date":today,"tasks":[{"title":"valid"},{"title":"bad","time":"98:00"}],"request_id":"atomic"},ok=False)
        assert call("list_tasks",{"date":today})==before
        request={"date":today,"tasks":[{"title":"主线任务"},{"title":"下一项"}],"request_id":"daily-plan"}
        batch=call("add_tasks_batch",request); assert len(batch)==2
        assert [x["id"] for x in call("add_tasks_batch",request)]==[x["id"] for x in batch]
        call("add_tasks_batch",{**request,"tasks":[{"title":"different"}]},ok=False)
        assert len(call("list_tasks",{"date":today}))==len(before)+2
        view=call("get_next_task",{"date":today});assert view["current"]["id"]==batch[0]["id"] and view["next"]["id"]==batch[1]["id"]
        chosen=batch[1];args={"date":today,"focus_revision":view["focus_revision"],"id":chosen["id"],"revision":chosen["revision"]}
        pinned=call("set_focus_task",args);assert pinned["current"]["id"]==chosen["id"] and pinned["current_source"]=="ai"
        call("set_focus_task",args,ok=False); call("clear_focus_task",{"date":today,"focus_revision":view["focus_revision"]},ok=False)
        done=call("set_task_done",{"id":chosen["id"],"revision":chosen["revision"],"done":True})
        assert call("get_next_task",{"date":today})["current"]["id"]==batch[0]["id"]
        clear=call("clear_focus_task",{"date":today,"focus_revision":pinned["focus_revision"]});assert clear["pin"] is None
        tomorrow=(dt.date.today()+dt.timedelta(days=1)).isoformat();future=call("add_task",{"date":tomorrow,"title":"tomorrow","time":"09:00"})
        future_view=call("get_next_task",{"date":tomorrow});assert future_view["current"] is None and future_view["next"]["id"]==future["id"]
        block=call("add_task",{"title":"interval","date":day,"time":"09:00-10:30"})
        assert block["time"]=="09:00" and block["duration_minutes"]==90
        renamed=call("update_task",{"id":block["id"],"revision":block["revision"],"title":"interval rename"})
        assert renamed["duration_minutes"]==90
        overnight=call("update_task",{"id":block["id"],"revision":renamed["revision"],"time":"23:00-01:00"})
        assert overnight["time"]=="23:00" and overnight["duration_minutes"]==120
        req={"date":day,"tasks":[{"title":"interval batch","time":"13:00-14:15"}],"request_id":"block"}
        block_batch=call("add_tasks_batch",req)
        assert block_batch[0]["duration_minutes"]==75
        assert call("add_tasks_batch",req)[0]["id"]==block_batch[0]["id"]
        call("add_tasks_batch",{**req,"tasks":[{"title":"interval batch","time":"13:00-14:30"}]},ok=False)
        assert any(t.get("duration_minutes")==120 for t in call("get_planning_context",{"date":day})["tasks"])
        # A list task is the same ID in the calendar, not a duplicate.
        inbox=next(l for l in call("get_task_lists",{}) if l["id"]==1)
        li=call("create_task_list",{"name":"Fixture Work"})
        x=call("add_list_item",{"list_id":li["id"],"title":"Undated","notes":"fixture note"})
        assert x["date"] is None and all(t["id"]!=x["id"] for t in call("list_tasks",{"date":day}))
        assert call("get_list_items",{"list_id":li["id"],"undated_only":True})["items"][0]["id"]==x["id"]
        y=call("update_list_item",{"id":x["id"],"revision":x["revision"],"date":day,"time":"11:30-12:00"})
        assert y["id"]==x["id"] and any(t["id"]==x["id"] for t in call("list_tasks",{"date":day}))
        call("update_list_item",{"id":x["id"],"revision":x["revision"],"title":"stale"},ok=False)
        renamed_list=call("rename_task_list",{"list_id":li["id"],"revision":li["revision"],"name":"Fixture renamed"})
        call("remove_task_list",{"list_id":li["id"],"revision":renamed_list["revision"]})
        moved=next(t for t in call("get_list_items",{"list_id":inbox["id"],"limit":100})["items"] if t["id"]==x["id"])
        assert moved["notes"]=="fixture note" and moved["date"]==day
        call("delete_list_item",{"id":moved["id"],"revision":moved["revision"]})
        assert all(t["id"]!=x["id"] for t in call("list_tasks",{"date":day}))
        # Repeating routines are a separate domain; reading tomorrow never makes a task or checks it off.
        assert call("list_daily_habits",{})["items"]==[]
        h=call("create_habit",{"title":"Routine fixture"})
        one=call("list_daily_habits",{"date":today,"limit":1})
        assert len(one["items"])==1 and one["items"][0]["id"]==h["id"] and not one["items"][0]["done"]
        assert call("list_daily_habits",{"date":today,"limit":1,"offset":one["next_offset"]})["items"]==[]
        checked=call("set_habit_done",{"id":h["id"],"revision":h["revision"],"date":today,"done":True})
        assert checked["done"] and call("set_habit_done",{"id":h["id"],"revision":h["revision"],"date":today,"done":True})==checked
        call("set_habit_done",{"id":h["id"],"revision":h["revision"],"date":today,"done":False},ok=False)
        call("set_habit_done",{"id":h["id"],"revision":checked["revision"],"date":tomorrow,"done":True},ok=False)
        assert not call("list_daily_habits",{"date":tomorrow})["items"][0]["done"]
        r=call("rename_habit",{"id":h["id"],"revision":checked["revision"],"title":"Updated routine"})
        a=call("set_habit_archived",{"id":h["id"],"revision":r["revision"],"archived":True})
        assert call("list_daily_habits",{})["items"]==[]
        assert call("list_habit_definitions",{"include_archived":True})["items"][0]["archived"]
        assert call("get_habit_history",{"id":h["id"],"from":today,"through":today})==[today]
        r=call("set_habit_archived",{"id":h["id"],"revision":a["revision"],"archived":False})
        assert call("list_daily_habits",{})["items"][0]["done"]
        assert not any(t["title"]=="Updated routine" for t in call("list_tasks",{"date":today}))
        assert not call("set_habit_done",{"id":h["id"],"revision":r["revision"],"date":today,"done":False})["done"]
        assert call("get_habit_history",{"id":h["id"],"from":today,"through":today})==[]
        print("PASS: 27 MCP tools, local-date habits and check-ins, archive/restore/history, original CRUD, batches, focus, interval tasks, lists, undated scheduling, revision conflicts and safe list removal")
    finally:
        proc.stdin.close()
        try:proc.wait(timeout=5)
        except subprocess.TimeoutExpired:proc.kill();proc.wait()
