"""Private QEMU monitor and guest-agent client. Never opens a TCP listener."""
import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import sys
import time
import uuid

state, action, *args = sys.argv[1:]
state = Path(state)


class Channel:
    def __init__(self, name, timeout=10, folder=None):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(timeout)
        self.s.connect(str((folder or state) / (name + ".sock")))
        self.f = self.s.makefile("rwb", buffering=0)
        if name == "qmp":
            assert "QMP" in self.read()
            self.call("qmp_capabilities")

    def read(self):
        data = self.f.readline()
        if not data:
            raise ConnectionError("VM channel closed")
        return json.loads(data)

    def call(self, name, /, **kwargs):
        req = {"execute": name, "id": uuid.uuid4().hex}
        if kwargs:
            req["arguments"] = kwargs
        self.s.sendall(json.dumps(req).encode() + b"\n")
        while True:
            result = self.read()
            if result.get("id") != req["id"]:
                continue
            if "error" in result:
                raise RuntimeError(result["error"])
            return result["return"]


USER_ENV = r"""
set -eu
uid=$(id -u tandem)
runtime=/run/user/$uid
cd /home/tandem
if test -r /etc/tandem-ai.env; then
    set -a
    . /etc/tandem-ai.env
    unset TANDEM_WISH_URL
    set +a
fi
display=$(find "$runtime" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' | head -1)
ipc=$(find "$runtime" -maxdepth 1 -type s -name 'sway-ipc.*.sock' | head -1)
exec runuser -u tandem -- env LANG=C.UTF-8 XDG_RUNTIME_DIR="$runtime" XDG_SESSION_TYPE=wayland \
    WAYLAND_DISPLAY="$display" SWAYSOCK="$ipc" DBUS_SESSION_BUS_ADDRESS="unix:path=$runtime/bus" "$@"
"""

HEALTH = r"""
set -eu
echo "Debian $(cat /etc/debian_version) | Linux $(uname -r) | $(id -un)"
test -S "$SWAYSOCK"
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
systemctl is-active tandem-vm.service
session=$(loginctl show-user tandem -p Display --value)
test -n "$session"
loginctl show-session "$session" -p Active -p Class -p State -p Type -p Remote -p LockedHint
test "$(loginctl show-session "$session" -p Type --value)" = wayland
test "$(loginctl show-session "$session" -p Active --value)" = yes
pgrep -ax tandem-os
swaymsg -t get_tree -r | python3 -c '
import json,sys
def nodes(n):
    yield n
    for c in n["nodes"]+n["floating_nodes"]:
        yield from nodes(c)
apps=[n for n in nodes(json.load(sys.stdin)) if n.get("app_id") and n.get("visible")]
print([(a["name"],a["app_id"],a["rect"]) for a in apps])
assert any(a["name"] == "tandem OS" or "tandem" in a["app_id"].lower() for a in apps)
'
"""


def execute(argv, *, user=True):
    if user:
        argv = ["/bin/bash", "-c", USER_ENV, "--", *argv]
    qga = Channel("qga", 4)
    pid = qga.call("guest-exec", path=argv[0], arg=argv[1:], **{"capture-output": True})["pid"]
    deadline = time.monotonic() + int(os.environ.get("TANDEM_EXEC_TIMEOUT", "120"))
    while True:
        r = qga.call("guest-exec-status", pid=pid)
        if r["exited"]:
            break
        if time.monotonic() > deadline:
            raise TimeoutError("The guest command is still running")
        time.sleep(.1)
    out, err = (base64.b64decode(r.get(k, "")) for k in ("out-data", "err-data"))
    return r.get("exitcode", 128 + r.get("signal", 0)), out, err


def report(result):
    code, out, err = result
    sys.stdout.buffer.write(out)
    sys.stderr.buffer.write(err)
    sys.exit(code)


def check():
    deadline = time.monotonic() + int(os.environ.get("TANDEM_BOOT_TIMEOUT", "100"))
    last = None
    while time.monotonic() < deadline:
        try:
            Channel("qga", 2).call("guest-ping")
            result = execute(["bash", "-c", HEALTH])
            if result[0] == 0:
                time.sleep(2)
                result = execute(["bash", "-c", HEALTH])
                if result[0] == 0:
                    report(result)
            last = (result[1] + result[2]).decode(errors="replace")
        except (OSError, RuntimeError) as e:
            last = str(e)
        time.sleep(1)
    sys.exit(f"No active Tandem desktop. {last}\nCheck serial.log and 'bash vm.sh logs'.")


def upgrade(source):
    """Copy a trusted, local VM package over the private virtio channel."""
    guest_path = "/root/tandem-" + uuid.uuid4().hex + ".deb"
    digest = hashlib.sha256()
    agent = Channel("qga", timeout=30)
    with Path(source).open("rb") as src:
        f = agent.call("guest-file-open", path=guest_path, mode="wb")
        try:
            while data := src.read(128 * 1024):
                digest.update(data)
                written = agent.call("guest-file-write", handle=f,
                                     **{"buf-b64": base64.b64encode(data).decode()})
                if written["count"] != len(data):
                    raise OSError("Short write on guest disk")
        finally:
            agent.call("guest-file-close", handle=f)
            agent.f.close()
            agent.s.close()
    install = r"""
set -eu
trap 'unlink "$1"' EXIT
printf '%s  %s\n' "$2" "$1" | sha256sum -c -
test "$(dpkg-deb -f "$1" Package)" = tandem-desktop-vm
test -f /etc/systemd/system/tandem-vm.service
dpkg --no-act --install "$1"
systemctl stop tandem-vm
dpkg --install "$1"
dpkg --verify tandem-desktop-vm
systemctl start tandem-vm
dpkg-query -W tandem-desktop-vm
"""
    result = execute(["/bin/bash", "-c", install, "--", guest_path, digest.hexdigest()], user=False)
    if result[0]:
        report(result)
    sys.stdout.buffer.write(result[1])
    sys.stderr.buffer.write(result[2])
    check()


def stream_gpu():
    """One attached viewer. The guest sends JPEG damage rectangles over virtio."""
    import fcntl
    import select
    import threading
    lock = (state / "viewer.lock").open("w")
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    unit = "tandem-local-display.service"
    port = "/dev/virtio-ports/org.tandem.display.0"

    def stop():
        execute(["systemctl", "--user", "stop", unit])

    def read_batches():
        # Do not hold a buffered stdin lock while the other thread exits on
        # disconnect. Several short mouse events can arrive in the same read.
        pending = b""
        while data := os.read(sys.stdin.fileno(), 65536):
            pending += data
            while b"\n" in pending:
                line, pending = pending.split(b"\n", 1)
                yield json.loads(line)
            if len(pending) > 65536:
                raise ValueError("Input batch too large")

    def input_worker():
        try:
            for events in read_batches():
                if not isinstance(events, list) or len(events) > 256:
                    break
                if not events:
                    continue
                qmp = Channel("qmp", 3)
                try:
                    qmp.call("input-send-event", events=events)
                finally:
                    qmp.f.close()
                    qmp.s.close()
        finally:
            closed.set()

    stop()
    closed = threading.Event()
    with socket.socket(socket.AF_UNIX) as video:
        video.connect(str(state / "video.sock"))
        rc, _, err = execute(["bash", "-ec",
            'test -w "$2"; exec systemd-run --user --collect --unit="$1" '
            '-E WAYLAND_DISPLAY="$WAYLAND_DISPLAY" -E XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" '
            '/bin/sh -c \'exec /usr/local/bin/tandem-display > "$1"\' -- "$2"', "--", unit, port])
        if rc:
            raise RuntimeError(err.decode(errors="replace"))
        threading.Thread(target=input_worker, daemon=True).start()
        first = time.monotonic() + 12
        try:
            while not closed.is_set():
                if not select.select([video], [], [], .3)[0]:
                    if first and time.monotonic() >= first:
                        raise TimeoutError("Guest display did not produce an initial frame")
                    continue
                block = video.recv(262144)
                if not block:
                    break
                first = None
                sys.stdout.buffer.write(block)
                sys.stdout.buffer.flush()
        finally:
            stop()


def display():
    """Each frame uses a short QMP connection so vm.ps1 stop still works."""
    import struct
    import tempfile
    import zlib
    with tempfile.TemporaryDirectory(dir="/dev/shm") as tmp:
        path = Path(tmp) / "frame.ppm"
        previous = None
        for line in sys.stdin.buffer:
            events = json.loads(line)
            if not isinstance(events, list) or len(events) > 256:
                raise ValueError("Invalid input batch")
            qmp = Channel("qmp")
            try:
                if events:
                    qmp.call("input-send-event", events=events)
                qmp.call("screendump", filename=str(path), format="ppm")
            finally:
                qmp.f.close()
                qmp.s.close()
            frame = path.read_bytes()
            data = zlib.compress(frame, 1) if frame != previous else b""
            previous = frame
            sys.stdout.buffer.write(struct.pack("<I", len(data)) + data)
            sys.stdout.buffer.flush()


def sessions():
    """Query only known local QMP sockets. A saved overlay is not proof of a live guest."""
    import struct
    base = Path.home()/".local/state"
    names = {"cpu": "", "gl-lab": "-gl", "dev-cpu": "-dev", "gpu": "-gpu",
             "inbox": "-inbox", "rename": "-rename", "preview": "-preview"}
    print(f'{"Edition":10} {"QEMU":15} {"KVM":4} {"RSS MiB":>8}  Session')
    for name, suffix in names.items():
        folder = base/("tandem-vm"+suffix)
        if not folder.is_dir() or folder.is_symlink():
            continue
        endpoint = folder/"qmp.sock"
        status = "unavailable" if endpoint.is_socket() else "no socket"
        kvm = memory = "-"
        session = "-"
        try:
            marker = folder/"path"
            if marker.is_file() and not marker.is_symlink():
                session = Path(marker.read_text().strip()).name
            if not endpoint.is_symlink() and endpoint.is_socket():
                monitor = Channel("qmp", timeout=1, folder=folder)
                try:
                    status = monitor.call("query-status")["status"]
                    kvm = "yes" if monitor.call("query-kvm")["enabled"] else "no"
                    # Read RSS for the live peer, never a PID from a previous run.
                    pid, uid, _ = struct.unpack("3i", monitor.s.getsockopt(
                        socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))
                    if pid > 0 and uid == os.geteuid():
                        fields = Path(f"/proc/{pid}/statm").read_text().split()
                        memory = str(round(int(fields[1])*os.sysconf("SC_PAGE_SIZE")/1048576))
                finally:
                    monitor.f.close()
                    monitor.s.close()
        except (OSError, RuntimeError, KeyError, ValueError, IndexError, AssertionError):
            pass
        print(f"{name:10} {status:15} {kvm:4} {memory:>8}  {session}")


def main():
    if action == "sessions":
        return sessions()
    if action == "gpu-display":
        return stream_gpu()
    if action == "display":
        return display()
    if action == "upgrade" and len(args) == 1:
        upgrade(args[0])
    if action == "exec" and args:
        report(execute(args))
    if action == "logs":
        report(execute(["/usr/bin/journalctl", "-b", "--no-pager", "-n", "100",
                        "_SYSTEMD_UNIT=tandem-vm.service", "+", "_UID=1000"], user=False))
    if action == "check":
        check()
    qmp = Channel("qmp")
    if action == "ping":
        qmp.call("query-status")
    elif action == "info":
        print(json.dumps({key: qmp.call("query-" + key) for key in ["status", "kvm"]}))
    elif action == "stop":
        try:
            rc, _, _ = execute(["/usr/bin/systemd-run", "--on-active=1s", "--no-block",
                                "/usr/bin/systemctl", "poweroff"], user=False)
            if rc:
                qmp.call("system_powerdown")
        except (OSError, RuntimeError):
            try:
                qmp.call("system_powerdown")
            except ConnectionError:
                pass  # Poweroff can close both sockets before the last response.
    elif action == "capture":
        out = Path((state / "path").read_text().strip()) / f"desktop-{time.time_ns()}.png"
        qmp.call("screendump", filename=str(out), format="png")
        print(out)
    elif action == "key" and args:
        qmp.call("send-key", keys=[{"type": "qcode", "data": k} for k in args])
    elif action == "click" and len(args) == 2:
        x, y = map(int, args)
        if not 0 <= x < 1440 or not 0 <= y < 900:
            sys.exit("Coordinates outside the default 1440x900 screen")
        qmp.call("input-send-event", events=[
            {"type": "abs", "data": {"axis": "x", "value": round(x * 32767 / 1439)}},
            {"type": "abs", "data": {"axis": "y", "value": round(y * 32767 / 899)}}])
        time.sleep(.15)
        for down in (True, False):
            qmp.call("input-send-event",
                     events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            time.sleep(.08)
    else:
        sys.exit("Missing command or argument")


if __name__ == "__main__":
    main()
