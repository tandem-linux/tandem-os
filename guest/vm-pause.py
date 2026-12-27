"""Guest half of the SDDM image's logind suspend transaction."""
import os
from pathlib import Path
import re
import select
import stat
import subprocess
import sys


PORT = "/dev/virtio-ports/org.tandem.pause.0"
REQUEST = b"TANDEM_PAUSE_1\n"
READY = b"TANDEM_READY_1\n"
DESKTOP = "/opt/tandem/tandem-os"
LOCK = "/opt/tandem/session/tandem-lock"
PROC = Path("/proc")
CGROUP = Path("/sys/fs/cgroup/user.slice")
AWAKE = Path("/run/tandem-vm/awake")


def query(*args):
    return subprocess.check_output(args, text=True, timeout=2, stderr=subprocess.DEVNULL).strip()


def active_session():
    return query("/usr/bin/loginctl", "show-seat", "seat0", "-p", "ActiveSession", "--value")


def locked_desktop(session):
    if not re.fullmatch(r"[a-zA-Z0-9]+", session):
        return False
    scope = f"session-{session}.scope"
    expected = dict(Name="tandem", User="1000", Service="sddm", Seat="seat0",
                    Active="yes", Remote="no", Type="wayland", Class="user", Scope=scope)
    props = query("/usr/bin/loginctl", "show-session", session,
                  *("--property=" + key for key in expected))
    if dict(line.split("=", 1) for line in props.splitlines()) != expected:
        return False

    # SystemServices starts a foreground locker directly. The bundled
    # swaylock signals readiness and closes fd 1 only after the compositor
    # confirms the lock. Ignore its PAM child and any idle lock elsewhere.
    members = (CGROUP / "user-1000.slice" / scope / "cgroup.procs").read_text().split()
    for pid in members:
        lock = PROC / pid
        try:
            if lock.stat().st_uid != 1000 or os.readlink(lock / "exe") != LOCK:
                continue
            status = dict(line.split(":", 1) for line in (lock / "status").read_text().splitlines())
            parent = status["PPid"].strip()
            if parent not in members or status["State"].strip()[0] not in "RS":
                continue
            desktop = PROC / parent
            if desktop.stat().st_uid != 1000 or os.readlink(desktop / "exe") != DESKTOP:
                continue
            with (lock / "cmdline").open("rb") as args:
                if args.read(128).split(b"\0")[:3] != [os.fsencode(LOCK), b"--ready-fd", b"1"]:
                    continue
            if "1" not in os.listdir(lock / "fd") and os.readlink(lock / "exe") == LOCK:
                return True
        except (FileNotFoundError, ProcessLookupError):
            continue
    return False


def exchange(fd):
    poll = select.poll()
    poll.register(fd, select.POLLIN)
    if poll.poll(0):
        raise RuntimeError("pause channel disconnected or already has data")
    if os.write(fd, REQUEST) != len(REQUEST):
        raise RuntimeError("incomplete pause request")
    print("VM pause requested with locked desktop", flush=True)
    # The monitor queues READY after QMP stop. Execution resumes only on
    # cont, possibly with a large clock jump. Count short polls, not elapsed
    # wall time. Always attempt a nonblocking read even after a timeout.
    reply = b""
    for _ in range(50):
        poll.poll(100)
        try:
            block = os.read(fd, len(READY) + 1 - len(reply))
        except BlockingIOError:
            continue
        if not block or not READY.startswith(reply + block):
            raise RuntimeError("missing or invalid pause acknowledgement")
        reply += block
        if reply == READY:
            return
    raise RuntimeError("pause acknowledgement timed out")


def pause():
    fd = os.open(PORT, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    try:
        port = os.fstat(fd)
        if not stat.S_ISCHR(port.st_mode) or (port.st_uid, port.st_gid, stat.S_IMODE(port.st_mode)) != (0, 0, 0o600):
            raise RuntimeError("pause channel is not a private root device")
        session = active_session()
        if query("/usr/bin/busctl", "--system", "get-property", "org.freedesktop.login1",
                 "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PreparingForSleep") != "b true":
            raise RuntimeError("no logind sleep transaction")
        if not locked_desktop(session) or active_session() != session:
            raise RuntimeError("no matching locked desktop on seat0")
        exchange(fd)
        AWAKE.touch(mode=0o644)
        print("VM pause acknowledged, returning to logind", flush=True)
    finally:
        os.close(fd)


if __name__ == "__main__":
    try:
        pause()
    except RuntimeError as error:
        sys.exit(f"VM pause refused: {error}")
    except (OSError, KeyError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"VM pause unavailable: {type(error).__name__}")
