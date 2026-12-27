"""Real local_plan sandbox and framing, deterministic JS replies, no model inference."""
from contextlib import ExitStack
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile


spec = importlib.util.spec_from_file_location("plan", Path(__file__).resolve().parents[1] / "tools/local_plan.py")
plan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plan)

# Only the entry script is replaced. Never write to the real model or packages.
FIXTURE = r"""
import fs from 'node:fs'
import os from 'node:os'
function check(ok, code) { if (!ok) process.exit(code) }
const prompt = JSON.parse(fs.readFileSync(0, 'utf8'))
if (prompt === 'fixture') {
    check(process.cwd() === '/app' && process.env.HOME === '/tmp', 10)
    check(!Object.keys(process.env).some(k => /^(DISPLAY|WAYLAND|XDG|DBUS|ACI_|TANDEM_|TEST_)/.test(k)), 11)
    check(!['/home', '/run', '/etc', '/sys', '/tmp/CANARY', '/dev/dri', HOST_MARKER].some(p=>fs.existsSync(p)), 12)
    check(Object.values(os.networkInterfaces()).flat().every(n => n.internal), 13)
    check(!fs.readdirSync('/proc/self/fd').some(fd => {
        try { return fs.readlinkSync('/proc/self/fd/'+fd).includes('CANARY') } catch { return false }
    }), 14)
    const mounts = fs.readFileSync('/proc/self/mountinfo','utf8').split('\n').map(s=>s.split(' '))
    for (const path of ['/app/intent.mjs','/app/node_modules','/model.gguf','/usr/bin/node']) {
        check(mounts.some(row=>row[4]===path && row[5].split(',').includes('ro')), 15)
    }
    check(fs.statSync('/model.gguf').size === 396705472 && fs.statSync('/app/node_modules').isDirectory(), 16)
    try { fs.closeSync(fs.openSync('/app/intent.mjs','r+')); process.exit(17) }
    catch (e) { check(['EROFS','EACCES'].includes(e.code), 18) }
    const tmp = fs.statfsSync('/tmp')
    check(tmp.bsize * tmp.blocks <= 16777216, 19)
    fs.writeFileSync('/tmp/CANARY', 'private', {flag:'wx'})
    process.stdout.write('ok')
} else if (prompt === '查看窗口') process.stdout.write('status\n')
else if (prompt === '文件和手记并排') process.stdout.write('split\n')
else if (prompt === '看看当前窗口') process.stdout.write('album\n')
else if (prompt === '把选中的照片做成相册') process.stdout.write('split\n')
else if (prompt === '查看应用') process.stdout.write('launch-shell\n')
else if (prompt === '列出窗口') process.stdout.write('status\nsplit\n')
else if (prompt === '看看窗口') process.stdout.write('x'.repeat(33))
else if (prompt === '查看布局') process.stdout.write(Buffer.from([255]))
else if (prompt === '查看窗口列表') { process.stdout.write('reject\n'); process.exitCode=3 }
else process.exit(0)
"""


def check(root):
    runtime = Path(os.environ["TANDEM_AGENT_MODEL_DIR"]).resolve(strict=True)
    node = Path(os.environ["TANDEM_AGENT_NODE"]).resolve(strict=True)
    plan.SCRIPT = root / "fixture.mjs"
    marker = root / "CANARY"
    plan.SCRIPT.write_text(FIXTURE.replace("HOST_MARKER", json.dumps(str(marker))), encoding="utf-8")
    marker.write_text("host")
    env = dict(LANG="C", HOME=str(root), WAYLAND_DISPLAY="fake", XDG_RUNTIME_DIR=str(root),
               ACI_TOKEN="test-only", DISPLAY="fake", DBUS_SESSION_BUS_ADDRESS="fake",
               TEST_CANARY="test-only", TANDEM_AGENT_MODEL_DIR=str(runtime))
    with ExitStack() as stack, marker.open() as handle:
        args, fds = plan.command(stack, runtime, node)
        os.set_inheritable(handle.fileno(), True)
        result = subprocess.run(args, pass_fds=fds, cwd="/", env=env,
                                input=json.dumps("fixture").encode(), stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=8)
        assert result.returncode == 0 and result.stdout == b"ok", f"sandbox fixture {result.returncode}"
    assert marker.read_text() == "host"
    print("PASS private tmp, no desktop/credentials/uplink or host FD, read-only mounts")

    bad = root / "invalid"
    (bad / "node_modules").mkdir(parents=True)
    (bad / plan.MODEL).write_bytes(b"wrong")
    with ExitStack() as stack:
        try:
            plan.command(stack, bad, node)
        except ValueError:
            pass
        else:
            raise AssertionError("Wrong model accepted")
    for prompt in (None, "", "  ", "查看\n窗口", "删除文件", "/tmp/path", "空"*161, " "*160+"查看窗口"):
        # A rejected request cannot access the assets, even for padded input.
        assert plan.classify(prompt, bad, node) == "reject"
    print("PASS corrupted model denied, invalid or oversized inputs refused before inference")

    def classify(prompt):
        return plan.classify(prompt, runtime, node)

    # Use valid commands to reach the JS fixture even with strict input gating.
    assert classify("查看窗口") == "status"
    assert classify("文件和手记并排") == "split"
    assert classify("看看当前窗口") == classify("把选中的照片做成相册") == "reject"
    for prompt in ("查看应用", "列出窗口", "看看窗口", "查看布局", "查看窗口列表", "现在有哪些应用"):
        try:
            result = classify(prompt)
        except (ValueError, RuntimeError):
            continue
        raise AssertionError("Invalid worker frame did not reach the decoder")
    assert classify("查看窗口") == "status"
    print("PASS enum and prompt agreement, bad task/size/encoding/exit/empty responses refused")


if __name__ == "__main__":
    if not __debug__ or os.geteuid() == 0:
        raise SystemExit("Run as a regular user without Python optimization")
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="tandem-intent-") as folder:
        check(Path(folder))
