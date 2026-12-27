"""Opt-in isolated process test, no desktop, normal account config or external services."""
from contextlib import contextmanager, ExitStack
import json
import os
from pathlib import Path
import runpy
import secrets
import shutil
import socket
import struct
import subprocess as sp
import tempfile
import time

assert __debug__
SOURCE = Path(__file__).resolve().parents[1]
APP = Path(os.environ.get("TANDEM_DESKTOP_DIR",SOURCE)).resolve()
ENTRY = APP / "tools/tandem-agent"
agent = runpy.run_path(str(ENTRY))
launch = agent["isolated_mcp"]
stop = agent["stop"]
os.umask(0o077)


@contextmanager
def bridge(root, token):
    with client_pair() as pair:
        local, child = pair
        proc = launch(root, token, child)
        child.close()
        try:
            assert token not in str(proc.args), "Token exposed in subprocess command"
            yield local, proc
        finally:
            stop(proc)


@contextmanager
def client_pair():
    a, b = socket.socketpair()
    with a, b:
        a.settimeout(5)
        yield a, b


def fixture(root):
    binary = root / "aci-mcp"
    sp.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
            SOURCE / "tests/mcp-sandbox.c", "-o", binary], check=True, timeout=12)
    (root/"tools").mkdir()
    probe = root/"tools/tandem-agent"
    shutil.copy(ENTRY, probe)
    (root/"CANARY").write_text("not shared")
    for role in ("aci-cli", "tandem-windows"):
        shutil.copy(binary, root/role)
    token = secrets.token_urlsafe(32)
    control = root / "aci"
    control.mkdir()
    path = control / "manager.sock"
    sibling = control / "sibling"
    sibling.write_text("test-only")
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server, sibling.open() as canary:
        server.bind(str(path))
        server.listen(1)
        server.settimeout(3)
        path.chmod(0o600)
        os.set_inheritable(canary.fileno(), True)
        os.environ["TANDEM_TEST_CANARY"] = "must not be inherited"
        # Only the fixture gets substituted. The launcher and its sandbox
        # profile, including the credential transport, are unchanged.
        launch.__globals__["APP"] = root
        try:
            with bridge(root, token) as (link, proc):
                assert proc.wait(timeout=5) == 0, f"Isolation fixture failed at line {proc.returncode}"
                assert link.recv(10) == b"ok"
            with server.accept()[0] as sock:
                pid, uid, _ = struct.unpack("3i", sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
                assert uid == os.getuid() and pid > 0 and sock.recv(2) == b"ok"
            print("PASS same-UID private socket, read-only grants, hidden sibling, no HOME, host FDs, network uplink or caps, rlimits")
            env = dict(XDG_RUNTIME_DIR=str(root), HOME=str(root), ACI_TOKEN="test-only",
                       WAYLAND_DISPLAY="test-only", DBUS_SESSION_BUS_ADDRESS="test-only",
                       TANDEM_TEST_CANARY="test-only")
            def verify(args, fds=()):
                result = sp.run(args, pass_fds=fds, env=env, stdin=sp.DEVNULL,
                                capture_output=True, timeout=5)
                assert result.returncode==0 and result.stdout==b"ok", result.returncode
                with server.accept()[0] as sock:
                    assert agent["check_peer"](sock)>0 and sock.recv(2)==b"ok"

            with agent["client_sandbox"](root, "aci-cli") as (command, fds):
                verify([*command, "list"], fds)
            args = [probe, "--sandbox-provider", "standard"]
            verify(args)
            print("PASS provider and readiness client isolated, no grant, isolated provider executable visible at registered path")
            for role in ("tandem-windows", "aci-cli"):
                try:
                    with agent["client_sandbox"](root, role, token):
                        raise AssertionError("Shared a credential with the wrong role")
                except RuntimeError:
                    pass
            for bad in (args+["--allow-layout"], args+["--current"], args[:-1]+["unrecognised"]):
                assert sp.run(bad, env=env, capture_output=True, timeout=3).returncode==2
            provider = root/"tandem-windows"
            provider.chmod(0o777)
            assert sp.run(args, env=env, capture_output=True, timeout=3).returncode==1
            provider.rename(root/"renamed")
            provider.symlink_to(binary)
            assert sp.run(args, env=env, capture_output=True, timeout=3).returncode==1
            print("PASS wrong-role tokens, invalid mode combinations, writable and symlink executables refused")
            path.chmod(0o666)
            with client_pair() as (_, child):
                try:
                    launch(root, token, child)
                except RuntimeError:
                    pass
                else:
                    raise AssertionError("Accepted publicly writable manager socket")
            print("PASS unsafe manager socket refused before exec")
        finally:
            launch.__globals__["APP"] = APP


def access(root):
    env = agent["environment"](root / "manager", root)
    env["ACI_LOG"] = "error"
    with ExitStack() as stack:
        manager, token, valid = agent["start_manager"](env, False, stack)
        for _ in range(100):
            if (root / "aci/manager.sock").is_socket():
                break
            assert manager.poll() is None
            time.sleep(.04)
        # Isolated registration must pass the unchanged ACI path and content
        # fingerprint checks. Never translate a caller-supplied app identifier.
        client = agent["environment"](root/"client", root)
        for profile in agent["PROFILES"]:
            proc = sp.Popen([ENTRY, "--sandbox-provider", profile], env=client,
                            stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL)
            try:
                for _ in range(40):
                    assert proc.poll() is None, profile
                    if agent["ready"](client,root,True):
                        break
                    time.sleep(.03)
                else:
                    raise AssertionError("Provider registration failed: "+profile)
            finally:
                stop(proc)
                proc.stdin.close()
                proc.stdout.close()
            for _ in range(40):
                if not agent["ready"](client,root,True):
                    break
                time.sleep(.03)
            else:
                raise AssertionError("Stale provider after disconnect: "+profile)
        print("PASS registration and cleanup of all six real provider profiles under isolated discovery")
        for good in (True, False):
            with bridge(root, token if good else secrets.token_urlsafe(32)) as (link, proc):
                with link.makefile("rb") as reader:
                    def rpc(serial, method, **params):
                        payload = dict(jsonrpc="2.0", method=method, params=params)
                        if serial is not None:
                            payload["id"] = serial
                        link.sendall(json.dumps(payload).encode() + b"\n")
                        while serial is not None:
                            raw = reader.readline(16384)
                            assert raw and token.encode() not in raw
                            message = json.loads(raw)
                            if message.get("id") == serial:
                                return message["result"]
                    assert "serverInfo" in rpc(1, "initialize", protocolVersion="2025-06-18",
                                               capabilities={}, clientInfo=dict(name="lab", version="1"))
                    rpc(None, "notifications/initialized")
                    tools = rpc(2, "tools/list")["tools"]
                    if good:
                        assert len(tools) == 4
                        assert next(t for t in tools if t["name"] == "call_action")["annotations"]["readOnlyHint"]
                    else:
                        assert tools == []
                    stop(proc)
                    assert not reader.read(1), "Sandbox survived broker termination"
            print("PASS real aci-mcp, private aci-manager and child cleanup", "read-only" if good else "invalid token denied")
        assert valid()


if __name__ == "__main__":
    assert sp.run([ENTRY, "--current", "--sandbox-mcp"], capture_output=True, timeout=3).returncode == 2
    with tempfile.TemporaryDirectory(prefix="tandem-sandbox-") as work:
        fixture(Path(work))
    with tempfile.TemporaryDirectory(prefix="tandem-aci-") as work:
        access(Path(work))
