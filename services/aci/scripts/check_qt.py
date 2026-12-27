#!/usr/bin/env python3
"""A live, read-only MCP query against an isolated Qt desktop, never a login."""
from contextlib import ExitStack
import argparse
import json
import os
from pathlib import Path
import select
import socket
import subprocess as sp
import tempfile
import time

from check_aci_errors import BIN, stop

APP = "org.tandem.SelectionDemo"
TARGET = {"app_id": APP, "action_id": "selection_count"}
NAMES = ["private-marker-A.txt", "private-marker-B.txt"]


def test(root, desktop, stack):
    env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", ACI_TRANSPORT="uds")
    for name in ("HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME",
                 "XDG_STATE_HOME", "XDG_CACHE_HOME"):
        folder = root / name
        folder.mkdir(mode=0o700)
        env[name] = str(folder)
    home = Path(env["HOME"])
    for name in NAMES:
        (home / name).write_text("fixture-only-content")
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.write_text(f'''[[providers]]
id = "{APP}"
executable = {json.dumps(str(BIN / "tandem-selection-demo"))}
[[clients]]
name = "demo-mcp"
executable = {json.dumps(str(BIN / "aci-mcp"))}
access = ["read"]
''')
    policy.chmod(0o600)

    def launch(*cmd, child_env=env, **options):
        process = sp.Popen(cmd, env=child_env, bufsize=0, **options)
        stack.callback(stop, process)
        return process

    qt = dict(env, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
              QT_SCALE_FACTOR="0.5", QML_DISABLE_DISK_CACHE="1", GIO_USE_VFS="local",
              DBUS_SESSION_BUS_ADDRESS="unix:path="+str(root/"no-bus"),
              DBUS_SYSTEM_BUS_ADDRESS="unix:path="+str(root/"no-bus"))
    if "TANDEM_QT_RUNTIME" in os.environ:
        qt["TANDEM_QT_RUNTIME"] = os.environ["TANDEM_QT_RUNTIME"]
    app = launch(desktop / "run.sh", "--fresh", "--offline", "--inspect", "--reduced-motion",
                 child_env=qt, stdin=sp.PIPE, stdout=sp.PIPE)

    def command(action="state", **kwargs):
        app.stdin.write(json.dumps(dict(action=action, **kwargs)).encode()+b"\n")
        assert select.select([app.stdout], [], [], 5)[0], "Qt inspector timed out"
        return json.loads(app.stdout.readline())

    def click(target, mod=0):
        until = time.monotonic()+6
        while True:
            hits = [row for row in command("items") if row[0] == target and min(row[2:4]) > 0]
            if hits:
                x, y = hits[-1][2:4]
                break
            assert time.monotonic() < until, "Expected test control not visible: "+target
            time.sleep(0.05)
        for event in ("move", "press", "release"):
            command(event, x=x, y=y, mod=mod)
            time.sleep(0.04)
        time.sleep(0.18)

    # The Qt inspector stays inside the test driver. The only permitted output
    # toward Rust is one count byte or 255 for an unavailable view.
    def count():
        s = command()
        f = s.get("files")
        if (s.get("active") != "files" or s.get("locked") is not False or s.get("welcome")
                or s.get("panel") or s.get("widgets") or not f or f.get("overlay")
                or f.get("folder") != str(home) or f.get("reading")):
            return 255
        selected = f["selected"]
        if not set(selected).issubset({str(home/n) for n in NAMES}):
            return 255
        return len(selected)

    manager = launch(BIN/"aci-manager", "--uds-only")
    until = time.monotonic()+10
    while not (root/"XDG_RUNTIME_DIR/aci/manager.sock").is_socket():
        assert manager.poll() is None and time.monotonic() < until, "Manager did not start"
        time.sleep(0.04)
    bridge, peer = socket.socketpair()
    stack.enter_context(bridge)
    with peer:
        provider = launch(BIN/"tandem-selection-demo", "--isolated-qt-test", stdin=peer)
    while True:
        p = sp.run([BIN/"aci-cli", "list"], env=env, capture_output=True, timeout=4)
        if p.returncode == 0 and any(r["allowed"] and r["available"] for r in json.loads(p.stdout)):
            break
        assert provider.poll() is None and time.monotonic() < until, "Provider did not register"
        time.sleep(0.05)
    # CLI has no grant. MCP is the only authorized test caller.
    blocked = sp.run([BIN/"aci-cli", "invoke", APP, "selection_count", "{}"],
                     env=env, capture_output=True, timeout=5)
    assert blocked.returncode and json.loads(blocked.stderr)["code"] == "AccessDenied", blocked
    mcp = launch(BIN/"aci-mcp", stdin=sp.PIPE, stdout=sp.PIPE)

    def rpc(rid, method, **params):
        query = {"jsonrpc":"2.0", "method":method, "params":params}
        if rid is not None:
            query["id"] = rid
        mcp.stdin.write(json.dumps(query).encode()+b"\n")
        deadline = time.monotonic()+9
        while rid is not None:
            ready = select.select([bridge, mcp.stdout], [], [], max(0,deadline-time.monotonic()))[0]
            assert ready, "MCP response timed out"
            if bridge in ready:
                assert bridge.recv(1) == b"?"
                bridge.sendall(bytes([count()]))
            if mcp.stdout in ready:
                line = mcp.stdout.readline()
                assert line, "MCP exited"
                assert all(v.encode() not in line for v in ("private-marker", "fixture-only-content", str(root)))
                msg = json.loads(line)
                if msg.get("id") == rid:
                    return msg

    rpc(1, "initialize", protocolVersion="2025-06-18", capabilities={},
        clientInfo={"name":"tandem-qt-test", "version":"1"})
    rpc(None, "notifications/initialized")
    tools = rpc(2, "tools/list")["result"]["tools"]
    assert {t["name"] for t in tools} == {"search_apps","list_actions","describe_action","call_action"}

    def tool(rid, name, **args):
        return rpc(rid, "tools/call", name=name, arguments=args)["result"]

    assert [a["id"] for a in tool(3,"search_apps")["structuredContent"]["apps"]] == [APP]
    actions = tool(4,"list_actions",app_id=APP)["structuredContent"]["actions"]
    assert [(a["id"],a["effect"]) for a in actions] == [("selection_count","read")]
    assert tool(5,"describe_action",**TARGET)["structuredContent"]["effect"] == "read"

    def expect(rid, n):
        result = tool(rid, "call_action", **TARGET, args={})
        if n is None:
            assert result.get("isError"), result
        else:
            assert result.get("structuredContent") == {"count": n}, result
        print("MCP selection_count", "unavailable" if n is None else n, flush=True)

    expect(6,None)
    click("dock-files")
    time.sleep(.45)
    expect(7,0)
    click("fm-entry-0-"+NAMES[0])
    expect(8,1)
    click("fm-entry-0-"+NAMES[1], 0x04000000)
    expect(9,2)
    click("files-minimize")
    time.sleep(.35)
    expect(10,None)
    assert all((home / n).read_text()=="fixture-only-content" for n in NAMES)
    print("PASS Qt → read-only provider → ACI → MCP, default denial and no fixture paths in responses")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", type=Path, help="Built tandem desktop directory containing run.sh")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tandem-qt-", dir="/tmp") as tmp, ExitStack() as stack:
        test(Path(tmp), options.desktop.resolve(strict=True), stack)
