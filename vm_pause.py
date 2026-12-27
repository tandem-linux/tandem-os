"""Host-side, per-session QMP pause. Never expose the monitor to the guest."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import socket
import stat
import struct
import tempfile
import time

READY = b"TANDEM_READY_1\n"


@contextmanager
def _detached_reply(qmp, state, deadline):
    """Hold the viewer slot across cont if its serial connection went away."""
    import fcntl
    path = state / "pause.sock"
    try:
        meta = path.lstat()
    except FileNotFoundError:
        # A monitor used without the guest serial channel.
        yield
        return
    if not stat.S_ISSOCK(meta.st_mode) or meta.st_uid != os.geteuid():
        raise RuntimeError("Unexpected VM pause port")
    fd = os.open(state / "viewer.lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    with os.fdopen(fd, "r+b") as lock:
        meta = os.fstat(fd)
        if not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.geteuid() or meta.st_nlink != 1:
            raise RuntimeError("Invalid viewer lock")
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            # A connected viewer has already queued READY for this pause.
            yield
            return
        with socket.socket(socket.AF_UNIX) as port:
            port.settimeout(max(0, min(2, deadline - time.monotonic())))
            port.connect(str(path))
            def peer(sock):
                return sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
            if peer(port) != peer(qmp.s):
                raise RuntimeError("VM pause port and monitor have different owners")
            port.sendall(READY)
            yield
            # QEMU drops undelivered bytes on disconnect. Give the guest
            # time to read the reply and close its end of the virtio port.
            end = min(deadline, time.monotonic() + 1)
            while time.monotonic() < end:
                channels = qmp.call("query-chardev", _deadline=deadline)
                if not any(row.get("label") == "tpause" and row.get("frontend-open")
                           for row in channels):
                    break
                time.sleep(.05)


def managed(state):
    """Cheap input gate only. Even an unreadable marker must block input."""
    try:
        (state / "pause.json").lstat()
    except FileNotFoundError:
        return False
    except OSError:
        pass
    return True


@contextmanager
def _private(path, receipt=False):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as file:
        meta = os.fstat(fd)
        if (not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.geteuid() or
                meta.st_nlink != 1 or meta.st_mode & 0o022 or
                (receipt and stat.S_IMODE(meta.st_mode) != 0o600)):
            raise RuntimeError("Invalid private VM file: " + path.name)
        yield file


@contextmanager
def _locked(state):
    import fcntl
    meta = state.lstat()
    if (state.resolve(strict=True) != state or not stat.S_ISDIR(meta.st_mode)
            or meta.st_uid != os.geteuid() or stat.S_IMODE(meta.st_mode) != 0o700):
        raise RuntimeError("Expected a private VM state directory")
    with _private(state / "path") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError("VM pause or resume already in progress") from None
        folder = handle.read(4097)
        if len(folder) > 4096 or not folder.endswith(b"\n") or folder.count(b"\n") != 1:
            raise RuntimeError("Invalid VM session path")
        disk = Path(os.fsdecode(folder[:-1])) / "session.qcow2"
        if not disk.is_absolute() or disk.resolve(strict=True) != disk:
            raise RuntimeError("Invalid VM write layer path")
        yield handle, disk


def _identity(qmp, state, disk, deadline):
    pid, uid, _ = struct.unpack("3i", qmp.s.getsockopt(
        socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i")))
    if pid <= 0 or uid != os.geteuid():
        raise RuntimeError("Unexpected VM monitor owner")
    # Parenthesized comm can itself contain spaces and ')'. Field 22 is
    # the process start time in ticks since this Linux boot.
    fields = Path(f"/proc/{pid}/stat").read_bytes().rsplit(b")", 1)[-1].split()
    if len(fields) < 20 or not fields[19].isdigit():
        raise RuntimeError("Cannot identify the VM monitor process")
    blocks = qmp.call("query-block", _deadline=deadline)
    if not isinstance(blocks, list) or not all(isinstance(row, dict) for row in blocks):
        raise RuntimeError("Invalid VM block device report")
    drives = [row["inserted"] for row in blocks if isinstance(row.get("inserted"), dict)
              and row["inserted"].get("file") == str(disk)]
    if len(drives) != 1 or drives[0].get("drv") != "qcow2" or drives[0].get("ro") is not False:
        raise RuntimeError("VM monitor does not own the selected write layer")
    layer = disk.lstat()
    if not stat.S_ISREG(layer.st_mode):
        raise RuntimeError("Invalid VM write layer")
    return dict(version=1, pid=pid, start=int(fields[19]), state=str(state),
                boot=Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                overlay=str(disk), dev=layer.st_dev, ino=layer.st_ino)


def _sync(state):
    directory = os.open(state, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)


def _publish(state, payload):
    # Publish a complete receipt before stop, without replacing a stale one.
    # If the reply is lost a fresh controller can still identify this VM.
    with tempfile.NamedTemporaryFile(dir=state, prefix=".pause-") as temp:
        temp.write(payload)
        temp.flush()
        os.fsync(temp.fileno())
        os.link(temp.name, state / "pause.json")
    _sync(state)


def _verify(state, handle, disk, identity, payload):
    marker = state / "pause.json"
    with _private(marker, receipt=True) as file:
        # Exact canonical bytes also reject duplicate keys, wrong types and
        # unrecognized versions. Do not try to repair another VM's receipt.
        layer = disk.lstat()
        if (file.read(len(payload)+1) != payload or
                not os.path.samestat(marker.lstat(), os.fstat(file.fileno())) or
                not os.path.samestat((state / "path").lstat(), os.fstat(handle.fileno())) or
                os.pread(handle.fileno(), 4097, 0) != os.fsencode(disk.parent) + b"\n" or
                (layer.st_dev, layer.st_ino) != (identity["dev"], identity["ino"])):
            raise RuntimeError("Pause receipt does not match this VM and write layer")


def _status(qmp, deadline):
    if time.monotonic() >= deadline:
        raise TimeoutError("Timed out checking the VM pause state")
    result = qmp.call("query-status", _deadline=deadline)
    return result.get("status") if isinstance(result, dict) else None


def _transition(qmp, command, before, after, deadline):
    qmp.call(command, _deadline=deadline)
    while True:
        status = _status(qmp, deadline)
        if status == after:
            return
        if status != before:
            raise RuntimeError(f"Unexpected state during VM {command}: {status}")
        time.sleep(min(.1, max(0, deadline-time.monotonic())))


def pause(qmp, state, *, deadline=None):
    """Pause a running guest, once the caller has verified the guest lock."""
    if deadline is None:
        deadline = time.monotonic() + 4
    with _locked(state) as (handle, disk):
        if managed(state):
            raise RuntimeError("VM already has a pause receipt")
        identity = _identity(qmp, state, disk, deadline)
        if _status(qmp, deadline) != "running":
            raise RuntimeError("Only a running VM can be paused")
        payload = (json.dumps(identity, sort_keys=True)+"\n").encode()
        _publish(state, payload)
        _verify(state, handle, disk, identity, payload)
        if time.monotonic() >= deadline:
            (state / "pause.json").unlink()
            _sync(state)
            raise TimeoutError("Guest pause request expired before stop")
        _transition(qmp, "stop", "running", "paused", deadline)


def resume(qmp, state, timeout=10):
    """Continue only our own pause. Keep the receipt until running is confirmed."""
    deadline = time.monotonic() + timeout
    with _locked(state) as (handle, disk):
        if not managed(state):
            if _status(qmp, deadline) == "running":
                return False
            raise RuntimeError("No matching VM pause receipt")
        identity = _identity(qmp, state, disk, deadline)
        payload = (json.dumps(identity, sort_keys=True)+"\n").encode()
        status = _status(qmp, deadline)
        _verify(state, handle, disk, identity, payload)
        if status == "paused":
            with _detached_reply(qmp, state, deadline):
                _transition(qmp, "cont", "paused", "running", deadline)
            _verify(state, handle, disk, identity, payload)
        elif status != "running":
            raise RuntimeError(f"Cannot resume VM in state {status}")
        (state / "pause.json").unlink()
        _sync(state)
        return status == "paused"
