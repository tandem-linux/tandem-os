"""Offline synthetic SDDM sessions. No privileges, hypervisor or real QMP socket."""
from contextlib import redirect_stderr, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
BUILD = "debian13-20261227-232001-ABCdef"
ONLINE = "user,model=virtio-net-pci,ipv6=off"
ISOLATED = "user,model=virtio-net-pci,restrict=on,ipv6=off"


def check_info():
    with patch.object(sys, "argv", ["vm.py", "/unused", "info"]):
        main = runpy.run_path(str(ROOT / "vm.py"))["main"]

    def report(argv, expected, *, require=None, denied=False, owner=True):
        channel = Mock()
        channel.s.getsockopt.return_value = struct.pack("3i", 123, os.getuid() if owner else 0, 0)
        channel.call.return_value = {}
        out, err = io.StringIO(), io.StringIO()
        config = {"Channel": lambda name: channel, "args": ["--require-" + require] if require else []}
        with patch.dict(main.__globals__, config), redirect_stdout(out), redirect_stderr(err), \
                patch.object(Path, "read_bytes", return_value=b"\0".join(a.encode() for a in argv)) as read:
            try:
                main()
            except SystemExit as exc:
                assert denied and exc.code
            else:
                assert not denied
            assert read.call_count == int(owner)
        assert json.loads(out.getvalue()) == {"status": {}, "kvm": {}, "network": expected}
        if not require and expected == "user-ipv4":
            assert "局域网" in err.getvalue() and "互联网" in err.getvalue()

    report(["-nic", "none"], "none", require="none")
    report(["-nic", ONLINE], "user-ipv4", require="user-ipv4")
    report(["-nic", ONLINE], "user-ipv4")
    report(["-nic", ONLINE], "user-ipv4", require="none", denied=True)
    report(["-nic", ISOLATED], "isolated")
    report(["-nic", "none"], "unknown", require="none", denied=True, owner=False)
    report([], "unknown", require="unknown", denied=True)
    for extra in [[], ["-nic"], ["-nic", "other"], ["-nic", "none", "-nic", ONLINE],
                  ["-nic", "none", "-netdev", "user"], ["-nic", ONLINE + ",hostfwd=unused"]]:
        report(extra, "unknown", require="none", denied=True)


def test_launch(home):
    media = home / "images"
    records = home / "records"
    records.mkdir(mode=0o700)
    image = media / BUILD
    image.mkdir(parents=True)
    base = image / "tandem.qcow2"
    base.write_bytes(b"synthetic image")
    digest = hashlib.sha256(base.read_bytes()).hexdigest() + "  tandem.qcow2\n"
    (image / "SHA256SUMS").write_text(digest + "0"*64 + "  tandem-desktop-vm.deb\n")
    for filename in ("login.sha256", "login-gpu.sha256"):
        (image / filename).write_text("fixture")
    for suffix, content in [(".unlock", "unused"), (".sha256", digest)]:
        record = records / (BUILD + suffix)
        record.write_text(content)
        record.chmod(0o600)

    def script(name, edits):
        text = (ROOT / name).read_text()
        for old, new in edits:
            assert old in text, (name, old)
            text = text.replace(old, new)
        (home / name).write_text(text)

    # Exercise argument forwarding through all three scripts. Substitute
    # account access, privilege changes, hardware and every external VM tool.
    mount = ("/mnt/h/tandem-linux/vm-login", str(media))
    script("login.sh", [
        ("$EUID == 0", "$EUID == $UID"), ('home=$(getent passwd "$uid" | cut -d: -f6)', 'home=$PWD'),
        ("/var/tmp/tandem-login-build", str(records)), mount, ("mountpoint -q /mnt/h", "true"),
        ("/run/tandem-vm-", str(home) + "/lock-"), ("-S $state/qmp.sock", "-f $state/qmp.sock"),
        ("== 0:700", "== $uid:700"), ("== 0:600", "== $uid:600"),
        ('setpriv --reuid "$uid" --regid "$(id -g "$uid")" --clear-groups --no-new-privs', 'env'),
        ('"qemu-img"', '"fake-img"'),
    ])
    script("launch.sh", [
        ('IFS=: read -r login _ _ gid _ home _ < <(getent passwd "$uid")', 'login=test; gid=1; home=$PWD'),
        ("$EUID == 0", "$EUID == $UID"), ("/dev/kvm", str(home / "kvm")),
        ('exec setpriv --reuid "$uid" --regid "$gid" --groups "$groups" --no-new-privs', 'exec'),
    ])
    script("vm.sh", [
        mount, ("/mnt/wslg/PulseServer", str(home / "pulse")), ("/dev/kvm", str(home / "kvm")),
        ("qemu-system-x86_64", "fake-boot"), ("qemu-img", "fake-img"),
        ('python3 vm.py "$state" "$@"', 'echo "ctl $*"'),
    ])
    (home / "kvm").touch()
    (home / "fake-img").write_text('''#!/usr/bin/python3 -IB
import json, sys
from pathlib import Path
disk = Path(sys.argv[-1])
if sys.argv[1] == "create":
    disk.write_text(sys.argv[sys.argv.index("-b")+1])
else:
    print(json.dumps({"backing-filename":disk.read_text(), "backing-filename-format":"qcow2"}))
''')
    (home / "fake-boot").write_text('''#!/usr/bin/python3 -IB
import json,sys
print(json.dumps(sys.argv[1:]))
''')
    for tool in ("fake-boot", "fake-img"):
        (home / tool).chmod(0o700)

    for gpu in (False, True):
        mode = ["gpu"] if gpu else []
        state = home / ".local/state" / ("tandem-vm-login-" + ("gpu-" if gpu else "") + BUILD)
        env = dict(PATH=str(home)+":/usr/bin:/bin", HOME=str(home), TANDEM_DEV_UID=str(os.getuid()),
                   TANDEM_VM_NETWORK="user", login_online="1", TANDEM_VM_GPU=str(int(not gpu)),
                   TANDEM_VM_STATE_DIR="/unused", TANDEM_IMAGE="/unused", TANDEM_VM_LOGIN="auto")

        def run(action, *, network=None, build=BUILD, output=None):
            selector = ["build", build] if build else []
            result = subprocess.run(["bash", "login.sh", *mode, *selector, action],
                                    cwd=home, env=env, capture_output=True, text=True, timeout=6)
            if network:
                assert result.returncode == 0, result
                rows = result.stdout.splitlines()
                argv = json.loads(rows[0])
                assert argv.count("-nic") == 1 and argv[argv.index("-nic")+1] == network
                assert "-netdev" not in argv and "-net" not in argv and "hostfwd" not in rows[0]
                assert rows[-1] == "ctl info --require-" + ("user-ipv4" if network == ONLINE else "none")
                assert ("局域网" in result.stderr and "互联网" in result.stderr) == (network == ONLINE)
            elif output:
                assert result.returncode == 0 and result.stdout.strip() == output, result
            else:
                assert result.returncode and not result.stdout, result

        run("open-online", build="")
        run("open-online", build=BUILD[:-1] + "X")
        run("open", network="none")
        (state / "path").unlink()
        run("open-online", network=ONLINE)
        layer = Path((state / "path").read_text().strip())
        assert layer.parent == image
        run("open", network="none")
        run("open-online", network=ONLINE)
        assert (state / "path").read_text().strip() == str(layer)
        (state / "qmp.sock").touch()
        run("open-online")
        run("open", output="ctl info --require-none")
        run("view", output="ctl info")
        (state / "qmp.sock").unlink()
        (state / "qemu.pid").touch()
        run("open-online")
        (state / "qemu.pid").unlink()
        (layer / "session.qcow2").write_text("/wrong")
        run("open-online")
        (state / "path").write_text(str(media / "different" / layer.name))
        run("open-online")


if __name__ == "__main__":
    if os.getuid() == 0:
        raise SystemExit("Run this test without privileges.")
    check_info()
    with tempfile.TemporaryDirectory(dir="/tmp") as folder:
        test_launch(Path(folder))
    print("PASS explicit SDDM user IPv4, offline defaults, live peer mode and rejected mismatches")
