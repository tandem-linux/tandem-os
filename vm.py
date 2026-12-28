"""Private QEMU monitor and guest-agent client. Never opens a TCP listener."""
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import socket
import stat
import struct
import sys
import time
import uuid

state, action, *args = sys.argv[1:]
state = Path(state)
# Also resolves correctly under python -IB and runpy from a different cwd.
_pause_spec = importlib.util.spec_from_file_location("vm_pause", Path(__file__).resolve().with_name("vm_pause.py"))
vm_pause = importlib.util.module_from_spec(_pause_spec)
_pause_spec.loader.exec_module(vm_pause)


class Channel:
    def __init__(self, name, timeout=10, folder=None):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(timeout)
        self.s.connect(str((folder or state) / (name + ".sock")))
        # Unbuffered readline() issues a recv for each byte of every reply.
        # Buffer reads only. Requests still go straight through sendall().
        self.f = self.s.makefile("rb")
        if name == "qmp":
            assert "QMP" in self.read()
            self.call("qmp_capabilities")

    def read(self):
        data = self.f.readline()
        if not data:
            raise ConnectionError("VM channel closed")
        return json.loads(data)

    def call(self, name, /, *, _deadline=None, **kwargs):
        req = {"execute": name, "id": uuid.uuid4().hex}
        if kwargs:
            req["arguments"] = kwargs
        if _deadline is not None and time.monotonic() >= _deadline:
            raise TimeoutError("VM monitor deadline expired")
        self.s.sendall(json.dumps(req).encode() + b"\n")
        while True:
            if _deadline is None:
                result = self.read()
            else:
                # Unrelated QMP events cannot extend the wake deadline.
                left = _deadline - time.monotonic()
                if left <= 0:
                    raise TimeoutError("Timed out waiting for the VM monitor")
                previous = self.s.gettimeout()
                try:
                    self.s.settimeout(min(previous, left) if previous else left)
                    result = self.read()
                finally:
                    self.s.settimeout(previous)
            if result.get("id") != req["id"]:
                continue
            if "error" in result:
                raise RuntimeError(result["error"])
            return result["return"]


def wake(qmp, timeout=10):
    """Continue a managed VM pause or wake a guest suspended through ACPI."""
    if vm_pause.managed(state):
        return vm_pause.resume(qmp, state, timeout)
    deadline = time.monotonic() + timeout
    requested = False
    while time.monotonic() < deadline:
        info = qmp.call("query-status", _deadline=deadline)
        status = info.get("status") if isinstance(info, dict) else None
        if status == "running":
            return requested
        if status != "suspended":
            raise RuntimeError(f"VM state is {status or 'unknown'}. Cannot wake this VM.")
        if not requested:
            qmp.call("system_wakeup", _deadline=deadline)
            requested = True
        else:
            time.sleep(min(.1, max(0, deadline-time.monotonic())))
    raise TimeoutError("Timed out waiting for the VM to return to running")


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
if test -f /etc/tandem-vm-login.conf; then
    systemctl is-active sddm.service
    test "$(loginctl show-seat seat0 -p ActiveSession --value)" = "$(loginctl show-user tandem -p Display --value)"
    test "$(loginctl show-session "$(loginctl show-user tandem -p Display --value)" -p Service --value)" = sddm
else
    systemctl is-active tandem-vm.service
fi
session=$(loginctl show-user tandem -p Display --value)
test -n "$session"
loginctl show-session "$session" -p Active -p Class -p State -p Type -p Remote -p LockedHint
test "$(loginctl show-session "$session" -p Type --value)" = wayland
test "$(loginctl show-session "$session" -p Active --value)" = yes
pgrep -ax tandem-os
if test -f /etc/systemd/system/tandem-vm.service.d/40-index.conf ||
   grep -qsx TANDEM_INDEX_MODE=service /etc/tandem-vm-login.conf; then
    # Inspect the service activated by the desktop. A health check must not
    # start the worker or cause an otherwise unused socket to look healthy.
    sock="$XDG_RUNTIME_DIR/tandem/index.sock"
    test -S "$sock" && test ! -L "$sock" || exit 1
    test "$(stat -c %u:%a "$sock")" = "$(id -u):600"
    systemctl --user is-active --quiet tandem-indexd.socket
    systemctl --user is-active --quiet tandem-indexd.service
    pid=$(systemctl --user show -p MainPID --value tandem-indexd.service)
    test "/proc/$pid/exe" -ef /opt/tandem/tandem-indexd
    echo "tandem-indexd is active (PID $pid, user socket 0600)"
fi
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


GREETER_HEALTH = r"""
set -eu
test -f /etc/tandem-vm-login.conf
systemctl is-active --quiet sddm.service
test ! -f /etc/systemd/system/tandem-vm.service
session=$(loginctl show-seat seat0 -p ActiveSession --value)
test -n "$session"
test "$(loginctl show-session "$session" -p Name --value)" = sddm
test "$(loginctl show-session "$session" -p Type --value)" = wayland
test "$(loginctl show-session "$session" -p Class --value)" = greeter
test "$(loginctl show-session "$session" -p Active --value)" = yes
pgrep -xu sddm sway >/dev/null
pgrep -u sddm -f '^/usr/bin/sddm-greeter-qt6( |$)' >/dev/null
echo 'SDDM Wayland login screen active. Waiting for the local user.'
"""


GPU_HEALTH = r"""
set -eu
test -c /dev/virtio-ports/org.tandem.login.0
test ! -e /dev/virtio-ports/org.tandem.display.0
session=$(loginctl show-seat seat0 -p ActiveSession --value)
test -n "$session"
user=$(loginctl show-session "$session" -p Name --value)
case "$user" in
    sddm) client='^/usr/bin/sddm-greeter-qt6( |$)' ;;
    tandem) client='^/opt/tandem/tandem-os( |$)' ;;
    *) exit 1 ;;
esac
test "$(loginctl show-session "$session" -p Type --value)" = wayland
for name in sddm tandem; do
    runuser -u "$name" -- test ! -w /dev/virtio-ports/org.tandem.login.0
    runuser -u "$name" -- test ! -w /dev/virtio-ports/org.qemu.guest_agent.0
done
pid=$(pgrep -xu "$user" sway)
grep -zFxq WLR_RENDERER=gles2 "/proc/$pid/environ"
client_pid=$(pgrep -u "$user" -f "$client")
for process in "$pid" "$client_pid"; do
    # A working GL probe alone doesn't prove that the actual applications
    # opened the GPU. Check the compositor and the current Qt process too.
    for _ in {1..50}; do
        if readlink /proc/"$process"/fd/* 2>/dev/null | grep -q '^/dev/dri/renderD[0-9]\+$'; then
            break
        fi
        sleep .1
    done
    node=$(readlink /proc/"$process"/fd/* 2>/dev/null | grep -m1 '^/dev/dri/renderD[0-9]\+$')
    test -n "$node"
    printf '%s uses %s\n' "$(basename "$(readlink "/proc/$process/exe")")" "$node"
done
runtime=/run/user/$(id -u "$user")
display=$(find "$runtime" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' | head -1)
test -n "$display"
gl=$(runuser -u "$user" -- env XDG_RUNTIME_DIR="$runtime" WAYLAND_DISPLAY="$display" \
    QT_QPA_PLATFORM=wayland /usr/local/bin/tandem-gl-probe)
printf 'Seat=%s account=%s WLR_RENDERER=gles2\n%s\n' "$session" "$user" "$gl"
grep -q '^GL_RENDERER=virgl' <<<"$gl"
if grep -Eqi 'llvmpipe|softpipe|Microsoft Basic Render' <<<"$gl"; then exit 1; fi
"""


LOGIN_STATE = re.compile(
    r"tandem-vm-(login(?:-gpu)?)(?:-(debian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}))?")


def is_login_edition():
    return bool(LOGIN_STATE.fullmatch(state.name)) or os.environ.get("TANDEM_VM_LOGIN") == "sddm"


def login_options():
    match = LOGIN_STATE.fullmatch(state.name)
    gpu = match[1] == "login-gpu" if match else os.environ.get("TANDEM_VM_GPU") == "1"
    build = f"build {match[2]} " if match and match[2] else ""
    return ("gpu " if gpu else "") + build


def check():
    deadline = time.monotonic() + int(os.environ.get("TANDEM_BOOT_TIMEOUT", "100"))
    last = None
    while time.monotonic() < deadline:
        try:
            Channel("qga", 2).call("guest-ping")
            if is_login_edition():
                greeter = execute(["/bin/bash", "-c", GREETER_HEALTH], user=False)
                if greeter[0] == 0:
                    report(greeter)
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
    if is_login_edition():
        sys.exit(f"No active SDDM greeter or Tandem desktop. {last}\nCheck this login VM's serial.log and '.\\login.ps1 {login_options()}logs'.")
    sys.exit(f"No active Tandem desktop. {last}\nCheck serial.log and 'bash vm.sh logs'.")


def upload_package(src):
    """Copy an open package over the private virtio channel."""
    guest_path = "/root/tandem-" + uuid.uuid4().hex + ".deb"
    digest = hashlib.sha256()
    agent = Channel("qga", timeout=30)
    try:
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
    finally:
        agent.f.close()
        agent.s.close()
    return guest_path, digest.hexdigest()


def upgrade(source):
    """Keep the original, non-staged lab upgrade and health-check interface."""
    with Path(source).open("rb") as src:
        guest_path, digest = upload_package(src)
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
    result = execute(["/bin/bash", "-c", install, "--", guest_path, digest], user=False)
    if result[0]:
        report(result)
    sys.stdout.buffer.write(result[1])
    sys.stderr.buffer.write(result[2])
    check()


# Executed by the guest agent, never by the host package manager. The
# orchestrator owns the disposable overlay and checks desktop health separately.
GUEST_DESKTOP = r"""
import hashlib
from pathlib import Path
import re
import subprocess
import sys

PACKAGE = "tandem-desktop-vm"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def command(*args, silent=False):
    result = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                            env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin",
                                 "LC_ALL": "C", "DEBIAN_FRONTEND": "noninteractive"})
    require(result.returncode == 0, f"{args[0]} {args[1]} failed")
    if silent:
        # Both --audit and --verify can report problems with a zero exit code.
        require(not result.stdout and not result.stderr, f"{args[0]} {args[1]} reported changes")
    return result.stdout


def field(*args):
    value = command(*args).decode("ascii")
    require(value.endswith("\n") and value.count("\n") == 1, "Expected a single package record")
    return value[:-1]


def installed():
    # Pending numbered status fragments can survive an interrupted dpkg run
    # even if the last complete status record still says installed.
    require(not any(p.name.isdecimal() for p in Path("/var/lib/dpkg/updates").iterdir()),
            "Interrupted package configuration")
    command("dpkg", "--audit", silent=True)
    require(field("dpkg", "--print-architecture") == "amd64", "Unexpected guest architecture")
    fmt = r"-f=${Package}\t${Architecture}\t${Status}\t${Version}\n"
    row = field("dpkg-query", "-W", fmt, PACKAGE).split("\t")
    require(len(row) == 4 and row[:3] == [PACKAGE, "amd64", "install ok installed"],
            "The VM desktop is not fully installed")
    command("dpkg", "--validate-version", row[3], silent=True)
    # package.sh ships DEBIAN/md5sums. A missing manifest must not turn
    # --verify into an empty, successful check of no desktop files.
    manifest = command("dpkg-query", "--control-show", PACKAGE, "md5sums")
    require(any(re.fullmatch(rb"[0-9a-f]{32}  opt/tandem/tandem-os", line) for line in manifest.splitlines()),
            "Missing VM desktop integrity manifest")
    command("dpkg", "--verify", PACKAGE, silent=True)
    return row[3]


def install(path, digest):
    with path.open("rb") as stream:
        require(hashlib.file_digest(stream, "sha256").hexdigest() == digest,
                "Guest SHA-256 mismatch")
    require(Path("/etc/systemd/system/tandem-vm.service").is_file(), "Not a Tandem VM")
    require(field("dpkg-deb", "-f", path, "Package") == PACKAGE, "Unexpected package")
    require(field("dpkg-deb", "-f", path, "Architecture") == "amd64", "Unexpected architecture")
    candidate = field("dpkg-deb", "-f", path, "Version")
    command("dpkg", "--validate-version", candidate, silent=True)
    current = installed()
    command("dpkg", "--compare-versions", candidate, "gt", current)
    command("dpkg", "--no-act", "--install", path)
    command("systemctl", "stop", "tandem-vm")
    command("dpkg", "--install", path)
    require(installed() == candidate, "Unexpected installed VM desktop version")
    command("systemctl", "start", "tandem-vm")
    return candidate


if len(sys.argv) == 1:
    version = installed()
else:
    package = Path(sys.argv[1])
    try:
        version = install(package, sys.argv[2])
    finally:
        package.unlink()
print(version)
"""


def require_trial(expected):
    """Only a fresh, explicitly marked private trial may receive an install."""
    if not state.is_absolute() or state.resolve(strict=True) != state:
        sys.exit("Expected an absolute private trial state directory")
    folder = state.stat()
    if (not stat.S_ISDIR(folder.st_mode) or folder.st_uid != os.geteuid()
            or stat.S_IMODE(folder.st_mode) != 0o700):
        sys.exit("Expected private trial state permissions")
    fd = os.open(state / "candidate-only", os.O_NOFOLLOW | os.O_RDONLY | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as marker:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_nlink != 1
                or stat.S_IMODE(info.st_mode) != 0o600 or marker.read(66) != (expected + "\n").encode()):
            sys.exit("Unmarked trial or unexpected candidate digest")
    endpoint = (state / "qga.sock").lstat()
    if not stat.S_ISSOCK(endpoint.st_mode) or endpoint.st_uid != os.geteuid() or endpoint.st_nlink != 1:
        sys.exit("Expected a private trial guest-agent socket")


def desktop_version(*guest_args):
    code, out, err = execute(["/usr/bin/python3", "-IB", "-c", GUEST_DESKTOP, *guest_args],
                             user=False)
    if code or err or not re.fullmatch(rb"[0-9][0-9a-zA-Z.+:~-]*\n", out):
        sys.stderr.buffer.write(err)
        sys.exit("Guest desktop validation failed")
    sys.stdout.buffer.write(out)


def install_candidate(source, expected):
    if not re.fullmatch(r"[0-9a-f]{64}", expected):
        sys.exit("Expected a lowercase SHA-256 digest")
    path = Path(source)
    if not path.is_absolute() or path.suffix != ".deb" or path.resolve(strict=True) != path:
        sys.exit("Expected an absolute local .deb path")
    require_trial(expected)
    fd = os.open(path, os.O_NOFOLLOW | os.O_RDONLY | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as src:
        if not stat.S_ISREG(os.fstat(fd).st_mode) or hashlib.file_digest(src, "sha256").hexdigest() != expected:
            sys.exit("Candidate SHA-256 mismatch")
        src.seek(0)
        guest_path, sent = upload_package(src)
    if sent != expected:
        sys.exit("Candidate changed during transfer")
    require_trial(expected)
    desktop_version(guest_path, expected)


class PauseBridge:
    """While a viewer is attached the guest can ask to pause only this VM.

    Separate from both monitor and framebuffer. A standalone viewer can
    reattach to a paused VM without waiting for its frozen guest agent.
    """
    def __init__(self):
        import threading
        self.gate = threading.Lock()
        self.closed = threading.Event()
        self.paused = False
        self.refresh = False
        self.worker = None
        self.path = state / "pause.sock"

    def start(self):
        import threading
        if not is_login_edition():
            return
        if (not self.path.is_socket() or self.path.is_symlink() or
                self.path.stat().st_uid != os.geteuid()):
            if vm_pause.managed(state):
                raise RuntimeError("Paused guest missing its dedicated port")
            return
        # A viewer can receive F2 as soon as it advertises the pause.
        # Reconnect the serial port before opening that input path.
        port = socket.socket(socket.AF_UNIX)
        try:
            port.settimeout(2)
            port.connect(str(self.path))
            self.worker = threading.Thread(target=self._listen,args=(port,),daemon=True)
            with self.gate:
                if vm_pause.managed(state):
                    port.sendall(vm_pause.READY)
                self.check()
            self.worker.start()
        except BaseException:
            port.close()
            raise

    def close(self):
        self.closed.set()
        if self.worker:
            self.worker.join(timeout=1)

    def announce(self, status):
        if os.environ.get("TANDEM_VIEWER_STATE") == "1":
            print("TANDEM_VM_"+status, file=sys.stderr, flush=True)

    def check(self):
        # Call under the gate. A separate login.ps1 wake can remove the
        # receipt while the viewer is idle.
        if self.worker is None:
            return False
        paused = vm_pause.managed(state)
        if self.paused != paused:
            self.paused = paused
            self.refresh = True
            self.announce("PAUSED" if paused else "RUNNING")
        return paused

    def consume(self, events):
        # Drop a whole batch across the boundary. In particular do not type
        # into the password field after a wake or send control data to QMP.
        was_paused = self.paused
        paused = self.check()
        requested = {"type":"tandem-wake"} in events
        if requested and paused:
            try:
                qmp = Channel("qmp", 3)
                with qmp.s, qmp.f:
                    vm_pause.resume(qmp, state)
                self.check()
            except (OSError, ValueError, RuntimeError):
                self.announce("WAKE_FAILED")
        return requested or paused or was_paused

    def _listen(self, port):
        import select
        request = b"TANDEM_PAUSE_1\n"
        pending = bytearray()
        try:
            with port:
                while not self.closed.is_set():
                    with self.gate:
                        self.check()
                    if not select.select([port], [], [], .25)[0]:
                        continue
                    chunk = port.recv(128)
                    if not chunk:
                        return
                    pending.extend(chunk)
                    if not request.startswith(pending):
                        return
                    if pending != request:
                        continue
                    pending.clear()
                    deadline = time.monotonic() + 4
                    with self.gate:
                        if self.check() or self.closed.is_set():
                            return
                        qmp = Channel("qmp", 3)
                        with qmp.s, qmp.f:
                            try:
                                vm_pause.pause(qmp, state, deadline=deadline)
                                # Buffered by QEMU until the signed-in guest
                                # resumes. No host command comes from the VM.
                                port.sendall(vm_pause.READY)
                            finally:
                                self.check()
        except (OSError, ValueError, RuntimeError) as exc:
            print("VM pause channel unavailable:",type(exc).__name__,file=sys.stderr,flush=True)


def _gpu_motion(events):
    """Only the exact two-axis absolute position emitted by the viewer."""
    if not isinstance(events, list) or len(events) != 2:
        return False
    for event, axis in zip(events, ("x", "y")):
        if not isinstance(event, dict) or len(event) != 2 or event.get("type") != "abs":
            return False
        data = event.get("data")
        if not isinstance(data, dict) or len(data) != 2 or data.get("axis") != axis:
            return False
        value = data.get("value")
        if type(value) is not int or not 0 <= value <= 32767:
            return False
    return True


def _gpu_groups(fd):
    # Use unbuffered stdin so a disconnect cannot strand a buffered read lock.
    # A busy monitor may leave several lines queued since the last QMP call.
    # Collapse only adjacent pure motion in this read. Never wait for more.
    pending = b""
    while data := os.read(fd, 65536):
        lines = (pending + data).split(b"\n")
        pending = lines.pop()
        motion = None
        for line in lines:
            try:
                if len(line) > 65536:
                    raise ValueError("Input batch too large")
                events = json.loads(line)
            except ValueError:
                if motion is not None:
                    yield (motion,)
                raise
            if len(lines) > 1 and _gpu_motion(events):
                motion = events
                continue
            if motion is not None:
                # Share one short monitor connection when the next input is
                # already here. Retain both QEMU synchronization points.
                if (isinstance(events, list) and 0 < len(events) <= 256 and
                        all(isinstance(e, dict) and e.get("type") in ("key", "btn", "abs", "rel")
                            for e in events)):
                    yield motion, events
                    motion = None
                    continue
                yield (motion,)
                motion = None
            yield (events,)
        if motion is not None:
            yield (motion,)
        if len(pending) > 65536:
            raise ValueError("Input batch too large")


def gpu_batches(fd):
    for group in _gpu_groups(fd):
        yield from group


def send_gpu_inputs(fd, power):
    for group in _gpu_groups(fd):
        first = group[0]
        if not isinstance(first, list) or len(first) > 256:
            break
        if not first:
            continue
        with power.gate:
            if power.consume(first):
                continue
            qmp = Channel("qmp", 3)
            with qmp.s, qmp.f:
                qmp.call("input-send-event", events=first)
                if len(group) == 2 and not power.consume(group[1]):
                    qmp.call("input-send-event", events=group[1])


def stream_gpu():
    """One attached viewer. The guest sends JPEG damage rectangles over virtio."""
    import fcntl
    import select
    import threading
    lock = (state / "viewer.lock").open("w")
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    login = is_login_edition()
    unit = "tandem-login-display.service" if login else "tandem-local-display.service"
    port = "/dev/virtio-ports/org.tandem.display.0"

    def stop():
        if login:
            execute(["/usr/bin/systemctl", "stop", unit], user=False)
        else:
            execute(["systemctl", "--user", "stop", unit])

    closed = threading.Event()
    power = PauseBridge()
    power.start()

    def input_worker():
        try:
            send_gpu_inputs(sys.stdin.fileno(), power)
        finally:
            closed.set()

    waiting = power.paused
    if waiting:
        threading.Thread(target=input_worker, daemon=True).start()
        while power.paused and not closed.wait(.1):
            pass
        if closed.is_set():
            power.close()
            return
    if login:
        # The Windows viewer may attach as early as firmware boot.
        deadline = time.monotonic() + int(os.environ.get("TANDEM_BOOT_TIMEOUT", "100"))
        while True:
            try:
                Channel("qga", 2).call("guest-ping")
                break
            except (OSError, RuntimeError):
                if time.monotonic() >= deadline:
                    raise TimeoutError("Guest agent unavailable before login")
                time.sleep(.4)
    stop()
    with socket.socket(socket.AF_UNIX) as video:
        video.connect(str(state / "video.sock"))
        if login:
            rc, _, err = execute(["/usr/bin/systemctl", "start", unit], user=False)
        else:
            rc, _, err = execute(["bash", "-ec",
                'test -w "$2"; exec systemd-run --user --collect --unit="$1" '
                '-E WAYLAND_DISPLAY="$WAYLAND_DISPLAY" -E XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" '
                '/bin/sh -c \'exec /usr/local/bin/tandem-display > "$1"\' -- "$2"', "--", unit, port])
        if rc:
            raise RuntimeError(err.decode(errors="replace"))
        if not waiting:
            threading.Thread(target=input_worker, daemon=True).start()
        first = time.monotonic() + (60 if login else 12)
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
            power.close()
            if not power.paused:
                stop()


def display():
    """Each frame uses a short QMP connection so vm.ps1 stop still works."""
    power = PauseBridge()
    power.start()
    try:
        display_frames(power)
    finally:
        power.close()


def display_frames(power):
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
            with power.gate:
                if power.consume(events):
                    sys.stdout.buffer.write(struct.pack("<I", 0))
                    sys.stdout.buffer.flush()
                    continue
                if power.refresh:
                    previous = None
                    power.refresh = False
                qmp = Channel("qmp")
                with qmp.s, qmp.f:
                    if events:
                        qmp.call("input-send-event", events=events)
                    qmp.call("screendump", filename=str(path), format="ppm")
            frame = path.read_bytes()
            data = zlib.compress(frame, 1) if frame != previous else b""
            previous = frame
            # Pause can arrive during compression. Never publish a pre-pause
            # frame as the first refreshed image.
            with power.gate:
                if power.paused or power.refresh:
                    data = b""
            sys.stdout.buffer.write(struct.pack("<I", len(data)) + data)
            sys.stdout.buffer.flush()


def cpu_sample(pid):
    # /proc stat field 2 is parenthesized and may itself contain spaces or ')'.
    fields = Path(f"/proc/{pid}/stat").read_bytes().rsplit(b")", 1)[1].split()
    return fields[19], int(fields[11]) + int(fields[12]), time.monotonic()


def network_mode(monitor):
    """Classify the live QMP peer's launch arguments without exposing them."""
    try:
        pid, uid, _ = struct.unpack("3i", monitor.s.getsockopt(
            socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))
        if pid > 0 and uid == os.geteuid():
            argv = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
            if argv.count(b"-nic") == 1 and b"-netdev" not in argv and b"-net" not in argv:
                return {
                    b"none": "none",
                    b"user,model=virtio-net-pci,restrict=on,ipv6=off": "isolated",
                    b"user,model=virtio-net-pci,ipv6=off": "user-ipv4",
                }.get(argv[argv.index(b"-nic") + 1], "unknown")
    except (OSError, IndexError, struct.error):
        pass
    return "unknown"


def display_device(pid):
    # Report only the virtual card requested by the launcher. Hardware rendering
    # inside the guest must be verified independently by the renderer probe.
    argv = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
    for flag, value in zip(argv, argv[1:]):
        card = value.split(b",", 1)[0]
        if flag == b"-device" and card in (b"virtio-vga", b"virtio-vga-gl"):
            return card.decode("ascii")
    return "-"


def swap_counters():
    values = dict(line.split() for line in Path("/proc/vmstat").read_text().splitlines())
    return int(values["pswpin"]), int(values["pswpout"])


def sessions(load=False):
    """Query only known local QMP sockets. A saved overlay is not proof of a live guest."""
    base = Path.home()/".local/state"
    names = {"cpu": "", "gl-lab": "-gl", "dev-cpu": "-dev", "gpu": "-gpu",
             "inbox": "-inbox", "rename": "-rename", "preview": "-preview", "demo": "-demo",
             "login": "-login", "login-gpu": "-login-gpu"}
    for folder in sorted(base.glob("tandem-vm-login*")):
        match = LOGIN_STATE.fullmatch(folder.name)
        if match and match[2] and not folder.is_symlink() and folder.is_dir():
            names[f"{match[1]}@{match[2]}"] = folder.name.removeprefix("tandem-vm")
    width = max(map(len, names))
    extra = f'{"CPU %":>7}  {"Display":13}  ' if load else ""
    print(f'{"Edition":{width}} {"QEMU":15} {"KVM":4} {"RSS MiB":>8}  {extra}Session')
    rows = []
    for name, suffix in names.items():
        folder = base/("tandem-vm"+suffix)
        if not folder.is_dir() or folder.is_symlink():
            continue
        endpoint = folder/"qmp.sock"
        status = "unavailable" if endpoint.is_socket() else "no socket"
        kvm = memory = card = "-"
        peer = None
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
                        if load:
                            peer = pid, cpu_sample(pid)
                            card = display_device(pid)
                finally:
                    monitor.f.close()
                    monitor.s.close()
        except (OSError, RuntimeError, KeyError, ValueError, IndexError, AssertionError):
            pass
        rows.append((name, status, kvm, memory, session, peer, card))
    if load:
        before = swap_counters()
        started = time.monotonic()
        time.sleep(1)
        after = swap_counters()
        elapsed = time.monotonic() - started
    for name, status, kvm, memory, session, peer, card in rows:
        usage = "-"
        if peer:
            pid, (start, ticks, when) = peer
            try:
                stamp, new_ticks, now = cpu_sample(pid)
                if stamp == start and new_ticks >= ticks and now > when:
                    percent = 100 * (new_ticks-ticks) / (os.sysconf("SC_CLK_TCK") * (now-when))
                    usage = f"{percent:.1f}"
            except (OSError, ValueError, IndexError):
                pass  # Exited or replaced while sampling.
        extra = f"{usage:>7}  {card:13}  " if load else ""
        print(f"{name:{width}} {status:15} {kvm:4} {memory:>8}  {extra}{session}")
    if load:
        info = {key: int(value.split()[0]) for key, value in
                (line.split(":", 1) for line in Path("/proc/meminfo").read_text().splitlines())}
        used = (info["SwapTotal"] - info["SwapFree"])/1024
        incoming, outgoing = [(b-a)*os.sysconf("SC_PAGE_SIZE")/1024/elapsed for a, b in zip(before, after)]
        print(f'WSL available {info["MemAvailable"]/1024:.0f} MiB | swap used {used:.0f} MiB | '
              f'swap in/out {incoming:.0f}/{outgoing:.0f} KiB/s')
        print("QEMU CPU 100% = one logical core. Display is the configured virtual device.")


def main():
    if action == "install-candidate":
        if len(args) != 2:
            sys.exit("Expected an absolute .deb path and SHA-256 digest")
        return install_candidate(*args)
    if action == "verify-desktop":
        if args:
            sys.exit("Unexpected arguments for verify-desktop")
        return desktop_version()
    if action in ("sessions", "load"):
        return sessions(load=action == "load")
    if action in ("gpu-display", "display"):
        import fcntl
        fd = os.open(state, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            try:
                fcntl.flock(fd, fcntl.LOCK_SH | fcntl.LOCK_NB)
            except BlockingIOError:
                sys.exit("VM state is busy")
            return stream_gpu() if action == "gpu-display" else display()
        finally:
            os.close(fd)
    if action == "upgrade" and len(args) == 1:
        upgrade(args[0])
    if action == "exec" and args:
        report(execute(args))
    if action == "logs":
        unit = "sddm.service" if is_login_edition() else "tandem-vm.service"
        extra = ["+", "_SYSTEMD_UNIT=tandem-login-display.service"] if is_login_edition() else []
        report(execute(["/usr/bin/journalctl", "-b", "--no-pager", "-n", "100",
                        "_SYSTEMD_UNIT="+unit, "+", "_UID=1000", *extra], user=False))
    if action == "check":
        check()
    if action == "login-renderer" and is_login_edition():
        report(execute(["/bin/bash", "-c", GPU_HEALTH], user=False))
    if action in ("wake", "stop") and args:
        sys.exit(f"Unexpected arguments for {action}")
    qmp = Channel("qmp")
    if action == "ping":
        qmp.call("query-status")
    elif action == "info":
        info = {key: qmp.call("query-" + key) for key in ["status", "kvm"]}
        info["network"] = network_mode(qmp)
        print(json.dumps(info))
        if args and (info["network"] not in ("none", "user-ipv4")
                     or args != ["--require-" + info["network"]]):
            sys.exit("VM network mode differs or cannot be verified. Use info or view, or stop it before reopening.")
        if not args and info["network"] == "user-ipv4":
            print("本次运行允许访问局域网和互联网。关闭查看器不会断网。", file=sys.stderr)
    elif action in ("wake", "stop"):
        try:
            resumed = wake(qmp)
        except (OSError, RuntimeError, ValueError) as exc:
            sys.exit(f"VM {action} failed: {exc}")
        if action == "wake":
            print("VM resumed." if resumed else "VM is already running. No wake request sent.")
            return
        # QMP reports running before the guest agent necessarily responds.
        # Give that agent a chance to return before using the ACPI fallback.
        if resumed:
            until = time.monotonic() + 6
            while time.monotonic() < until:
                try:
                    agent = Channel("qga", 1)
                    with agent.s, agent.f:
                        agent.call("guest-ping", _deadline=until)
                    break
                except (OSError, RuntimeError):
                    time.sleep(.2)
        try:
            rc, _, _ = execute(["/usr/bin/systemd-run", "--on-active=1s", "--no-block",
                                "/usr/bin/systemctl", "poweroff"], user=False)
        except (OSError, RuntimeError):
            rc = 1
        if rc:
            qmp.call("system_powerdown")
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
