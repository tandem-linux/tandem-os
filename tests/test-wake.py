"""Offline Linux tests for login VM wake. Only private, simulated local monitors."""
import json
import os
from pathlib import Path
import runpy
import socket
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch


root = Path(__file__).resolve().parents[1]
build = "debian13-20261227-232001-hvGilc"


def login_dispatch(home):
    # Substitute only the root/user lookup and launcher. Never touch a
    # real user's state directory, build records, disks or KVM.
    uid = str(os.getuid())
    assert uid != "0", "Run as a normal Linux user"
    script = (root / "login.sh").read_text()
    lookup = 'home=$(getent passwd "$uid" | cut -d: -f6)'
    assert lookup in script
    (home / "login.sh").write_text(script.replace("$EUID == 0", "$EUID == $UID")
                                   .replace(lookup, "home=$PWD"))
    (home / "launch.sh").write_text('echo "$TANDEM_VM_STATE_DIR $TANDEM_VM_GPU $2"\n')
    for gpu in (False, True):
        for explicit in (False, True):
            edition = "login" + ("-gpu" if gpu else "") + ("-" + build if explicit else "")
            state = home / ".local/state" / ("tandem-vm-" + edition)
            args = (["gpu"] if gpu else []) + (["build", build] if explicit else [])
            def check(ok):
                result = subprocess.run(["bash", "login.sh", *args, "wake"], cwd=home,
                    env=dict(PATH="/usr/bin:/bin", TANDEM_DEV_UID=uid, TANDEM_VM_STATE_DIR="ignore"),
                    text=True, capture_output=True, timeout=3)
                assert (result.returncode == 0) == ok, result
                assert result.stdout == (f"{state} {int(gpu)} wake\n" if ok else ""), result
            check(False)
            assert not state.exists()
            state.mkdir(mode=0o700, parents=True)
            marker = state / "path"
            folder = f"/mnt/h/tandem-linux/vm-login/{build}/run-20261227-232001-CAT123\n"
            marker.write_text(folder)
            check(False)  # stopped overlay stays stopped
            with socket.socket(socket.AF_UNIX) as listener:
                listener.bind(str(state / "qmp.sock"))
                check(True)
                if explicit:
                    marker.write_text(folder.replace(build, build[:-1] + "X"))
                    check(False)


def respond(conn, stream, command, result):
    req = json.loads(stream.readline())
    assert req["execute"] == command and "_deadline" not in req.get("arguments", {}), req
    if result is not None:
        conn.sendall(json.dumps({"return": result, "id": req["id"]}).encode() + b"\n")
    return req.get("arguments", {})


def agent_shutdown(agent):
    # The only power command here is JSON received by our dummy agent.
    for ping in (True, False):
        conn, _ = agent.accept()
        conn.settimeout(2)
        with conn, conn.makefile("rb") as stream:
            if ping:
                respond(conn, stream, "guest-ping", {})
                continue
            args = respond(conn, stream, "guest-exec", {"pid": 27})
            assert args["path"] == "/usr/bin/systemd-run" and args["arg"][-1] == "poweroff"
            assert respond(conn, stream, "guest-exec-status", {"exited": True, "exitcode": 0}) == {"pid": 27}


def exercise(mode, states, ok, message=""):
    with tempfile.TemporaryDirectory(dir="/tmp") as folder, socket.socket(socket.AF_UNIX) as monitor, \
            socket.socket(socket.AF_UNIX) as agent:
        state = Path(folder)
        env = dict(PATH="/usr/bin:/bin", HOME=folder, TANDEM_VM_STATE_DIR=folder,
                   TANDEM_IMAGE="unused", PYTHONDONTWRITEBYTECODE="1")
        cmd = ["bash", str(root/"vm.sh"), mode]
        if mode == "wake":
            missing = subprocess.run(cmd, env=env, capture_output=True, timeout=2)
            assert missing.returncode and not list(state.iterdir())
        for sock, filename in ((monitor, "qmp.sock"), (agent, "qga.sock")):
            sock.bind(str(state/filename))
            sock.listen()
            sock.settimeout(3)
        (state/"qemu.pid").write_text("0\n")
        with subprocess.Popen(cmd, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                conn, _ = monitor.accept()
                conn.settimeout(2)
                with conn, conn.makefile("rb") as stream:
                    conn.sendall(b'{"QMP":{}}\n')
                    respond(conn, stream, "qmp_capabilities", {})
                    for i, status in enumerate(states):
                        respond(conn, stream, "query-status", {"status": status} if status else None)
                        if status is None:
                            conn.shutdown(socket.SHUT_WR)
                        if not i and status == "suspended":
                            conn.sendall(b'{"event":"WAKEUP"}\n')
                            respond(conn, stream, "system_wakeup", {})
                    if mode == "stop" and ok:
                        agent_shutdown(agent)
                        for filename in ("qemu.pid", "qmp.sock", "qga.sock"):
                            (state/filename).unlink()
                    stdout, stderr = child.communicate(timeout=4)
                    assert not stream.readline(), "Unexpected monitor command"
                    assert (child.returncode == 0) == ok and message in stdout+stderr, (stdout, stderr)
                    assert (state/"qemu.pid").exists() == (mode != "stop" or not ok)
            finally:
                if child.poll() is None:
                    child.kill()


def timeout_test():
    with patch.object(sys, "argv", ["vm.py", "-", "test"]):
        vm = runpy.run_path(str(root/"vm.py"))
    left, right = socket.socketpair()
    qmp = object.__new__(vm["Channel"])
    with left, right, left.makefile("rb") as stream:
        qmp.s, qmp.f = left, stream
        left.settimeout(2)
        started = time.monotonic()
        try:
            vm["wake"](qmp, timeout=.08)
        except TimeoutError:
            assert time.monotonic() - started < 1 and left.gettimeout() == 2
        else:
            raise AssertionError("Unresponsive monitor accepted")

    class Sleeping:
        def __init__(self):
            self.commands = []

        def call(self, name, **kwargs):
            self.commands.append(name)
            return {"status": "suspended"} if name == "query-status" else {}

    monitor = Sleeping()
    try:
        vm["wake"](monitor, timeout=.08)
    except TimeoutError:
        assert monitor.commands.count("system_wakeup") == 1
    else:
        raise AssertionError("Wake acknowledged without reaching running")


with tempfile.TemporaryDirectory(dir="/tmp") as directory:
    login_dispatch(Path(directory))
exercise("wake", ["running"], True, "already running")
exercise("wake", ["suspended", "suspended", "running"], True, "resumed")
exercise("wake", ["paused"], False, "paused")
exercise("wake", ["unknown"], False, "unknown")
exercise("wake", ["suspended", "paused"], False, "paused")
exercise("stop", ["suspended", "running"], True)
exercise("stop", ["paused"], False)
exercise("stop", [None], False)
timeout_test()
print("PASS offline CPU/GPU build routing, no auto-start, wake, state guards, guest shutdown and timeout")
