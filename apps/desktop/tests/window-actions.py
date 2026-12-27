#!/usr/bin/env python3
"""Exercise Rust ACI → Wayland/QML under a private compositor and fake login1."""
from contextlib import ExitStack
import argparse
from itertools import count
import json
import os
from pathlib import Path
import select
import subprocess as sp
import tempfile
import time

APP = "org.tandem.Windows"
LAYOUT = "request_layout"
UNDO = "request_undo"


class ProviderUnavailable(AssertionError):
    pass


def wait(check, message, seconds=7):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = check()
        if value:
            return value
        time.sleep(.07)
    raise AssertionError(message)


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()


def send(proc, obj):
    proc.stdin.write(json.dumps(obj).encode() + b"\n")


def receive(proc, timeout, source):
    assert select.select([proc.stdout], [], [], timeout)[0], source + " did not reply"
    line = proc.stdout.readline()
    assert line, source + " exited"
    return json.loads(line)


def run(theme, root, stack):
    env = dict(os.environ, ACI_TRANSPORT="uds", QT_QPA_PLATFORM="wayland", GIO_USE_VFS="local")
    for key in ("ACI_TOKEN", "TANDEM_WISH_URL", "TANDEM_SEMANTIC_DIR", "DISPLAY"):
        env.pop(key, None)
    for key in ("HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_DATA_HOME"):
        d = root / key
        d.mkdir(mode=0o700)
        env[key] = str(d)
    desktop = Path(env["TANDEM_DESKTOP_DIR"]).resolve(strict=True)
    binary = Path(env["ACI_BIN_DIR"]).resolve(strict=True)
    sock = Path(env["XDG_RUNTIME_DIR"]) / "aci/manager.sock"
    assert not sock.exists(), "Expected a private, unused ACI runtime"
    config = Path(env["XDG_CONFIG_HOME"]) / "aci/config.toml"
    config.parent.mkdir(mode=0o700)
    with config.open("x") as out:
        config.chmod(0o600)
        print(f'[[providers]]\nid="{APP}"\nexecutable={json.dumps(str(desktop/"tandem-windows"))}', file=out)
        for name, grants in (("aci-cli", ["read"]), ("aci-mcp", ["read", "write"])):
            print(f'[[clients]]\nname="{name}"\nexecutable={json.dumps(str(binary/name))}', file=out)
            print("access=" + json.dumps(grants), file=out)

    def launch(*args):
        proc = sp.Popen(args, env=env, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)
        stack.callback(stop, proc)
        return proc

    def session(state):
        sp.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
                "/session", "org.tandem.Test.SetState", "string:" + state],
               check=True, stdout=sp.DEVNULL, timeout=4, env=env)
        time.sleep(.45)

    def cli(*args):
        return sp.run([binary / "aci-cli", *args], capture_output=True, timeout=6, env=env)

    def registered():
        assert manager.poll() is None and app.poll() is None, "Manager or desktop exited early"
        response = cli("list")
        return response.returncode == 0 and any(
            item["allowed"] and item["available"] and item["manifest"]["id"] == APP
            for item in json.loads(response.stdout))

    session("active")
    manager = launch(binary / "aci-manager", "--uds-only")
    wait(sock.is_socket, "No ACI manager socket")
    app = launch(desktop / "run.sh", "--offline", "--fresh", "--inspect", "--reduced-motion",
                 "--aci-windows", "--" + theme)
    wait(registered, "Desktop did not register the window provider", 12)
    mcp = launch(binary / "aci-mcp")

    def qt(action="state", **kwargs):
        send(app, dict(action=action, **kwargs))
        return receive(app, 5, "Qt inspector")

    def item(name):
        return next((row[2:4] for row in reversed(qt("items"))
                     if row[0] == name and min(row[2:4]) > 0), None)

    def click(name):
        x, y = wait(lambda: item(name), "Missing QML control " + name)
        for event in ("move", "press", "release"):
            qt(event, x=x, y=y)
            time.sleep(.035)
        time.sleep(.16)

    def capture(label):
        if env.get("CAPTURE_DIR"):
            out = Path(env["CAPTURE_DIR"]).resolve()
            out.mkdir(parents=True, exist_ok=True)
            path = out / f"windows-{label}-{theme}.png"
            qt("move", x=1260, y=670)
            time.sleep(.25)
            qt("capture", file=str(path))
            assert path.stat().st_size > 12000, "Empty desktop capture"

    def geometry():
        return {row[0]: row[2:9] for row in qt()["frames"] if row[0] in ("files", "notes")}

    ids = count(1)
    cancelled = set()

    def begin(method, **params):
        rid = next(ids)
        send(mcp, dict(jsonrpc="2.0", id=rid, method=method, params=params))
        return rid

    def reply(rid, reject=False, limit=8):
        deadline = time.monotonic() + limit
        while time.monotonic() < deadline:
            packet = receive(mcp, max(0, deadline-time.monotonic()), "MCP")
            if "id" not in packet or packet["id"] in cancelled:
                continue
            assert packet["id"] == rid, "Unmatched MCP reply"
            assert str(root) not in json.dumps(packet), "Test path disclosed over MCP"
            result = packet.get("result", {})
            failed = "error" in packet or bool(result.get("isError"))
            if reject:
                assert failed, "Expected the request to be refused"
                return
            if failed:
                error = packet.get("error", {})
                if "content" in result:
                    error = json.loads(result["content"][0]["text"])
                reason = (error.get("suberr") or {}).get("reason") if isinstance(error.get("suberr"), dict) else ""
                message = f"MCP request {rid} failed ({error.get('code')}, {reason})"
                if error.get("code") == "ProviderFailed" and reason == "Unavailable":
                    raise ProviderUnavailable(message)
                raise AssertionError(message)
            return result.get("structuredContent", result)
        raise AssertionError("MCP response deadline exceeded")

    def tool(name, **args):
        return begin("tools/call", name=name, arguments=args)

    def call(action, args):
        return tool("call_action", app_id=APP, action_id=action, args=args)

    def context():
        state = reply(call("get_context", {}))
        assert set(state) == {"revision", "active", "windows", "guide", "undo_available"}
        assert state["revision"] and state["guide"]
        assert all(set(w) == {"app", "layout"} for w in state["windows"])
        return state

    def split(state):
        return dict(revision=state["revision"], app="files", layout="left", pair="notes")

    def preview(action, args):
        before = geometry()
        rid = call(action, args)
        wait(lambda: item("wa-accept") and item("wa-decline"), "No native preview for " + action)
        assert geometry() == before, "Layout changed without confirmation"
        return rid

    def apply():
        rid = preview(LAYOUT, split(context()))
        click("wa-accept")
        done = reply(rid)
        assert done["status"] == "applied" and done["receipt"]
        wait(lambda: item("wa-undo"), "No undo after successful request")
        frames = geometry()
        assert frames["files"][-1] == "left" and frames["notes"][-1] == "right"
        assert frames["files"][0] + frames["files"][2] <= frames["notes"][0]
        state = context()
        assert state["revision"] == done["revision"] and state["undo_available"]
        return dict(revision=done["revision"], receipt=done["receipt"])

    reply(begin("initialize", protocolVersion="2025-06-18", capabilities={},
                clientInfo={"name": "tandem-window-test", "version": "1"}))
    send(mcp, dict(jsonrpc="2.0", method="notifications/initialized", params={}))
    assert {t["name"] for t in reply(begin("tools/list"))["tools"]} == {
        "search_apps", "list_actions", "describe_action", "call_action"}
    assert [a["id"] for a in reply(tool("search_apps"))["apps"]] == [APP]
    actions = reply(tool("list_actions", app_id=APP))["actions"]
    assert {a["id"]: a["effect"] for a in actions} == {"get_context": "read", LAYOUT: "write", UNDO: "write"}
    for action in actions:
        detail = reply(tool("describe_action", app_id=APP, action_id=action["id"]))
        assert detail["input"]["additionalProperties"] is False
    click("dock-files")
    click("dock-notes")
    wait(lambda: qt()["active"] == "notes", "Expected notes in front")
    before = geometry()
    initial = context()
    assert initial["active"] == "notes" and {w["app"] for w in initial["windows"]} == {"files", "notes"}
    capture("before")
    args = split(initial)
    assert cli("invoke", APP, "get_context", "{}").returncode == 0
    blocked = cli("invoke", APP, LAYOUT, json.dumps(args))
    assert blocked.returncode and json.loads(blocked.stderr)["code"] == "AccessDenied"
    reply(call(LAYOUT, dict(args, approve=True)), reject=True)
    assert not item("wa-accept") and geometry() == before
    print("PASS MCP discovery, minimal context, read-only caller and injected approval refused", flush=True)

    rid = preview(LAYOUT, args)
    capture("preview")
    click("wa-decline")
    reply(rid, reject=True)
    assert geometry() == before and not item("wa-undo")
    receipt = apply()
    capture("split")
    reply(call(LAYOUT, args), reject=True)
    reply(call(UNDO, dict(receipt, receipt="0"*32)), reject=True)
    click("wa-undo")
    assert geometry() == before and not context()["undo_available"]
    reply(call(UNDO, receipt), reject=True)
    capture("restored")
    print("PASS preview, rejection, approved split, local exact undo and invalid receipts", flush=True)

    receipt = apply()
    rid = preview(UNDO, receipt)
    click("wa-accept")
    assert reply(rid)["status"] == "undone" and geometry() == before
    reply(call(UNDO, receipt), reject=True)
    assert not item("wa-undo")
    print("PASS MCP undo requires separate local approval, replay refused", flush=True)

    rid = preview(LAYOUT, dict(revision=context()["revision"], app="notes", layout="max"))
    click("wa-accept")
    assert reply(rid)["status"] == "applied"
    assert geometry()["notes"][-1] == "max" and geometry()["files"] == before["files"]
    click("wa-undo")
    assert geometry() == before
    print("PASS single-window maximize and exact local undo", flush=True)

    stale = split(context())
    rid = preview(LAYOUT, stale)
    click("dock-files")
    reply(rid, reject=True)
    click("dock-notes")
    assert not item("wa-accept") and context()["revision"] != stale["revision"]
    reply(call(LAYOUT, stale), reject=True)
    assert geometry() == before
    receipt = apply()
    click("notes-maximize")
    edited = geometry()
    assert edited["notes"][-1] == "max" and not item("wa-undo")
    reply(call(UNDO, receipt), reject=True)
    assert geometry() == edited
    print("PASS focus round trip invalidated preview and stale undo preserved manual edit", flush=True)

    def restored_context():
        # SetState returns before the desktop's debounced login1 reads complete.
        # Retry only this read after reactivation, never a write or a denial.
        try:
            return context()
        except ProviderUnavailable:
            return None

    for state in ("locked", "unknown", "inactive", "remote", "tty"):
        args = split(context())
        rid = preview(LAYOUT, args)
        session(state)
        reply(rid, reject=True)
        reply(call("get_context", {}), reject=True)
        assert not item("wa-accept") and geometry() == edited
        session("active")
        restored = wait(restored_context, f"Session unavailable after leaving {state}", 4)
        assert restored["revision"] != args["revision"]
        reply(call(LAYOUT, args), reject=True)
    print("PASS locked, unknown, inactive, remote and non-graphical sessions revoke access and approval", flush=True)
    # Cancellation cannot be turned into implicit user consent.
    rid = preview(LAYOUT, split(context()))
    cancelled.add(rid)
    send(mcp, dict(jsonrpc="2.0", method="notifications/cancelled",
                   params=dict(requestId=rid, reason="test cancellation")))
    wait(lambda: not item("wa-accept"), "Cancelled approval stayed on screen", 4)
    assert geometry() == edited and not context()["undo_available"]
    print("PASS MCP cancellation dismissed the live prompt", flush=True)

    if theme=="light":
        rid = preview(LAYOUT, split(context()))
        reply(rid, reject=True, limit=15)
        assert not item("wa-accept") and geometry() == edited
        print("PASS unattended request expired without changes", flush=True)
    elif theme=="dark":
        receipt = apply()
        edited = geometry()
        time.sleep(61)
        assert not item("wa-undo") and not context()["undo_available"]
        reply(call(UNDO, receipt), reject=True)
        assert geometry() == edited
        # Return to a different layout before trying the policy-change test.
        rid = preview(LAYOUT, dict(revision=context()["revision"], app="notes", layout="max"))
        click("wa-accept")
        assert reply(rid)["status"] == "applied"
        click("wa-dismiss")
        edited = geometry()
        assert edited["notes"][-1] == "max" and not context()["undo_available"]
        print("PASS 60-second undo expiry and explicit dismissal, layout preserved", flush=True)

    rid = preview(LAYOUT, split(context()))
    policy = config.read_text()
    downgraded = policy.replace('["read", "write"]', '["read"]')
    assert policy != downgraded
    config.write_text(downgraded)
    reply(rid, reject=True)
    assert not item("wa-accept") and geometry() == edited
    reply(call(LAYOUT, split(context())), reject=True)
    assert not item("wa-accept") and geometry() == edited
    print("PASS policy downgrade invalidated in-flight and subsequent writes", flush=True)
    send(app, {"action": "quit"})
    assert app.wait(timeout=6) == 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("theme", choices=["light", "dark"], nargs="?", default="light")
    opts = parser.parse_args()
    if not __debug__ or os.environ.get("TANDEM_WINDOW_TEST") != "isolated":
        parser.error("Requires an isolated Wayland test session with assertions enabled")
    assert os.environ["TANDEM_WINDOW_TEST"] == "isolated"
    assert os.environ["WAYLAND_DISPLAY"] and os.environ["DBUS_SESSION_BUS_ADDRESS"]
    assert os.environ["DBUS_SYSTEM_BUS_ADDRESS"] == os.environ["DBUS_SESSION_BUS_ADDRESS"]
    with tempfile.TemporaryDirectory(prefix="tandem-wa-") as profile, ExitStack() as stack:
        run(opts.theme, Path(profile), stack)
