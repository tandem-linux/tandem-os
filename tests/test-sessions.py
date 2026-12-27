"""Exercise read-only session and load reports with temporary sockets, never a real guest."""
import json
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import threading


def report(home, action):
    vm = Path(__file__).resolve().parents[1]/"vm.py"
    raw = subprocess.check_output([sys.executable, "-IB", vm, "-", action],
                                  text=True, env={"HOME": str(home)}, cwd=home, timeout=7)
    header, *lines = [line for line in raw.splitlines() if line.strip()]
    expected = "Edition QEMU KVM RSS MiB"
    if action == "load":
        expected += " CPU % Display"
        *lines, summary, note = lines
        assert re.fullmatch(r"WSL available \d+ MiB \| swap used \d+ MiB \| "
                            r"swap in/out \d+/\d+ KiB/s", summary), summary
        assert note.startswith("QEMU CPU 100% = one logical core."), note
    assert header.split() == (expected + " Session").split(), header
    rows = {row.split()[0]: row.split()[1:] for row in lines}
    assert len(rows) == len(lines), raw
    return rows


def snapshot(markers):
    return [(p.stat().st_ino, p.stat().st_mtime_ns, p.read_bytes()) for p in markers]


def serve(sock, requests):
    conn, _ = sock.accept()
    with conn, conn.makefile("rwb", buffering=0) as pipe:
        pipe.write(b'{"QMP":{}}\n')
        for line in pipe:
            msg = json.loads(line)
            cmd = msg["execute"]
            requests.append(cmd)
            values = {"qmp_capabilities": {}, "query-status": {"status": "running"},
                      "query-kvm": {"enabled": True}}
            pipe.write(json.dumps({"return": values[cmd], "id": msg["id"]}).encode()+b"\n")


with tempfile.TemporaryDirectory(prefix="td-vms-") as tmp:
    home = Path(tmp)
    root = home/".local/state"
    actions = ("sessions", "load")
    for action in actions:
        assert not report(home, action) and not root.exists()
    dev = root/"tandem-vm-gpu"
    live = root/"tandem-vm-preview"
    gone = root/"tandem-vm-rename"
    demo = root/"tandem-vm-demo"
    login = root/"tandem-vm-login"
    accelerated = root/"tandem-vm-login-gpu"
    image = "debian13-20261227-232001-hvGilc"
    builds = {edition+"@"+image: root/("tandem-vm-"+edition+"-"+image)
              for edition in ("login", "login-gpu")}
    directories = (dev, live, gone, demo, login, accelerated, *builds.values())
    for directory in directories:
        directory.mkdir(parents=True)
        (directory/"path").write_text("/synthetic/run-abc\n")
    (root/"tandem-vm-inbox").symlink_to(dev)
    (root/("tandem-vm-login-"+image.lower())).symlink_to(dev)
    for malformed in (image+"-backup", image[:-1], "debian13-latest", image[:-1]+"!"):
        (root/("tandem-vm-login-gpu-"+malformed)).mkdir()
    with socket.socket(socket.AF_UNIX) as stale:
        stale.bind(str(gone/"qmp.sock"))
    (demo/"path").write_text("/synthetic/run-demo\n")
    (login/"path").write_text("/synthetic/run-login\n")
    (accelerated/"path").write_text("/synthetic/run-login-gpu\n")
    markers = [d/"path" for d in directories]
    originals = snapshot(markers)
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(live/"qmp.sock"))
        listener.listen(1)
        for action in actions:
            requests = []
            thread = threading.Thread(target=serve, args=(listener, requests), daemon=True)
            thread.start()
            rows = report(home, action)
            thread.join(2)
            assert not thread.is_alive()
            assert requests == ["qmp_capabilities", "query-status", "query-kvm"], requests
            assert set(rows) == {"gpu", "preview", "rename", "demo", "login", "login-gpu", *builds}, rows
            missing = ["-", "-"] if action == "load" else []
            for edition in builds:
                assert rows[edition] == ["no", "socket", "-", "-", *missing, "run-abc"], rows
            assert rows["gpu"] == ["no", "socket", "-", "-", *missing, "run-abc"], rows
            assert rows["demo"] == ["no", "socket", "-", "-", *missing, "run-demo"], rows
            for edition in ("login", "login-gpu"):
                assert rows[edition] == ["no", "socket", "-", "-", *missing, "run-"+edition], rows
            assert rows["rename"] == ["unavailable", "-", "-", *missing, "run-abc"], rows
            status, kvm, rss, *extra, session = rows["preview"]
            assert (status, kvm, session) == ("running", "yes", "run-abc") and int(rss) > 0
            if action == "load":
                cpu, display = extra
                # A multi-threaded process can use more than one core.
                assert re.fullmatch(r"[0-9]+\.[0-9]", cpu) and display == "-", rows
            else:
                assert not extra, rows
            assert snapshot(markers) == originals
    print("PASS read-only sessions and load, local QMP queries, RSS, CPU, display, "
          "WSL memory and swap, missing and stale sockets")
