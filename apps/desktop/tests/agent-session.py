"""Check the real stdio launcher, with no inspector or external model."""
import json
import os
from pathlib import Path
import select
import subprocess as sp
import time

assert __debug__ and os.environ["TANDEM_WINDOW_TEST"] == "isolated"
assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
sp.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1", "/session",
        "org.tandem.Test.SetState", "string:active"], check=True, stdout=sp.DEVNULL, timeout=5)
runtime = Path(os.environ["XDG_RUNTIME_DIR"])
cmd = Path(os.environ["TANDEM_DESKTOP_DIR"]) / "tools/tandem-agent"
target = dict(app_id="org.tandem.Windows",action_id="request_layout")
for writing in [False, True]:
    start = time.monotonic()
    p = sp.Popen([cmd] + (["--allow-layout"] if writing else []), stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)
    def rpc(i, method, **args):
        doc = dict(jsonrpc="2.0", method=method, params=args)
        if i is not None:
            doc["id"]=i
        p.stdin.write(json.dumps(doc).encode()+b"\n")
        while i is not None:
            assert select.select([p.stdout],[],[],15)[0], "MCP server stalled"
            row = p.stdout.readline()
            assert row, "MCP server exited"
            packet=json.loads(row)
            if packet.get("id") == i:
                return packet
    def tool(i,name,**args):
        return rpc(i,"tools/call",name=name,arguments=args)
    try:
        answer=rpc(1,"initialize",protocolVersion="2025-06-18",capabilities={},
                   clientInfo={"name":"first-run","version":"1"})
        assert "result" in answer
        rpc(None,"notifications/initialized")
        tools=rpc(2,"tools/list")["result"]["tools"]
        assert len(tools)==4
        assert next(t for t in tools if t["name"]=="call_action")["annotations"]["readOnlyHint"] != writing
        apps=tool(3,"search_apps")["result"]["structuredContent"]["apps"]
        assert [a["id"] for a in apps]==["org.tandem.Windows"]
        # The provider must wait for a usable workspace before registering.
        result=tool(4,"call_action",app_id=target["app_id"],action_id="get_context",args={})
        state=result["result"]["structuredContent"]
        assert {w["app"] for w in state["windows"]}=={"files","notes"} and state["active"]=="notes"
        assert "guide" in state and "title" not in json.dumps(state)
        description=apps[0]["description"]
        if writing:
            assert "request_layout" in state["guide"] and "request_undo" in state["guide"]
        else:
            assert "Read-only" in description and "Read-only" in state["guide"]
            assert not any(name in state["guide"]+description for name in
                           ("request_layout", "request_album", "request_undo"))
            print("PASS temporary workspace advertises read-only discovery and guidance", flush=True)
        elapsed=time.monotonic()-start
        if not writing:
            denied=tool(77,"call_action",**target,args={"app":"notes","layout":"max","revision":state["revision"]})
            assert "error" in denied or denied["result"].get("isError")
            p.stdin.close()
        else:
            p.terminate()
        assert p.wait(timeout=10)==0
        assert not list(runtime.glob("ta-*")), "Temporary grant not removed"
        print("PASS stdio launch, tool discovery, context and cleanup", "prompted" if writing else "read-only",
              "ready in %.2f s"%elapsed,flush=True)
    finally:
        if p.poll() is None:
            p.terminate()
            p.wait(timeout=5)

demo = cmd.with_name("window-demo")
checked = sp.run([demo],capture_output=True,timeout=30,check=False)
assert checked.returncode==0, checked.stderr[-520:]
assert "只读检查通过" in checked.stdout.decode()
assert not list(runtime.glob("ta-*"))
print("PASS interactive demo in default read-only mode")

# No inspector and no local input. Even an opted-in client must not apply.
checked = sp.run([demo, "--split"],capture_output=True,timeout=36,check=False)
assert checked.returncode==0, checked.stderr[-520:]
trace = checked.stdout.decode()
assert "请在桌面确认" in trace and "未收到成功回执" in trace and "分屏已验证" not in trace
assert not list(runtime.glob("ta-*"))
print("PASS unattended demo refused, private session removed")
