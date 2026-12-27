"""Test SDK import timing without a model or desktop.

Optionally compare seven pairs of real rejected asks with --baseline OLD_APP.
OLD_APP and TANDEM_DESKTOP_DIR point to directories containing tools/.
"""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns


UNSUPPORTED = "常用应用推荐"
STATUS = "看看当前窗口"
REJECT = b'{"stage": "planned", "task": "reject"}\n'
PLANNED = b'{"stage": "planned", "task": "status"}\n'
STOPPED = b'{"stage": "stopped"}\n'
BUSY = b'{"stage": "stopped", "reason": "model-busy"}\n'

# -S excludes installed packages. The import witness exits before any SDK
# code can run, including when an actual start line is sent by the test.
PLAN = """
import sys
from pathlib import Path

class ModelBusy(Exception):
    pass

class Witness:
    def find_spec(self, fullname, path, target=None):
        if fullname == 'mcp':
            Path('sdk-import').touch(exist_ok=False)
            raise SystemExit(77)

sys.meta_path.insert(0, Witness())

def classify(prompt, runtime, node):
    if prompt == 'busy':
        raise ModelBusy
    return {'常用应用推荐':'reject', '看看当前窗口':'status'}[prompt]
"""


def ask(root, host, prompt, *, fixture=False, check_only=False, reply=b""):
    cmd = [sys.executable, "-IBS" if fixture else "-IB", host, "ask",
           "--runtime", root / "no-model", "--node", root / "no-node"]
    if check_only:
        cmd.append("--check")
    env = dict(HOME=str(root), XDG_RUNTIME_DIR=str(root), LANG="C.UTF-8")
    data = (prompt + "\n").encode() + reply
    start = perf_counter_ns()
    proc = subprocess.run(cmd, cwd=root, env=env, input=data, capture_output=True, timeout=15)
    return proc, (perf_counter_ns() - start) / 1e6


def protocol(root, current):
    host = root / "tandem_host.py"
    host.write_bytes(current.read_bytes())
    (root / "local_plan.py").write_text(PLAN, encoding="utf-8")
    witness = root / "sdk-import"
    cases = [
        ("reject", UNSUPPORTED, False, b"", 0, REJECT),
        ("busy", "busy", False, b"", 75, BUSY),
        ("check", STATUS, True, b"start\n", 0, PLANNED),
        ("eof", STATUS, False, b"", 1, PLANNED + STOPPED),
        ("invalid", STATUS, False, b"stop\n", 1, PLANNED + STOPPED),
        ("start", STATUS, False, b"start\n", 77, PLANNED),
    ]
    for name, prompt, check_only, reply, code, output in cases:
        proc, _ = ask(root, host, prompt, fixture=True, check_only=check_only, reply=reply)
        if (proc.returncode != code or proc.stdout != output or witness.exists() != (name == "start")
                or (code != 1 and proc.stderr) or list(root.glob("ta-*"))):
            raise SystemExit(f"SDK import or host protocol mismatch on {name}")
    return len(cases)


def compare(root, baseline, current):
    hosts = {"baseline": baseline, "current": current}
    times = {name: [] for name in hosts}
    for pair in range(7):
        for name in (reversed(hosts) if pair % 2 else hosts):
            proc, ms = ask(root, hosts[name], UNSUPPORTED)
            if proc.returncode or proc.stdout != REJECT or proc.stderr or list(root.glob("ta-*")):
                raise SystemExit(f"Expected one clean rejection from {name} in pair {pair + 1}")
            times[name].append(round(ms, 2))
    return {"pairs": 7, "reject_ms": times,
            "median_ms": {name: median(values) for name, values in times.items()}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, metavar="OLD_APP")
    args = parser.parse_args()
    app = Path(os.environ.get("TANDEM_DESKTOP_DIR", Path(__file__).resolve().parents[1]))
    current = (app / "tools/tandem_host.py").resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        result = {"passed": protocol(Path(tmp), current)}
    if args.baseline:
        old = (args.baseline / "tools/tandem_host.py").resolve(strict=True)
        with tempfile.TemporaryDirectory() as tmp:
            result.update(compare(Path(tmp), old, current))
    print(json.dumps(result, separators=(",", ":")))
