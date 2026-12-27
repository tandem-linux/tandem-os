"""Change only HEADLESS-2 of a private compositor launched by headless.sh."""
import importlib.util
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import time

spec = importlib.util.spec_from_file_location("audit", Path(__file__).with_name("audit.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def test_sequence(root, pid):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    if (not __debug__ or os.geteuid() == 0 or root.parent != Path("/tmp")
            or not root.name.startswith("tandem-diag.") or runtime != root / "run"
            or runtime.stat().st_uid != os.getuid() or runtime.stat().st_mode & 0o077
            or os.environ.get("WLR_BACKENDS") != "headless"
            or os.environ.get("WLR_LIBINPUT_NO_DEVICES") != "1"):
        raise RuntimeError("Run headless.sh --sequence")
    ipc, = runtime.glob("sway-ipc.*.sock")
    if ipc.is_symlink() or not ipc.is_socket():
        raise RuntimeError("Missing private IPC")
    observations = []

    def collect(secondary_scale):
        expected = {(1280, 800, 1), (1600, 1000, secondary_scale)}
        for _ in range(20):
            item = audit.capture(True)
            if item.outputs and {o[:3] for o in item.outputs} == expected:
                observations.append(item)
                if len(observations) >= 2 and observations[-2].outputs == item.outputs:
                    return
            time.sleep(.12)
        raise RuntimeError("Two stable virtual outputs not observed")

    collect(2)
    with socket.socket(socket.AF_UNIX) as control:
        control.settimeout(2)
        control.connect(str(ipc))
        peer = struct.unpack("=3i", control.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
        if peer[:2] != (pid, os.getuid()):
            raise RuntimeError("Unexpected compositor process")
        with control.makefile("rb") as reader:
            for scale in (1, 2):
                body = f"output HEADLESS-2 scale {scale}".encode("ascii")
                control.sendall(b"i3-ipc" + struct.pack("=II", len(body), 0) + body)
                magic, size, kind = struct.unpack("=6sII", reader.read(14))
                assert magic == b"i3-ipc" and kind == 0 and 0 < size < 4096
                assert json.loads(reader.read(size))[0]["success"] is True
                time.sleep(.12)
                collect(scale)
    report = audit.analyze(observations, 1, headless=True)
    seen = {key for key, value in report["checks"].items() if value == "observed"}
    assert seen == {"multiple", "changed", "restored"}
    assert not report["hardware_verified"]
    # A fresh CLI pass on a stable pair must not invent a change.
    stable = json.loads(subprocess.check_output(
        [sys.executable, "-IB", Path(__file__).with_name("audit.py"), "--headless",
         "--json", "--seconds", "2", "--interval", ".5"], timeout=9))
    assert {k for k, v in stable["checks"].items() if v == "observed"} == {"multiple"}
    print(audit.readable(report))


if __name__ == "__main__":
    test_sequence(Path(sys.argv[1]), int(sys.argv[2]))
