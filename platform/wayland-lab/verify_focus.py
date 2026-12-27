"""Trusted parent of lab processes. Never attach to an existing desktop."""
from contextlib import contextmanager
import os
import select
import socket
import subprocess as sp
import time

# Same projection as niri-focus::Observation. Exact bytes also detect any
# unauthorised metadata before a value could leave the test harness.
TILED = b'"focused_tiled"\n'
FLOATING = b'"focused_floating"\n'
OFF = b'"unavailable"\n'


def check(actual, expected):
    if actual != expected:
        raise AssertionError("Unexpected projected state, suppressed")


@contextmanager
def observe(lab, wrong_pid=False):
    child = lab.clients["own"]
    if child.poll() is not None or lab.compositor.poll() is not None:
        raise RuntimeError("Stopped test process")
    control, internal = socket.socketpair()
    control.settimeout(3)
    with control, internal, socket.socket(socket.AF_UNIX) as ipc:
        ipc.settimeout(2)
        ipc.connect(str(lab.ipc))
        pin = os.pidfd_open(child.pid)
        try:
            if child.poll() is not None:
                raise RuntimeError("Window stopped while binding")
            fds = ipc.fileno(), internal.fileno(), pin
            expected = lab.clients["qt"].pid if wrong_pid else child.pid
            proc = sp.Popen([lab.work / "client-focus", *map(str, fds),
                             str(lab.compositor.pid), str(expected)],
                            stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE, pass_fds=fds,
                            close_fds=True, env={"TANDEM_PRIVATE_LAB": "1"}, bufsize=0)
        finally:
            os.close(pin)
        ipc.close()
        internal.close()
        try:
            ready = control.recv(1)
            if wrong_pid:
                check(ready, b"")
                check(proc.wait(timeout=3), 2)
            else:
                check(ready, b"S")
            yield proc, control
        finally:
            control.close()
            if proc.poll() is None:
                try:
                    proc.wait(timeout=2)
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise
            check(proc.stderr.read(), b"")
            proc.stdin.close()
            proc.stdout.close()
            proc.stderr.close()


def grant(ctrl, permitted=True):
    ctrl.sendall(b"G")
    check(ctrl.recv(1), b"1" if permitted else b"0")


def read(proc, expected, request=b"?"):
    proc.stdin.write(request)
    check(bool(select.select([proc.stdout], [], [], 3)[0]), True)
    check(proc.stdout.readline(128), expected)


def run(lab):
    lab.focus("own")
    with observe(lab, wrong_pid=True):
        pass
    with observe(lab) as (observer, control):
        read(observer, OFF)
        read(observer, OFF, b"G")
        read(observer, OFF)
        grant(control)
        read(observer, TILED)
        print("PASS pinned Qt process, wrong PID and self-approval denied, focused_tiled")
        if os.environ.get("TANDEM_TEST_IDLE") == "1":
            time.sleep(31)
            read(observer, OFF)
            grant(control)
            print("PASS expired after 30s idle without reusing a grant")
        # No observation while away. A poll-only adapter would incorrectly
        # reuse the original grant after focus came back to the same window.
        lab.focus("qt")
        lab.focus("own")
        read(observer, OFF)
        grant(control)
        read(observer, TILED)
        control.sendall(b"R")
        check(control.recv(1), b"0")
        read(observer, OFF)
        print("PASS loss + regain between reads and explicit revocation invalidate old access")

        # A second process draws the same shared title and claims the same app
        # ID. It must never qualify under the first process's grant.
        grant(control)
        lab.start("twin", role="own")
        lab.focus("twin")
        read(observer, OFF)
        grant(control, permitted=False)
        read(observer, OFF)
        lab.clients["twin"].terminate()
        lab.clients["twin"].wait(timeout=3)
        lab.focus("own")
        read(observer, OFF)
        print("PASS matching app_id on an unrelated PID is withheld")

        grant(control)
        lab.change("own", "floating enable, border none")
        lab.focus("own")
        read(observer, OFF)
        grant(control)
        read(observer, FLOATING)
        print("PASS mode switch requires a fresh grant, focused_floating")
        control.close()
        check(observer.wait(timeout=3), 0)
        check(observer.stdout.read(), b"")
    with observe(lab) as (observer, control):
        read(observer, OFF)
        grant(control)
        read(observer, FLOATING)
        lab.clients["own"].terminate()
        lab.clients["own"].wait(timeout=3)
        check(observer.wait(timeout=3), 0)
        check(observer.stdout.read(), b"")
        print("PASS owner channel loss, new session default deny and Qt process exit cleanup")
