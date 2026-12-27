#!/usr/bin/env python3
"""Check the public UDS wire protocol without the SDK, then mix transports."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import select
import socket
import stat
import subprocess as sp
import tempfile
import time

from check_aci_errors import BIN, run, stop

APP = "org.tandem.Text"
LIMIT = 1024 * 1024


class Caller:
    def __init__(self, path, stack):
        self.sock = stack.enter_context(socket.socket(socket.AF_UNIX))
        self.sock.settimeout(8)
        self.sock.connect(str(path))
        self.reader = stack.enter_context(self.sock.makefile("rb"))
        self.rid = 0

    def receive(self):
        size = int.from_bytes(self.reader.read(4), "big")
        assert 0 < size <= LIMIT, size
        reply = json.loads(self.reader.read(size))
        assert reply["jsonrpc"] == "2.0", reply
        return reply

    def request(self, method, **params):
        self.rid += 1
        payload = json.dumps({"jsonrpc": "2.0", "method": method, "params": params,
                              "id": self.rid}).encode()
        self.sock.sendall(len(payload).to_bytes(4, "big") + payload)
        reply = self.receive()
        while reply.get("method") == "catalog.changed":
            reply = self.receive()
        assert reply["id"] == self.rid, reply
        return reply

    def changed(self):
        event = self.receive()
        assert event["method"] == "catalog.changed" and "id" not in event, event


def standalone(root, stack):
    env = {"LANG": "C.UTF-8", "PATH": os.environ["PATH"]}
    for key in ("HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME"):
        (root / key).mkdir(mode=0o700)
        env[key] = str(root / key)
    log_dir = root / "XDG_STATE_HOME/aci/logs"
    log_dir.mkdir(parents=True, mode=0o700)
    expired_log = log_dir / "aci-manager-2020-01-01.jsonl"
    unrelated_file = log_dir / "keep.txt"
    expired_log.write_text("{}\n")
    unrelated_file.write_text("keep\n")
    path = root / "XDG_RUNTIME_DIR/aci/manager.sock"
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.write_text(f'''[[providers]]
id = "{APP}"
executable = {json.dumps(str(BIN / "system-text"))}
[[clients]]
name = "reader"
token = "fixture-ro"
access = ["read"]
''')
    policy.chmod(0o600)

    def launch(*args, env=env, **kwargs):
        proc = sp.Popen(args, env=env, **kwargs)
        stack.callback(stop, proc)
        return proc

    cmd = [BIN / "aci-manager", "--uds-only"]

    def start():
        manager = launch(*cmd)
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            assert manager.poll() is None, "UDS manager exited"
            try:
                return manager, Caller(path, stack)
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(.05)
        raise AssertionError("UDS manager did not listen")

    manager, caller = start()
    assert path.is_socket()
    for item, mode in ((path.parent, 0o700), (path, 0o600)):
        meta = item.lstat()
        assert meta.st_uid == os.getuid() and stat.S_IMODE(meta.st_mode) == mode, meta
    # A second manager cannot displace the live listener. A bad frame closes
    # only its own connection, even if the announced body is never sent.
    assert sp.run(cmd, env=env, timeout=5, capture_output=True).returncode != 0
    with socket.socket(socket.AF_UNIX) as bad:
        bad.settimeout(3)
        bad.connect(str(path))
        bad.sendall((LIMIT + 1).to_bytes(4, "big"))
        assert bad.recv(1) == b""
    assert caller.request("catalog.discover")["result"] == []
    assert caller.request("session.authenticate", token="fixture-ro")["result"]["can_read"]
    provider = launch(BIN / "system-text", "--aci-serve-uds")
    caller.changed()
    record, = caller.request("catalog.discover")["result"]
    assert record["source"] == str(BIN / "system-text") and record["allowed"], record
    assert "error" in caller.request("provider.unregister", app=APP)
    result = caller.request("capability.invoke", request_id="wire-1",
                            target={"app": APP, "action": "trim_text", "version": 1},
                            args={"text": " hello "}, generation=record["generation"],
                            instance=None, revision=None, timeout_ms=5000)
    assert result.get("result") == {"text": "hello", "length": 5}, result
    assert caller.request("capability.cancel", request_id="missing-id")["result"] is False

    watcher = launch(BIN / "aci-cli", "watch", env=dict(env, ACI_TRANSPORT="uds"),
                     stdout=sp.PIPE, bufsize=0)

    def watch(expected):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            assert select.select([watcher.stdout], [], [], 12)[0], "watch timed out"
            records = json.loads(watcher.stdout.readline())
            apps = None if records is None else [r["manifest"]["id"] for r in records]
            if apps == expected:
                return
        raise AssertionError(f"watch did not report {expected}")

    watch([APP])
    stop(manager)
    watch(None)
    _, fresh = start()
    watch([APP])
    assert fresh.request("session.access")["result"]["source"] == "default"
    current, = fresh.request("catalog.discover")["result"]
    assert current["generation"] != record["generation"]
    stop(provider)
    fresh.changed()
    assert fresh.request("catalog.discover")["result"] == []
    watch([])
    assert not expired_log.exists(), "expired manager log was not cleaned up"
    assert unrelated_file.exists(), "unrelated file in log dir should be preserved"
    assert stat.S_IMODE(log_dir.lstat().st_mode) == 0o700
    log_files = sorted(log_dir.glob("aci-manager-*.jsonl"))
    assert len(log_files) == 1, log_files
    assert stat.S_IMODE(log_files[0].lstat().st_mode) == 0o600
    raw_logs = log_files[0].read_text(encoding="utf-8")
    assert "fixture-ro" not in raw_logs, "session token leaked into manager log"
    assert " hello " not in raw_logs, "action arguments leaked into manager log"
    entries = [json.loads(line) for line in raw_logs.splitlines() if line.strip()]
    events = {e.get("event") for e in entries}
    for required in (
        "log.cleanup",
        "manager.start",
        "session.auth",
        "provider.register",
        "provider.unregister",
        "capability.invoke",
        "capability.cancel",
        "session.disconnect",
    ):
        assert required in events, (required, sorted(events))
    invokes = [e for e in entries if e.get("event") == "capability.invoke" and e.get("ok") is True]
    assert invokes, entries
    sample = invokes[0]
    assert sample["app"] == APP and sample["action"] == "trim_text"
    assert sample["backend"] == "resident_uds"
    for field in ("t_gate_ms", "t_activate_ms", "t_exec_ms", "t_total_ms"):
        assert isinstance(sample.get(field), int), sample
    print("PASS standalone UDS framing, permissions, ownership, logging, reconnect and disconnect")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-uds-") as tmp, ExitStack() as stack:
        standalone(Path(tmp), stack)
    # Reuse the exact same success, schema, suberr and write outcome assertions.
    from_uds = run(False, caller="uds", provider="dbus")
    to_uds = run(False, caller="dbus", provider="uds")
    on_demand = run(True, caller="uds", provider="uds")
    assert from_uds == to_uds == on_demand
    print("PASS bidirectional D-Bus/UDS and UDS on-demand CLI and MCP calls")
