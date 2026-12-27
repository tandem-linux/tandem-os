"""Run as a normal Linux user. Only empty temporary qcow2 files and a mock launcher."""
import hashlib
import os
from pathlib import Path
import socket
import subprocess
import tempfile


build = "debian13-20261227-232001-hvGilc"
other = build[:-1] + "X"
uid = str(os.getuid())
if uid == "0":
    raise SystemExit("Run as a non-root user.")

with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
    home = Path(tmp)
    media = home / "images"
    directory = media / build
    directory.mkdir(parents=True)
    records = home / "records"
    records.mkdir(mode=0o700)
    (records / "current").symlink_to(media / other)
    source = (Path(__file__).resolve().parents[1] / "login.sh").read_text()
    for old, new in [
        ("$EUID == 0", "$EUID == $UID"),
        ('home=$(getent passwd "$uid" | cut -d: -f6)', 'home=$PWD'),
        ("/var/tmp/tandem-login-build", str(records)), ("/mnt/h/tandem-linux/vm-login", str(media)),
        ("mountpoint -q /mnt/h", 'test -d "$TANDEM_VM_DIR"'), ("/run/tandem-vm-", tmp + "/lock-"),
        ("== 0:700", "== $uid:700"), ("== 0:600", "== $uid:600"),
        ('setpriv --reuid "$uid" --regid "$(id -g "$uid")" --clear-groups --no-new-privs', 'env'),
    ]:
        assert old in source
        source = source.replace(old, new)
    (home / "login.sh").write_text(source)
    (home / "launch.sh").write_text("""set -eu
test "$TANDEM_VM_STATE_DIR" = "$EXPECTED"
test "$TANDEM_VM_GPU" = "$GPU"
test "$TANDEM_VM_LOGIN" = sddm
if [[ $2 == start ]]; then test "$TANDEM_IMAGE" = "$BASE"; fi
echo "$2"
""")
    base = directory / "tandem.qcow2"
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", base, "64K"], check=True)
    digest = hashlib.sha256(base.read_bytes()).hexdigest() + "  tandem.qcow2\n"
    sums = directory / "SHA256SUMS"
    manifest = digest + "0" * 64 + "  tandem-desktop-vm.deb\n"
    sums.write_text(manifest)
    (directory / "login.sha256").write_text("sddm")
    record = records / (build + ".sha256")
    for gpu in (0, 1):
        mode = ["gpu"] if gpu else []
        edition = "login-gpu" if gpu else "login"
        state = home / ".local/state" / ("tandem-vm-" + edition + "-" + build)

        def run(action="open", expected=(), version=build):
            cmd = ["bash", "login.sh", *mode, "build", version, action]
            env = dict(PATH="/usr/bin:/bin", TANDEM_DEV_UID=uid, GPU=str(gpu), EXPECTED=str(state),
                       BASE=str(base), TANDEM_IMAGE="ignore", TANDEM_VM_STATE_DIR="ignore")
            p = subprocess.run(cmd, cwd=home, env=env, text=True, capture_output=True, timeout=5)
            assert (p.returncode == 0) == bool(expected) and tuple(p.stdout.splitlines()) == expected, p

        run(version="../" + build)
        run(version=other)
        if not gpu:
            run()
            record.write_text(digest)
            record.chmod(0o600)
            run()
            unlock = records / (build + ".unlock")
            unlock.write_text("unused marker")
            unlock.chmod(0o644)
            run()
            unlock.chmod(0o600)
            record.chmod(0o644)
            run()
            record.chmod(0o600)
            sums.write_text("0" * 64 + manifest[64:])
            run()
            sums.write_text(manifest)
        else:
            run()
            (directory / "login-gpu.sha256").write_text("gpu")
        run("start", ("start", "info"))
        run("open", ("start", "info"))
        state.mkdir(parents=True, mode=0o700)
        layer = directory / ("run-20261228-101010-Mockv" + str(gpu))
        layer.mkdir()
        marker = state / "path"
        marker.write_text(str(layer) + "\n")
        run()
        disk = layer / "session.qcow2"
        for backing in (directory / "wrong.qcow2", base):
            subprocess.run(["qemu-img", "create", "-q", "-u", "-f", "qcow2", "-F", "qcow2",
                            "-b", backing, disk, "64K"], check=True)
            run("open", ("resume-headless", "info") if backing == base else ())
        run("start")
        before = base.read_bytes()
        base.write_bytes(b"changed")
        run()
        base.write_bytes(before)
        with socket.socket(socket.AF_UNIX) as sock:
            sock.bind(str(state / "qmp.sock"))
            for action in ("info", "view", "open", "logs", "check", "stop"):
                run(action, ("info" if action in ("view", "open") else action,))
            marker.write_text(str(media / other / layer.name) + "\n")
            run()
            run("view")
            run("stop")
        assert not (state.parent / ("tandem-vm-" + edition)).exists()
    assert (records / "current").readlink() == media / other
print("PASS build-specific CPU/GPU launch, image integrity, independent state and overlay checks")
