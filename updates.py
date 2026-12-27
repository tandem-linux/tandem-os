"""Try a trusted desktop package on a private copy of a stopped VM session."""
from datetime import datetime, timezone
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import tempfile
import uuid

HERE = Path(__file__).resolve().parent
DISK = "session.qcow2"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def checked_file(path):
    require(path.is_absolute() and path.resolve(strict=True) == path and path.is_file(),
            f"Expected a regular file at its absolute, canonical path: {path}")
    return path


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def atomic(path, text):
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "w") as file:
            file.write(text)
            file.flush()
            os.fsync(file.fileno())
        os.replace(name, path)
        parent = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(parent)
        finally:
            os.close(parent)
    finally:
        Path(name).unlink(missing_ok=True)


def stopped(state):
    for name in ("qemu.pid", "qmp.sock", "qga.sock", "video.sock", "pause.sock", "pause.json"):
        require(not os.path.lexists(state/name),
                f"VM not confirmed stopped. Save work and power off first. Found {state/name}")


def current(state):
    path = checked_file(state/"path").read_text()
    require(path.endswith("\n") and path.count("\n") == 1 and not any(c in path for c in "\r,"),
            "Invalid session marker")
    folder = Path(path[:-1])
    require(folder.is_absolute() and folder.resolve() == folder, "Invalid session path")
    return folder


def image_info(path):
    info = json.loads(subprocess.check_output(
        ["qemu-img", "info", "--output=json", "-f", "qcow2", checked_file(path)]))
    data = info["format-specific"]["data"]
    require(info["format"] == "qcow2" and not info.get("dirty-flag") and
            not data.get("corrupt") and not data.get("data-file") and not info.get("snapshots"),
            f"Expected a clean, ordinary QCOW2 image: {path}")
    return info


def inspect_disk(folder):
    disk = folder/DISK
    info = image_info(disk)
    require(info.get("backing-filename-format") == "qcow2" and disk.stat().st_nlink == 1,
            "Expected a single session overlay with a QCOW2 backing file")
    base = checked_file(Path(info["backing-filename"]))
    require(base.name == "tandem.qcow2" and "backing-filename" not in image_info(base),
            "Session must depend directly on a standalone Tandem base image")
    subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", disk], check=True)
    return base, disk.stat().st_ino


def load_history(state, active):
    """The atomically replaced path is the commit point, even after a host crash."""
    path = state/"upgrades.json"
    if not os.path.lexists(path):
        return [], None
    data = json.loads(checked_file(path).read_text())
    require(data["format"] == 1 and isinstance(data["pairs"], list), "Invalid upgrade history")
    pairs = data["pairs"]
    # A prepared record only takes effect if the pointer reached its new disk.
    pending = data.get("pending")
    if pending and pending["after"]["path"] == str(active):
        pairs.append(pending)
        pending = None
    return pairs, pending


def save_history(state, pairs, pending=None):
    data = dict(format=1, pairs=pairs, pending=pending)
    atomic(state/"upgrades.json", json.dumps(data, indent=2, ensure_ascii=False)+"\n")


def match(pairs, active, number=None):
    for index in reversed(range(len(pairs))):
        pair = pairs[index]
        if number is not None and number != index+1:
            continue
        for key in ("before", "after"):
            if pair[key]["path"] == str(active):
                return pair, key
    return None, None


def verify_side(pair, key, folder, base, inode):
    side = pair[key]
    require(folder == Path(side["path"]) and inode == side["inode"] and
            str(base) == pair["base"], "Disk or backing image has been replaced")


def switch(state, source, destination):
    stopped(state)
    require(current(state) == source, "Active session changed")
    atomic(state/"path", str(destination)+"\n")


def select(state, active, pairs, pair, other):
    target = Path(pair[other]["path"])
    old = Path(pair["before"]["path"])
    new = Path(pair["after"]["path"])
    require(old != new and old.parent == new.parent, "Invalid rollback target")
    # The previous release must remain reachable even when the current
    # overlay is damaged. Only the selected side needs to be bootable.
    base, inode = inspect_disk(target)
    verify_side(pair, other, target, base, inode)
    require(sha256(base) == pair["base_sha256"], "Base image changed")
    # Finalize any interrupted history write before pointing back to the old side.
    save_history(state, pairs)
    switch(state, active, target)
    print(f"Selected {target} ({pair[other]['version']} at trial). Resume to boot.")
    print(f"Other session retained at {active}. Files are not merged.")


class Trial:
    def __init__(self, folder, base):
        self.state = Path(tempfile.mkdtemp(prefix="td-update-", dir="/tmp"))
        self.env = dict(os.environ, TANDEM_VM_STATE_DIR=str(self.state), TANDEM_IMAGE=str(base))
        print(f"Private trial state: {self.state}\nPrivate trial disk: {folder}", flush=True)
        atomic(self.state/"path", str(folder)+"\n")

    def run(self, *args, raw=False, read=False):
        cmd = ([sys.executable, "-IB", "vm.py", self.state] if raw else ["bash", "vm.sh"])
        result = subprocess.run([*cmd, *args], env=self.env, cwd=HERE, check=True,
                                stdout=subprocess.PIPE if read else None, text=True)
        if read:
            lines = result.stdout.splitlines()
            require(len(lines) == 1 and lines[0].strip(), f"Missing or invalid result from {args[0]}")
            return lines[0]

    def boot(self):
        self.run("resume-headless")
        self.run("check")
        return str(uuid.UUID(self.run("exec", "cat", "/proc/sys/kernel/random/boot_id", read=True)))

    def stop(self):
        self.run("stop")
        stopped(self.state)

    def test(self, package, digest):
        flag = self.state/"candidate-only"
        try:
            before = self.boot()
            old = self.run("verify-desktop", read=True)
            print(f"Original version: {old}. Boot: {before}", flush=True)
            atomic(flag, digest+"\n")
            try:
                new = self.run("install-candidate", package, digest, raw=True, read=True)
            finally:
                flag.unlink(missing_ok=True)
            require(old != new, "Package version did not change")
            self.run("check")
            print(f"Installed {new}. Checking a cold boot.", flush=True)
            self.stop()
            after = self.boot()
            require(after != before, "No new boot ID")
            require(self.run("verify-desktop", read=True) == new, "Wrong package after cold boot")
            print(f"Verified {new}. Boot: {after}", flush=True)
            return old, new, before, after
        finally:
            # A failed or interrupted installation may leave only the private
            # test guest running. Never signal a PID or unconditionally unlink sockets.
            try:
                self.stop()
            except Exception as exc:
                raise RuntimeError(f"Check private trial at {self.state}. Shutdown failed: {exc}") from exc
            (self.state/"path").unlink()
            self.state.rmdir()


def stage(state, source, pairs, package, expected):
    require(expected and re.fullmatch("[0-9a-f]{64}", expected), "Expected a SHA-256 digest")
    require(checked_file(package).suffix == ".deb" and sha256(package) == expected,
            "Package SHA-256 mismatch or unexpected extension. No VM started.")
    base, inode = inspect_disk(source)
    # Once staging starts, "open" must resume this session, even if the
    # very first trial is interrupted before there is any successful pair.
    if not os.path.lexists(state/"upgrades.json"):
        save_history(state, pairs)
    original = sha256(source/DISK)
    base_hash = sha256(base)
    pair, key = match(pairs, source)
    if pair:
        verify_side(pair, key, source, base, inode)
        require(base_hash == pair["base_sha256"], "Base image changed")
    target = Path(tempfile.mkdtemp(prefix="upgrade-", dir=source.parent))
    # Copy only this overlay. Its absolute backing path still denotes the
    # immutable factory image. Neither writable session depends on the other.
    subprocess.run(["cp", "--reflink=auto", "--sparse=always", "--",
                    source/DISK, target/DISK], check=True)
    require(sha256(target/DISK) == original, "Incomplete copy")
    candidate_base, new_inode = inspect_disk(target)
    require(candidate_base == base and new_inode != inode, "Trial disk is not independent")
    old, new, first, second = Trial(target, base).test(package, expected)
    require(inspect_disk(target) == (base, new_inode) and inspect_disk(source) == (base, inode),
            "Session disk changed during trial")
    require(sha256(source/DISK) == original and sha256(base) == base_hash,
            "Original session or factory image changed during trial")
    record = dict(time=datetime.now(timezone.utc).isoformat(), base=str(base),
                  base_sha256=base_hash, package_sha256=expected,
                  before=dict(path=str(source), inode=inode, version=old, boot_id=first),
                  after=dict(path=str(target), inode=new_inode, version=new, boot_id=second))
    save_history(state, pairs, record)
    switch(state, source, target)
    print(f"Selected verified {new} at {target}. Resume to boot.", flush=True)
    print(f"Rollback available to {old} at {source}.", flush=True)
    save_history(state, pairs+[record])


@contextmanager
def locked(state, command):
    # open-mode is queried from within the launcher's existing exclusive lock.
    if command == "open-mode":
        yield
        return
    handle = os.open(state, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        try:
            mode = fcntl.LOCK_SH if command == "history" else fcntl.LOCK_EX
            fcntl.flock(handle, mode | fcntl.LOCK_NB)
        except BlockingIOError:
            raise ValueError("Session busy. Close the viewer and wait for other commands.") from None
        yield
    finally:
        os.close(handle)


def dispatch(state, command, args):
    if command in ("stage-upgrade", "rollback", "select-upgrade"):
        stopped(state)
    active = current(state)
    pairs, pending = load_history(state, active)
    if command == "history" and not args:
        print(json.dumps(dict(active=str(active), pairs=pairs, uncommitted=pending),
                         indent=2, ensure_ascii=False))
    elif command == "open-mode" and not args:
        pair, key = match(pairs, active)
        if pending and str(active) == pending["before"]["path"]:
            pair, key = pending, "before"
        if pair:
            base, inode = inspect_disk(active)
            verify_side(pair, key, active, base, inode)
            require(sha256(base) == pair["base_sha256"], "Base image changed")
        print("resume" if (state/"upgrades.json").is_file() else "fresh")
    elif command == "stage-upgrade" and len(args) == 2:
        stage(state, active, pairs, Path(args[0]), args[1].lower())
    elif command == "rollback" and len(args) <= 1:
        pair, key = match(pairs, active, int(args[0]) if args else None)
        require(pair, "No matching upgrade for this session. Check history.")
        select(state, active, pairs, pair, "before" if key == "after" else "after")
    elif command == "select-upgrade" and len(args) == 2:
        number, side = int(args[0]), args[1]
        require(1 <= number <= len(pairs) and side in ("before", "after"),
                "Choose an existing upgrade number and before or after")
        select(state, active, pairs, pairs[number-1], side)
    else:
        raise ValueError("Expected stage-upgrade ABSOLUTE.deb SHA256, rollback [number], "
                         "select-upgrade NUMBER before|after or history")


def main(state, command, *args):
    require(state.is_absolute() and state.resolve(strict=True) == state and state.is_dir() and
            state.stat().st_uid == os.geteuid() and not stat.S_IMODE(state.stat().st_mode) & 0o077,
            "Expected a private local VM state directory")
    with locked(state, command):
        dispatch(state, command, args)


def interrupted(*_):
    raise KeyboardInterrupt


if __name__ == "__main__":
    os.umask(0o077)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main(Path(sys.argv[1]), *sys.argv[2:])
    except KeyboardInterrupt:
        sys.exit("Interrupted. Check history and the private trial state before retrying.")
    except (OSError, subprocess.CalledProcessError, RuntimeError, ValueError, KeyError, TypeError) as exc:
        sys.exit(f"VM update: {exc}")
