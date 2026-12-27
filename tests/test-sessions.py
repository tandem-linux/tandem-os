"""Exercise the read-only session listing with temporary local sockets, never a real guest."""
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading


def report(home):
    vm = Path(__file__).resolve().parents[1]/"vm.py"
    raw = subprocess.check_output([sys.executable, "-IB", vm, "-", "sessions"],
                                  text=True, env={"HOME": str(home)}, timeout=7)
    return {row.split()[0]: row.split()[1:] for row in raw.splitlines()[1:]}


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
    assert not report(home) and not root.exists()
    dev = root/"tandem-vm-gpu"
    live = root/"tandem-vm-preview"
    gone = root/"tandem-vm-rename"
    for directory in (dev, live, gone):
        directory.mkdir(parents=True)
        (directory/"path").write_text("/synthetic/run-abc\n")
    (root/"tandem-vm-inbox").symlink_to(dev)
    with socket.socket(socket.AF_UNIX) as stale:
        stale.bind(str(gone/"qmp.sock"))
    requests = []
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(live/"qmp.sock"))
        listener.listen(1)
        thread = threading.Thread(target=serve, args=(listener, requests), daemon=True)
        thread.start()
        rows = report(home)
        thread.join(2)
        assert not thread.is_alive()
    assert requests == ["qmp_capabilities", "query-status", "query-kvm"]
    assert set(rows) == {"gpu", "preview", "rename"}
    assert rows["gpu"] == ["no", "socket", "-", "-", "run-abc"]
    assert rows["rename"] == ["unavailable", "-", "-", "run-abc"]
    assert rows["preview"][:2] == ["running", "yes"] and int(rows["preview"][2]) > 0
    assert all((d/"path").read_text() == "/synthetic/run-abc\n" for d in (dev, live, gone))
    print("PASS explicit local QMP queries, RSS, missing sockets, stale sockets and unchanged pointers")
