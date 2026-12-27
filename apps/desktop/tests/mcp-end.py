"""Check aci-mcp's real stdio frames during grant changes and EOF in a private namespace."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import select
import subprocess as sp
import sys
import time

BIN = Path("/fixture")
ROLES = ("aci-manager", "aci-mcp", "aci-cli")
EVENT = {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}
TOOLS = {"search_apps", "list_actions", "describe_action", "call_action"}
NS = ("mnt", "net", "pid")
LIMIT = 65536


def namespaces():
    return [os.readlink("/proc/self/ns/" + n) for n in NS]


def launch():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--aci-bin", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--rounds", type=int, default=1, choices=range(1, 21))
    args = parser.parse_args()
    cmd = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session",
           "--cap-drop", "ALL", "--clearenv", "--setenv", "PATH", "/usr/bin",
           "--setenv", "LANG", "C.UTF-8", "--setenv", "HOME", "/tmp/home",
           "--setenv", "XDG_RUNTIME_DIR", "/tmp/run", "--setenv", "XDG_CONFIG_HOME", "/tmp/config",
           "--setenv", "ACI_TRANSPORT", "uds"]
    for src in ("/usr/bin", "/usr/lib", "/usr/lib64", "/etc/ld.so.cache"):
        if Path(src).exists():
            cmd += ["--ro-bind", src, src]
    for name in ("bin", "lib", "lib64"):
        cmd += ["--symlink", "usr/" + name, "/" + name]
    for role in ROLES:
        src = args.aci_bin / role
        if not src.is_file() or src.is_symlink() or src.stat().st_mode & 0o6022 or not os.access(src, os.X_OK):
            parser.error(f"missing or unsafe executable {role}")
        cmd += ["--ro-bind", src.resolve(), BIN / role]
    cmd += ["--ro-bind", Path(__file__).resolve(), "/mcp-end.py", "--dev", "/dev", "--proc", "/proc",
            "--size", str(16 << 20), "--tmpfs", "/tmp", "--remount-ro", "/", "--chdir", BIN, "--",
            "/usr/bin/python3", "-IBS", "/mcp-end.py", str(args.rounds), *namespaces()]
    return sp.run(cmd, env={"PATH": "/usr/bin"}, stdin=sp.DEVNULL, timeout=15 + 40 * args.rounds).returncode


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate key")
    return result


def decode(line):
    if not line.endswith(b"\n") or b"\n" in line[:-1] or len(line) > LIMIT:
        raise ValueError("invalid line framing")
    obj = json.loads(line.decode("utf-8"), object_pairs_hook=unique)
    if not isinstance(obj, dict) or obj.get("jsonrpc") != "2.0":
        raise ValueError("invalid JSON-RPC envelope")
    return obj


def event(line):
    obj = decode(line)
    if obj != EVENT and obj != {**EVENT, "params": {}}:
        raise ValueError("unexpected MCP notification")


def trailer(raw, expected):
    if len(raw) > LIMIT or raw.count(b"\n") != expected or (raw and not raw.endswith(b"\n")):
        raise ValueError("unexpected byte count or incomplete frame")
    for frame in raw.split(b"\n")[:-1]:
        event(frame + b"\n")


def negative_cases():
    def encode(obj):
        return json.dumps(obj).encode() + b"\n"
    valid = encode(EVENT)
    trailer(valid, 1)
    trailer(encode({**EVENT, "params": {}}), 1)
    trailer(b"", 0)
    bad = [b"", b"{broken\n", b"\n", valid[:-1], valid + b"!", valid + valid,
           valid[:-2] + b',"method":"notifications/tools/list_changed"}\n',
           encode({"jsonrpc": "2.0", "id": 1, "result": {}})]
    for extra in ({"id": None}, {"result": {}}, {"error": {}}, {"params": {"v": 1}},
                  {"params": None}, {"params": []}, {"meta": {}}, {"method": "tools/list"}):
        bad.append(encode({**EVENT, **extra}))
    for row in bad:
        try:
            trailer(row, 1)
        except ValueError:
            continue
        raise AssertionError("accepted invalid trailer")
    print("PASS parser rejected", len(bad), "unexpected trailers", flush=True)


@contextmanager
def process(role, *args):
    io = sp.PIPE if role == "aci-mcp" else sp.DEVNULL
    with sp.Popen([BIN / role, *args], stdin=io, stdout=io, stderr=sp.DEVNULL, bufsize=0) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=3)


def policy(allow, digest):
    path = Path("/tmp/config/aci/config.toml")
    config = '[policy]\nallow_all = false\ndefault_access = "discover"\n'
    if allow:
        config += ('[[clients]]\nname = "fixture"\nexecutable = "/fixture/aci-mcp"\n'
                   f'sha256 = "{digest}"\naccess = ["read"]\n')
    path.with_suffix(".new").write_text(config)
    path.with_suffix(".new").replace(path)


def cli(op):
    response = sp.run([BIN / "aci-cli", op], stdin=sp.DEVNULL, capture_output=True,
                      timeout=5, check=True)
    return json.loads(response.stdout)


class Wire:
    def __init__(self, proc):
        self.proc = proc
        self.buffer = b""
        self.seq = 0

    def ready(self, deadline):
        assert select.select([self.proc.stdout], [], [], max(0, deadline - time.monotonic()))[0], "stdio timeout"

    def read(self, eof=False):
        deadline = time.monotonic() + 6
        while eof or b"\n" not in self.buffer:
            self.ready(deadline)
            data = os.read(self.proc.stdout.fileno(), 8192)
            if not data:
                assert eof, "premature MCP EOF"
                result, self.buffer = self.buffer, b""
                return result
            self.buffer += data
            assert len(self.buffer) <= LIMIT, "oversized response"
        frame, self.buffer = self.buffer.split(b"\n", 1)
        return frame + b"\n"

    def call(self, method, *, denied=False, **params):
        msg = dict(jsonrpc="2.0", method=method, params=params)
        notify = method == "notifications/initialized"
        if not notify:
            self.seq += 1
            msg["id"] = self.seq
        data = json.dumps(msg).encode() + b"\n"
        assert self.proc.stdin.write(data) == len(data)
        if not notify:
            reply = decode(self.read())
            assert type(reply["id"]) is int and reply["id"] == self.seq
            if denied:
                assert set(reply) == {"id", "error", "jsonrpc"}
                assert reply["error"]["data"]["code"] == "AccessDenied"
                return
            assert set(reply) == {"id", "result", "jsonrpc"}
            return reply["result"]

    def tools(self, allowed):
        rows = self.call("tools/list")["tools"]
        assert len(rows) == (4 if allowed else 0)
        if allowed:
            assert {r["name"] for r in rows} == TOOLS
            assert all(r["annotations"]["readOnlyHint"] is True for r in rows)
        result = self.call("tools/call", name="search_apps", arguments={}, denied=not allowed)
        if allowed:
            assert result["structuredContent"] == {"apps": []}
        assert not self.buffer, "unexpected additional response"

    def finish(self, expect, cause):
        if expect:
            # Wait for the actual pipe to become readable. Do not drain until after stdin closes.
            assert not self.buffer
            self.ready(time.monotonic() + 6)
        self.proc.stdin.close()
        tail = self.read(eof=True)
        status = self.proc.wait(timeout=4)
        trailer(tail, expect)
        assert status == 0
        print("PASS EOF", json.dumps({"cause": cause, "frames": expect, "bytes": len(tail), "raw": tail.decode(),
                                     "sha256": hashlib.sha256(tail).hexdigest(), "exit": status}), flush=True)


def session(digest, scenario, manager=None):
    with process("aci-mcp") as proc:
        wire = Wire(proc)
        about = wire.call("initialize", protocolVersion="2025-06-18", capabilities={},
                          clientInfo={"name": "mcp-end", "version": "1"})
        assert about["protocolVersion"] == "2025-06-18"
        assert about["serverInfo"]["name"] == "aci-mcp"
        assert about["capabilities"]["tools"]["listChanged"] is True
        wire.call("notifications/initialized")
        wire.tools(False)
        if scenario == "unchanged":
            wire.finish(0, scenario)
            return
        for allow in ((True,) if manager else (True, False, True)):
            policy(allow, digest)
            assert type(cli("reload")) is bool
            event(wire.read())
            wire.tools(allow)
        if manager:
            manager.terminate()
            manager.wait(timeout=5)
        else:
            print("PASS same connection initialized, tools 0 -> 4 read-only -> 0 -> 4 read-only; search_apps enforced", flush=True)
            policy(False, digest)
            assert type(cli("reload")) is bool
        wire.finish(1, scenario)


def main():
    assert len(sys.argv) == 5 and all(old != new for old, new in zip(sys.argv[2:], namespaces()))
    assert Path.cwd() == BIN and not os.environ.get("DBUS_SESSION_BUS_ADDRESS")
    os.umask(0o077)
    for path in ("home", "run", "config/aci"):
        (Path("/tmp") / path).mkdir(parents=True)
    hashes = {}
    for role in ROLES:
        with (BIN / role).open("rb") as src:
            hashes[role] = hashlib.file_digest(src, "sha256").hexdigest()
    print("private UDS fixture", json.dumps(hashes), flush=True)
    negative_cases()
    policy(False, hashes["aci-mcp"])
    with process("aci-manager", "--uds-only") as manager:
        deadline = time.monotonic() + 6
        while not Path("/tmp/run/aci/manager.sock").is_socket():
            assert manager.poll() is None and time.monotonic() < deadline, "private ACI manager not ready"
            time.sleep(.01)
        assert cli("list") == []
        for _ in range(int(sys.argv[1])):
            session(hashes["aci-mcp"], "revocation")
            session(hashes["aci-mcp"], "unchanged")
        assert manager.poll() is None
        session(hashes["aci-mcp"], "manager-exit", manager)
    print("PASS no external sessions, no providers, no write grants", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("test requires assertions")
    if Path(__file__) == Path("/mcp-end.py"):
        main()
    else:
        sys.exit(launch())
