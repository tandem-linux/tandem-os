"""Offline process-death and stale-grant checks against the real Rust services."""
import argparse
from contextlib import contextmanager, ExitStack
import ctypes
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import select
import signal
import socket
import stat
import subprocess as sp
import sys
import tempfile
import time
import tomllib


APP = Path("/fixture")
ENTRY = APP / "tools/tandem-agent"
ACI = ("aci-manager", "aci-cli", "aci-mcp")
DESKTOP = ("tandem-windows", "tandem-os", "run.sh", "tools/tandem-agent", "tools/tandem_host.py")


def launch():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--aci-bin", type=Path, required=True, help="Trusted independent Rust release directory")
    parser.add_argument("--desktop", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--sandbox-clients", action="store_true",
                        help="Also require nested namespaces for the three production client profiles")
    args = parser.parse_args()
    # No inherited home, display, D-Bus, network, registry, project tree or
    # writable host filesystem. The stdio driver is the real SDK 1.29 host.
    command = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session",
               "--cap-drop", "ALL", "--clearenv", "--setenv", "LANG", "C.UTF-8",
               "--setenv", "PATH", "/usr/bin", "--setenv", "HOME", "/tmp/home"]
    for name in ("/usr/bin", "/usr/lib", "/usr/lib64", "/etc/ld.so.cache"):
        if Path(name).exists():
            command.extend(["--ro-bind", name, name])
    for name in ("bin", "lib", "lib64"):
        command.extend(["--symlink", "usr/" + name, "/" + name])
    # Preserve the SDK Python prefix for both standalone and venv installs.
    python = Path(sys.executable)
    for prefix in {Path(sys.base_prefix), Path(sys.prefix)}:
        if prefix != Path("/usr"):
            for rel in ("bin", "lib", "pyvenv.cfg"):
                part = prefix / rel
                if part.exists():
                    command.extend(["--ro-bind", part, part])
    for role in ACI + DESKTOP:
        path = (args.aci_bin if role in ACI else args.desktop) / role
        if not path.is_file() or path.is_symlink() or path.stat().st_mode & 0o6022:
            parser.error(f"Missing or unsafe fixture executable {role}")
        command.extend(["--ro-bind", path.resolve(), APP / role])
    command.extend(["--ro-bind", Path(__file__).resolve(), "/real-exit.py",
                    "--dev", "/dev", "--proc", "/proc", "--size", str(32 << 20),
                    "--tmpfs", "/tmp", "--perms", "0700", "--dir", "/tmp/home",
                    "--remount-ro", "/", "--chdir", APP, "--", python, "-IB", "/real-exit.py",
                    os.readlink("/proc/self/ns/pid"), "sandbox" if args.sandbox_clients else "direct"])
    os.execve(command[0], command, {"PATH": "/usr/bin:/bin"})


@contextmanager
def start(args, env, fds=()):
    with sp.Popen(args, env=env, cwd=APP, pass_fds=fds, stdin=sp.PIPE, stdout=sp.PIPE,
                  stderr=sp.PIPE, bufsize=0, close_fds=True) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait(timeout=5)


def line(stream, label, timeout=8):
    assert select.select([stream], [], [], timeout)[0], f"timeout waiting for {label}"
    row = stream.readline(32768)
    assert row.endswith(b"\n"), f"missing {label}"
    return row


def event(proc, label):
    return json.loads(line(proc.stdout, label))


def send(proc, data):
    payload = json.dumps(data).encode() + b"\n"
    assert proc.stdin.write(payload) == len(payload)


def watch(stack, owner, role, pid=None, *, nested=False):
    # Inspect only the descendants of the test's own launcher in its PID namespace.
    # /proc/*/task/*/children is optional when CONFIG_CHECKPOINT_RESTORE is disabled.
    parents = {}
    for member in Path("/proc").iterdir():
        if not member.name.isdecimal():
            continue
        try:
            status = (member / "status").read_text()
        except (FileNotFoundError, ProcessLookupError):
            continue
        parents[int(member.name)] = int(re.search(r"^PPid:\s*(\d+)$", status, re.M).group(1))
    candidates = {p for p, parent in parents.items() if parent == owner.pid}
    if nested:
        for _ in range(3):
            candidates.update(p for p, parent in parents.items() if parent in candidates)
    if pid is None:
        found = [p for p in candidates if (APP / role).samefile(f"/proc/{p}/exe")]
        assert len(found) == 1, "unexpected private service roster"
        pid = found[0]
    else:
        assert pid in candidates and role == "--current"
        args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
        assert os.fsencode(ENTRY) in args and b"--current" in args
    fd = os.pidfd_open(pid)
    stack.callback(os.close, fd)
    return pid, fd


def gone(child, *, adopted=False):
    pid, fd = child
    assert select.select([fd], [], [], 4)[0], "a child survived its owner"
    if adopted:
        who, status = os.waitpid(pid, 0)
        assert who == pid
        return os.waitstatus_to_exitcode(status)


def host(stack, env):
    sdk = stack.enter_context(start([sys.executable, "-IB", APP / "tools/tandem_host.py", "status"], env))
    message = line(sdk.stderr, "SDK transport PID", 15)
    match = re.match(rb"tandem-agent PID ([0-9]+) ", message)
    assert match, "SDK did not start a real transport"
    return sdk, watch(stack, sdk, "--current", int(match.group(1)))


def check_access(env, grant, valid):
    """Fresh and stale grants take exactly the same path into a fresh bridge."""
    reader, writer = os.pipe()
    try:
        with os.fdopen(writer, "wb") as pipe:
            pipe.write(grant.encode("ascii"))
        args = [APP / "aci-mcp", "--token-file", f"/proc/self/fd/{reader}"]
        with start(args, env, (reader,)) as bridge:
            def rpc(serial, method, **params):
                msg = dict(jsonrpc="2.0", method=method, params=params)
                if serial is not None:
                    msg["id"] = serial
                send(bridge, msg)
                while serial is not None:
                    raw = line(bridge.stdout, "MCP response")
                    assert grant.encode() not in raw, "bridge exposed a test credential"
                    reply = json.loads(raw)
                    if reply.get("id") == serial:
                        return reply
            info = rpc(1, "initialize", protocolVersion="2025-06-18", capabilities={},
                       clientInfo=dict(name="exit-fixture", version="1"))
            assert info["result"]["serverInfo"]["name"] == "aci-mcp"
            rpc(None, "notifications/initialized")
            tools = rpc(2, "tools/list")["result"]["tools"]
            reply = rpc(3, "tools/call", name="search_apps", arguments={})
            if valid:
                assert len(tools) == 4
                assert all(t["annotations"]["readOnlyHint"] for t in tools)
                rows = reply["result"]["structuredContent"]["apps"]
                assert [r["id"] for r in rows] == ["org.tandem.Windows"]
            else:
                assert not tools and reply["error"]["data"]["code"] == "AccessDenied"
            bridge.stdin.close()
            assert bridge.wait(timeout=5) == 0
    finally:
        os.close(reader)


def private_policy(root, manager, marker):
    # Read only our isolated manager's test credential. Never print it or
    # resolve the config symlink in the test driver's descriptor table.
    meta = marker.lstat()
    assert stat.S_ISREG(meta.st_mode) and stat.S_IMODE(meta.st_mode) == 0o600
    assert tomllib.loads(marker.read_text()) == {
        "policy": {"allow_all": False, "default_access": "discover"}}
    link = root / "manager/manager-config/aci/config.toml"
    match = re.fullmatch(r"/proc/self/fd/(\d+)", os.readlink(link))
    assert match
    ref = Path(f"/proc/{manager[0]}/fd/{match.group(1)}")
    with ref.open("rb") as handle:
        info = os.fstat(handle.fileno())
        assert stat.S_ISREG(info.st_mode) and info.st_nlink == 0
        assert stat.S_IMODE(info.st_mode) == 0o400
        # Linux UAPI, including SDK Python builds without F_GET_SEALS.
        assert fcntl.fcntl(handle, getattr(fcntl, "F_GET_SEALS", 1034)) & 0x0f == 0x0f
        policy = tomllib.load(handle)
    assert len(policy["clients"]) == 1 and policy["clients"][0]["access"] == ["read"]
    return policy["clients"][0]["token"], link


def check_residue(root, grant):
    for path in root.rglob("*"):
        if stat.S_ISREG(path.lstat().st_mode):
            assert grant.encode() not in path.read_bytes(), "test grant in a regular file"


def session(env, terminate, stale, nested):
    with ExitStack() as stack:
        broker_args = [ENTRY, "--desktop-broker"] + (["--sandbox-mcp"] if nested else [])
        broker = stack.enter_context(start(broker_args, env))
        root = Path(event(broker, "private root")["root"])
        assert root.parent == Path(env["XDG_RUNTIME_DIR"]) and root.name.startswith("ta-")
        assert root.resolve() == root and root.stat().st_mode & 0o777 == 0o700
        config = root / "manager/XDG_CONFIG_HOME/aci/config.toml"
        manager = watch(stack, broker, "aci-manager")
        grant, link = private_policy(root, manager, config)
        assert grant and grant not in stale
        check_residue(root, grant)
        private = dict(PATH="/usr/bin", LANG="C.UTF-8", HOME="/tmp/home",
                       ACI_TRANSPORT="uds", XDG_RUNTIME_DIR=str(root))
        provider_args = ([ENTRY, "--sandbox-provider", "local-status"] if nested else
                         [APP / "tandem-windows", "--desktop-pipe", "--local-status"])
        provider = stack.enter_context(start(provider_args, private))
        assert event(broker, "provider registration") == {"phase": "waiting"}
        if stale:
            for old in stale:
                check_access(private, old, False)
            check_access(private, grant, True)
        sdk, client = host(stack, env)
        assert event(broker, "pair") == {"phase": "pair", "pid": client[0]}
        assert not select.select([sdk.stdout], [], [], .12)[0], "discovery before pairing"
        # Only acknowledge our own isolated read-only PID over the private test pipe.
        broker.stdin.write(f"allow {client[0]}\n".encode())
        assert event(broker, "connected") == {"phase": "connected"}
        endpoint = root / "aci/manager.sock"
        if nested:
            assert not os.path.lexists(endpoint)
            with socket.socket(socket.AF_UNIX) as probe:
                probe.settimeout(1)
                try:
                    probe.connect(str(endpoint))
                except FileNotFoundError:
                    pass
                else:
                    raise AssertionError("original manager pathname remained available")
        else:
            assert endpoint.is_socket()
        discovery = event(sdk, "SDK discovery")
        assert discovery["stage"] == "discovered" and discovery["actions"] == ["get_context"]
        state = event(provider, "provider state request")
        assert state["op"] == "state" and isinstance(state["seq"], int)
        bridge = watch(stack, broker, "aci-mcp", nested=nested)
        direct = watch(stack, broker, "/usr/bin/bwrap") if nested else bridge
        for proc in (broker.pid, manager[0], provider.pid, bridge[0], client[0], sdk.pid):
            for field in ("environ", "cmdline"):
                assert grant.encode() not in Path(f"/proc/{proc}/{field}").read_bytes()
            if proc != manager[0]:
                for descriptor in Path(f"/proc/{proc}/fd").iterdir():
                    try:
                        assert not os.readlink(descriptor).startswith("/memfd:tandem-aci-policy")
                    except FileNotFoundError:
                        continue  # unconnected / short-lived socket
        revoked = terminate.startswith("revoke-")
        if terminate == "broker":
            broker.kill()
            assert broker.wait(timeout=3) == -signal.SIGKILL
            assert gone(manager, adopted=True) == -signal.SIGKILL
            assert gone(direct, adopted=True) == -signal.SIGKILL
        elif terminate == "host":
            sdk.kill()
            assert sdk.wait(timeout=3) == -signal.SIGKILL
            assert gone(client, adopted=True) == 0
        elif terminate == "transport":
            signal.pidfd_send_signal(client[1], signal.SIGKILL)
        elif terminate == "revoke-mode":
            config.chmod(0o400)
        elif terminate == "revoke-delete":
            config.unlink()
        elif terminate == "revoke-replace":
            replacement = config.with_suffix(".new")
            replacement.write_bytes(config.read_bytes())
            replacement.replace(config)
        elif terminate == "revoke-link":
            replacement = link.with_suffix(".new")
            replacement.symlink_to(os.readlink(link))
            replacement.replace(link)
        else:
            assert terminate == "healthy"
            if nested:
                # The official host retries only transient, read-only queries.
                send(provider, dict(seq=state["seq"], error="unavailable"))
                retry = event(provider, "second SDK state request")
                assert retry["op"] == "state" and retry["seq"] != state["seq"]
                state = retry
            check_access(private, grant, not nested)
            print("PASS after pairing: " + ("ENOENT, current grant denied on original path, "
                  "bound bridge retried state" if nested else "direct mode kept its original path"), flush=True)
            send(provider, dict(seq=state["seq"], active="notes", undo_available=False,
                                revision="a"*32, windows=[dict(app="notes", layout="free")]))
            assert event(sdk, "verified state") == dict(stage="verified", active="notes", windows={"notes":"free"})
            assert sdk.wait(timeout=6) == 0
        if terminate in ("broker", "transport") or revoked:
            assert sdk.wait(timeout=8) != 0
            assert event(sdk, "failed SDK request") == {"stage":"stopped"}
        assert sdk.stdout.read() == b"", "unexpected completion or retry"
        if terminate != "broker":
            assert broker.wait(timeout=6) == 0
            assert not root.exists(), "normal teardown retained a private policy"
        for child in (client, manager, bridge, direct):
            gone(child)
        if terminate == "broker":
            assert config.is_file() and link.is_symlink()
            check_residue(root, grant)
        # The provider is owned by the test's simulated desktop, not the broker.
        provider.stdin.close()
        provider.wait(timeout=5)
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as check:
            check.settimeout(1)
            try:
                check.connect(str(root / "aci/manager.sock"))
            except (FileNotFoundError, ConnectionRefusedError):
                pass
            else:
                raise AssertionError("previous manager socket still accepted a client")
        with start([ENTRY, "--current"], env) as retry:
            assert retry.wait(timeout=3) == 1 and not retry.stdout.read(), "reused closed session"
        print(f"PASS {terminate}: SDK, peer, MCP and manager gone, stale grants rejected={len(stale)}, "
              f"nonsecret marker retained={config.exists()}, sealed policy verified", flush=True)
        return grant


def guards():
    # Disposable local endpoints in the outer test namespace. The success
    # path above always uses a real manager, never these simulated identities.
    from types import SimpleNamespace
    agent = runpy.run_path(str(ENTRY))
    for fault in ("pid", "manager-exit", "socket-permissions", "directory-permissions",
                  "linked", "symlink", "regular", "other-socket", "directory", "wrong-bind"):
        with ExitStack() as stack:
            root = Path(stack.enter_context(tempfile.TemporaryDirectory(dir="/tmp")))
            folder = root / "aci"
            folder.mkdir()
            path = folder / "manager.sock"
            server = stack.enter_context(socket.socket(socket.AF_UNIX))
            server.bind(str(path))
            server.listen(5)
            path.chmod(0o600)
            owner = SimpleNamespace(pid=os.getpid(), poll=lambda:None)
            pin = os.open(path if fault != "wrong-bind" else folder, os.O_PATH)
            stack.callback(os.close, pin)
            withdraw = agent["private_endpoint"](root, owner, stack)
            if fault == "pid":
                owner.pid += 1
            elif fault == "manager-exit":
                owner.poll = lambda:1
            elif fault == "socket-permissions":
                path.chmod(0o660)
            elif fault == "directory-permissions":
                folder.chmod(0o750)
            elif fault == "linked":
                os.link(path, folder / "alias")
            elif fault == "directory":
                folder.rename(root / "alternate")
                folder.symlink_to(root / "alternate")
            elif fault in ("symlink", "regular", "other-socket"):
                path.rename(folder / "original")
                if fault == "symlink":
                    path.symlink_to(folder / "original")
                elif fault == "regular":
                    path.write_bytes(b"preserve")
                else:
                    second = stack.enter_context(socket.socket(socket.AF_UNIX))
                    second.bind(str(path))
                    second.listen(1)
                    path.chmod(0o600)
            before = path.lstat()
            try:
                withdraw(pin)
            except RuntimeError:
                pass
            else:
                raise AssertionError(f"accepted endpoint fault {fault}")
            assert os.path.samestat(path.lstat(), before)
    print("PASS ten endpoint faults rejected without removing a substituted object", flush=True)


def inside():
    from importlib.metadata import version
    assert Path.cwd() == APP and os.environ["HOME"] == "/tmp/home" and version("mcp") == "1.29.0"
    assert os.readlink("/proc/self/ns/pid") != sys.argv[1] and sys.argv[2] in ("direct", "sandbox")
    print("Real Rust ACI and SDK 1.29.0, client mode", sys.argv[2], flush=True)
    assert not any(k in os.environ for k in ("WAYLAND_DISPLAY", "DISPLAY", "ACI_TOKEN", "DBUS_SESSION_BUS_ADDRESS"))
    assert ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0  # PR_SET_CHILD_SUBREAPER
    os.umask(0o077)
    for role in (*ACI, "tandem-windows", "tools/tandem-agent", "tools/tandem_host.py"):
        print(role, hashlib.sha256((APP / role).read_bytes()).hexdigest(), flush=True)
    with tempfile.TemporaryDirectory(prefix="private-", dir="/tmp") as tmp, socket.socket(socket.AF_UNIX) as marker:
        # Only a socket inode for the display identity. No graphical session.
        marker.bind(str(Path(tmp) / "test-display"))
        env = dict(LANG="C.UTF-8", PATH="/usr/bin", HOME="/tmp/home", XDG_RUNTIME_DIR=tmp,
                   WAYLAND_DISPLAY="test-display")
        with ExitStack() as stack:
            sdk, client = host(stack, env)
            time.sleep(.2)
            sdk.kill()
            assert sdk.wait(timeout=3) == -signal.SIGKILL and gone(client, adopted=True) == 0
            print("PASS SDK killed while waiting, no orphan transport", flush=True)
        stale = []
        for failure in ("broker", "host", "transport", "healthy"):
            stale.append(session(env, failure, stale, sys.argv[2] == "sandbox"))
        for revoke in ("mode", "delete", "replace", "link"):
            session(env, "revoke-" + revoke, [], sys.argv[2] == "sandbox")
        if sys.argv[2] == "sandbox":
            guards()
        # A killed inner namespace supervisor may leave an adopted child.
        try:
            while True:
                assert os.waitpid(-1, os.WNOHANG)[0] != 0, "a private descendant survived cleanup"
        except ChildProcessError:
            pass


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without -O")
    if Path(__file__) == Path("/real-exit.py"):
        inside()
    else:
        launch()
