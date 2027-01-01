"""Real stdio onboarding test; uses only an isolated fixture DB."""
from current_build import build_dir
from pathlib import Path
import datetime as dt, json, os, subprocess, tempfile, sys
root=Path(__file__).resolve().parents[1]
server=Path(sys.argv[1]) if len(sys.argv)>1 else build_dir(root)/"dorelay-mcp.exe"
with tempfile.TemporaryDirectory(prefix="dorelay-agent-") as tmp:
    env={**os.environ,"DORELAY_DB":str(Path(tmp)/"agent.db")}
    p=subprocess.Popen([str(server)],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding="utf-8")
    seq=0
    def rpc(method,params, *, success=True, notify=False):
        global seq
        seq+=1; q={"jsonrpc":"2.0","method":method,"params":params}
        if not notify:q["id"]=seq
        p.stdin.write(json.dumps(q,ensure_ascii=False)+"\n");p.stdin.flush()
        if notify:return None
        while True:
            line=p.stdout.readline()
            if not line:raise RuntimeError(p.stderr.read())
            r=json.loads(line)
            if r.get("id")==seq:
                assert ("error" not in r)==success,r
                return r.get("result") if success else r["error"]
    def tool(name,args=None, *, success=True):
        r=rpc("tools/call",{"name":name,"arguments":args or {}})
        assert bool(r.get("isError",False))!=success,r
        return json.loads(r["content"][0]["text"]) if success else r
    try:
        init=rpc("initialize",{"protocolVersion":"2025-06-18","clientInfo":{"name":"dorelay-agent-qa","version":"1"},"capabilities":{}})
        assert "tools" in init["capabilities"] and "prompts" in init["capabilities"]
        assert "get_planning_context" in init["instructions"] and "Only apply user-authorized changes" in init["instructions"]
        rpc("notifications/initialized",{},notify=True)
        table={x["name"]:x for x in rpc("tools/list",{})["tools"]}
        old={"list_tasks","add_task","update_task","set_task_done","snooze_task","add_tasks_batch","get_next_task","set_focus_task","clear_focus_task"}
        assert set(table)==old|{"get_planning_context","get_planning_guide","update_tasks_batch"}|{"get_task_lists","get_list_items","create_task_list","rename_task_list","remove_task_list","add_list_item","update_list_item","delete_list_item"}|{"list_daily_habits","list_habit_definitions","create_habit","rename_habit","set_habit_archived","set_habit_done","get_habit_history"}
        for name in ("list_tasks","get_next_task","get_planning_context","get_planning_guide","get_task_lists","get_list_items","list_daily_habits","list_habit_definitions","get_habit_history"):
            assert table[name]["annotations"]["readOnlyHint"] is True
        for name in ("add_task","update_tasks_batch","set_focus_task"):
            assert table[name]["annotations"]["readOnlyHint"] is False
        ctx=tool("get_planning_context")
        assert not ctx["tasks"] and ctx["writes_authorized_by_this_read"] is False
        clock=ctx["clock"]; local=dt.datetime.now().astimezone()
        assert clock["local_date"]==local.date().isoformat()
        assert clock["utc_offset_seconds"]==int(local.utcoffset().total_seconds())
        assert clock["source"]=="computer_local_operating_system"
        if os.name=="nt":assert clock["timezone_id_type"]=="windows" and clock["timezone_id"]
        day=ctx["selected_date"]
        guide=tool("get_planning_guide")
        assert guide["name"]=="dorelay-planner" and "Only write within the user's explicit authorization" in guide["content"]
        prompts=rpc("prompts/list",{})["prompts"];assert {x["name"] for x in prompts}=={"plan_day","replan_day"}
        for name in ("plan_day","replan_day"):
            prompt=rpc("prompts/get",{"name":name,"arguments":{"date":day}})
            assert "not permission to write" in prompt["messages"][0]["content"]["text"]
            assert day in prompt["messages"][0]["content"]["text"]
        rpc("prompts/get",{"name":"plan_day","arguments":{"date":"2026-02-30"}},success=False)
        rpc("prompts/get",{"name":"unknown"},success=False)
        assert tool("list_tasks",{"date":day})==[],"Onboarding unexpectedly wrote a task"
        batch=tool("add_tasks_batch",{"date":day,"tasks":[{"title":"A"},{"title":"B"},{"title":"C"}],"request_id":"guide-test"})
        other=(dt.date.fromisoformat(day)+dt.timedelta(days=1)).isoformat()
        tool("add_task",{"date":other,"title":"OTHER_DAY_TEST_SENTINEL"})
        one=tool("get_planning_context",{"date":day,"limit":1})
        assert one["pagination"]=={"limit":1,"offset":0,"returned":1,"total":3,"next_offset":1},one
        assert "OTHER_DAY_TEST_SENTINEL" not in json.dumps(one)
        pages=[one["tasks"][0]["id"]]
        while one["pagination"]["next_offset"] is not None:
            one=tool("get_planning_context",{"date":day,"limit":1,"offset":one["pagination"]["next_offset"]})
            pages.append(one["tasks"][0]["id"])
        assert pages==[q["id"] for q in batch]
        tool("get_planning_context",{"date":day,"limit":101},success=False)
        a,b,c=batch
        changes=[{"id":a["id"],"revision":a["revision"],"title":"A revised"},{"id":b["id"],"revision":b["revision"]+1,"time":"12:00"}]
        tool("update_tasks_batch",{"changes":changes},success=False)
        after=tool("list_tasks",{"date":day})
        assert next(t for t in after if t["id"]==a["id"])==a
        tool("update_tasks_batch",{"changes":[changes[0],changes[0]]},success=False)
        complete=tool("set_task_done",{"id":c["id"],"revision":c["revision"],"done":True})
        tool("update_tasks_batch",{"changes":[changes[0],{"id":c["id"],"revision":complete["revision"],"title":"must not edit completed"}]},success=False)
        changes[1]["revision"]=b["revision"]
        updated=tool("update_tasks_batch",{"changes":changes})
        assert updated[0]["title"]=="A revised" and updated[1]["time"]=="12:00"
        readback=tool("get_planning_context",{"date":day})
        assert any(t["id"]==a["id"] and t["title"]=="A revised" for t in readback["tasks"])
        assert any(t["id"]==b["id"] and t["time"]=="12:00" for t in readback["tasks"])
        assert any(t["id"]==c["id"] and t["done"] for t in readback["tasks"])
        print("PASS: initialization, 27 tools + read-only hints, local clock/timezone, two standard prompts, guide, no task writes on onboarding, single-day paginated context, atomic adjustments/conflicts/completion protection, readback.",flush=True)
        print("Local timezone ID / offset:",clock["timezone_id"],clock["utc_offset_seconds"],flush=True)
    finally:
        p.stdin.close()
        try:p.wait(timeout=5)
        except subprocess.TimeoutExpired:p.kill();p.wait()
