"""Linux lifecycle fault injection. No compositor, external sockets, SDK or real policy."""
from contextlib import contextmanager
import ctypes
import fcntl
import os
from pathlib import Path
import runpy
import select
import shutil
import signal
import subprocess as sp
import sys
import tempfile
import time
from unittest.mock import patch


ENTRY = Path(__file__).resolve().parents[1] / "tools/tandem-agent"

# The fixtures pause after exec, as long-running service roles would. Only
# the synthetic MCP role may receive the throwaway token; never print it.
STUB = """#!/usr/bin/python3 -IB
import os, signal, sys
signal.alarm(12)
role = os.path.basename(sys.argv[0])
assert 'ACI_TOKEN' not in os.environ
if role == 'aci-mcp':
    assert sys.argv[1] == '--token-file' and sys.argv[2].startswith('/proc/self/fd/')
    with open(sys.argv[2], 'rb') as grant:
        assert len(grant.read()) == 43
print(role, os.getpid(), os.getppid(), file=sys.stderr, flush=True)
signal.pause()
"""

OWNER = """
from contextlib import ExitStack
from pathlib import Path
import runpy, sys
agent = runpy.run_path("tools/tandem-agent")
root = Path("private").resolve()
with ExitStack() as stack:
    if sys.argv[1] == "broker":
        # Manager startup only. No readiness socket is created.
        agent["broker"](root, "fixture", False, stack, False)
    else:
        # Bypass readiness for the private demo so all three roles start.
        agent["serve"].__globals__["ready"] = lambda *_: True
        agent["serve"](root, "fixture", False, stack)
"""

NO_SEALS = """
from contextlib import ExitStack
from pathlib import Path
import fcntl, os, runpy, stat, sys
agent = runpy.run_path("tools/tandem-agent")
root = Path("private").resolve()
def refused(*args):
    raise PermissionError("test-only")
if sys.argv[1] == "memfd":
    os.memfd_create = refused
else:
    fcntl.fcntl = refused
with ExitStack() as stack:
    env = agent["environment"](root / "manager", root)
    try:
        agent["start_manager"](env, True, stack)
    except PermissionError as error:
        assert str(error) == "test-only"
    else:
        raise AssertionError("launched without a sealed policy")
files = [p for p in root.rglob("*") if not stat.S_ISDIR(p.lstat().st_mode)]
assert files == [root / "manager/XDG_CONFIG_HOME/aci/config.toml"]
assert b"token" not in files[0].read_bytes()
"""

WAITING = """
import os, runpy, socket, sys
connect = runpy.run_path("tools/tandem-agent")["connect_current"]
fd = int(sys.argv[1])
class Refused:
    def __enter__(self):
        return self
    def __exit__(self, *_):
        pass
    def connect(self, address):
        os.write(2, b"attempt\\n")
        os.read(fd, 1)
        raise ConnectionRefusedError
socket.socket = lambda *_: Refused()
sys.exit(connect("tandem-windows", True))
"""

# Probe the two relay directions separately with anonymous kernel pipes.
# These are byte transport tests. Peer credentials belong to live-agent.py.
RELAY = """
import os, runpy, select, sys
agent = runpy.run_path("tools/tandem-agent")
fd = int(sys.argv[1])
class Channel:
    def fileno(self):
        return fd
    def setblocking(self, value):
        os.set_blocking(fd, value)
    def recv(self, n):
        return os.read(fd, n)
    def send(self, data):
        return os.write(fd, data)
pipes = select.poll()
for stream in (0, 1):
    pipes.register(stream, select.POLLRDHUP)
os.write(2, b"ready\\n")
sys.exit(agent["relay"](Channel(), pipes))
"""


@contextmanager
def child(code, *args, pass_fds=()):
    with tempfile.TemporaryDirectory(prefix="td-lifetime-") as directory:
        root = Path(directory)
        (root / "private").mkdir(mode=0o700)
        (root / "tools").mkdir(mode=0o700)
        shutil.copyfile(ENTRY, root / "tools/tandem-agent")
        (root / "tandem-windows").write_bytes(b"test fixture only")
        for name in ("aci-manager", "aci-mcp", "run.sh"):
            stub = root / name
            stub.write_text(STUB)
            stub.chmod(0o700)
        with sp.Popen([sys.executable, "-IB", "-c", code, *args], cwd=root,
                      env=dict(HOME=directory, PATH="/usr/bin", LANG="C.UTF-8"),
                      pass_fds=pass_fds, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE,
                      bufsize=0, close_fds=True) as p:
            try:
                yield p
            finally:
                if p.poll() is None:
                    p.kill()
                p.wait(timeout=3)


def line(p):
    assert select.select([p.stderr], [], [], 3)[0], "missing fixture handshake"
    return p.stderr.readline()


def supervising(mode, abrupt):
    expected = {"aci-manager"} if mode == "broker" else {"aci-manager", "aci-mcp", "run.sh"}
    children = {}
    with child(OWNER, mode) as p:
        try:
            while expected:
                role, pid, ppid = line(p).decode().split()
                assert role in expected and int(ppid) == p.pid
                expected.remove(role)
                children[int(pid)] = os.pidfd_open(int(pid))
            if abrupt:
                p.kill()
            else:
                p.stdin.close()
            assert p.wait(timeout=4) == (-signal.SIGKILL if abrupt else 0)
            for pid, fd in children.items():
                assert select.select([fd], [], [], 2)[0], "orphaned private service"
                if abrupt:
                    assert os.waitpid(pid, 0) == (pid, signal.SIGKILL)
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=3)
            for pid, fd in children.items():
                try:
                    if not select.select([fd], [], [], 0)[0]:
                        signal.pidfd_send_signal(fd, signal.SIGKILL)
                    os.waitpid(pid, 0)
                except (ProcessLookupError, ChildProcessError):
                    pass
                finally:
                    os.close(fd)


def abandoned_wait(stream):
    read, write = os.pipe()
    try:
        with child(WAITING, str(read), pass_fds=(read,)) as client:
            assert line(client).startswith(b"tandem-agent PID ")
            assert line(client) == b"attempt\n"
            client.stdin.write(b'{"method":"initialize"}\n')
            getattr(client, stream).close()
            # Release the rejected connection only after the host has gone.
            os.write(write, b"1")
            assert client.wait(timeout=2) == 0
            assert not client.stderr.read(), "reconnected for a dead client"
    finally:
        os.close(read)
        os.close(write)


@contextmanager
def connected(inbound):
    read, write = os.pipe()
    with os.fdopen(read, "rb", 0) as src, os.fdopen(write, "wb", 0) as dst:
        peer, link = (dst, src) if inbound else (src, dst)
        if not inbound:
            fcntl.fcntl(link, fcntl.F_SETPIPE_SZ, 4096)
        fd = link.fileno()
        with child(RELAY, str(fd), pass_fds=(fd,)) as client:
            link.close()
            assert line(client) == b"ready\n"
            fcntl.fcntl(client.stdout, fcntl.F_SETPIPE_SZ, 4096)
            yield client, peer


def pairing_failures():
    # Synthetic consumers only. Exercise the real pipe and interruption loop
    # without mounting or removing any host socket.
    pair = runpy.run_path(str(ENTRY))["paired_mcp"]
    for failure in ("early-exit", "timeout", "cancel", "withdraw"):
        @contextmanager
        def command(root, role, *, grant_fd):
            assert role == "aci-mcp"
            script = "import time; time.sleep(10)"
            if failure == "early-exit":
                script = "raise SystemExit(1)"
            elif failure == "withdraw":
                script = f"import os; os.read({grant_fd}, 1); os.read({grant_fd}, 1)"
            yield [sys.executable, "-IB", "-c", script], (grant_fd, grant_fd)

        def reject(_):
            assert failure == "withdraw"
            raise RuntimeError("denied withdrawal")

        before = time.monotonic()
        with patch.dict(pair.__globals__, client_sandbox=command):
            try:
                pair(None, "synthetic", sp.DEVNULL, reject, lambda:failure != "cancel")
            except RuntimeError as err:
                if failure == "withdraw":
                    assert str(err) == "denied withdrawal"
            else:
                raise AssertionError("grant escaped failed pairing")
        if failure == "timeout":
            assert 3 <= time.monotonic() - before < 7
        try:
            os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            continue
        raise AssertionError("unreaped isolated child after failed pairing")


def channels():
    with connected(True) as (client, peer):
        reply = bytes(range(256)) * 256
        os.set_blocking(peer.fileno(), False)
        received = bytearray()
        sent = 0
        while len(received) < len(reply):
            readable, writable, _ = select.select([client.stdout], [] if peer.closed else [peer], [], 3)
            assert readable or writable
            if writable:
                sent += peer.write(reply[sent:])
                if sent == len(reply):
                    peer.close()
            if readable:
                chunk = os.read(client.stdout.fileno(), 8192)
                assert chunk, "truncated final frame"
                received += chunk
        assert received == reply and client.wait(timeout=2) == 0
    with connected(True) as (client, peer):
        # Peer keeps writing, SDK never drains the tiny output pipe.
        assert peer.write(b"x" * 8192) == 8192
        assert select.select([client.stdout], [], [], 2)[0]
        client.stdin.close()
        assert client.wait(timeout=2) == 0
    with connected(True) as (client, peer):
        # The broker exits before the SDK can read the full final response.
        assert peer.write(b"x" * 8192) == 8192
        assert select.select([client.stdout], [], [], 2)[0]
        peer.close()
        assert client.wait(timeout=3) == 1 and not client.stderr.read()
    with connected(False) as (client, peer):
        # SDK sends data while the peer's receive side is stalled.
        client.stdin.write(b"request\n")
        assert select.select([peer], [], [], 2)[0] and peer.read(8) == b"request\n"
        os.set_blocking(client.stdin.fileno(), False)
        sent = 0
        until = time.monotonic() + 2
        while sent < 16384 and time.monotonic() < until:
            if select.select([], [client.stdin], [], .1)[1]:
                sent += os.write(client.stdin.fileno(), b"x" * 16384)
        assert sent >= 16384 and select.select([peer], [], [], 2)[0]
        client.stdout.close()
        assert client.wait(timeout=2) == 0


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without -O")
    os.umask(0o077)
    # Adopt and reap only descendants of this isolated test process.
    assert ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0  # PR_SET_CHILD_SUBREAPER
    supervising("broker", False)
    supervising("broker", True)
    supervising("demo", True)
    print("PASS broker EOF and SIGKILL, demo SIGKILL, private manager, MCP and desktop roles gone")
    for failure in ("memfd", "seals"):
        with child(NO_SEALS, failure) as probe:
            assert probe.wait(timeout=4) == 0 and not probe.stdout.read() and not probe.stderr.read()
    print("PASS memfd creation and sealing failure rejected without a disk credential")
    pairing_failures()
    print("PASS early exit, stalled mount timeout, cancellation and denied withdrawal fail closed")
    for stream in ("stdin", "stdout"):
        abandoned_wait(stream)
    print("PASS no stale retry after either host pipe closes with a queued initialize")
    channels()
    print("PASS final 64 KiB intact, stalled final drain fails closed, both directions disconnect")
