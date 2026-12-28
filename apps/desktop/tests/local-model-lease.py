"""Cross-runtime Qwen lease. Real read-only mounts and bwrap, fixture JS only."""
from contextlib import ExitStack
import fcntl
import multiprocessing as mp
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess as sp
import sys
import tempfile
from time import monotonic
from unittest.mock import patch

TOOLS = Path(os.environ.get("TANDEM_DESKTOP_DIR",Path(__file__).resolve().parents[1])) / "tools"
sys.path.insert(0, str(TOOLS))
import local_plan as plan


FIXTURE = r"""
import fs from 'node:fs'
const model = fs.statSync('/model.gguf', {bigint:true})
const mounts = fs.readFileSync('/proc/self/mountinfo','utf8').split('\n').map(s=>s.split(' '))
if (!mounts.some(m=>m[4]==='/model.gguf' && m[5].split(',').includes('ro'))) process.exit(12)
for (const fd of fs.readdirSync('/proc/self/fd')) {
    try {
        const st = fs.fstatSync(Number(fd), {bigint:true})
        if (st.dev===model.dev && st.ino===model.ino) process.exit(13)
    } catch(e) { if(e.code!=='EBADF') throw e }
}
// A single byte from the test releases the worker. Normal classify() instead
// supplies a JSON string and closes stdin. Neither path imports a model.
if (process.argv[1] === '/app/intent.mjs') {
    const byte = Buffer.alloc(1)
    if(fs.readSync(0,byte)!==1) process.exit(14)
    if(byte[0]===34) { fs.writeSync(1,'status\n'); process.exit(0) }
    if(byte[0]!==65) process.exit(15)
}
fs.writeSync(1,'ready\n')
setTimeout(()=>process.exit(16),15000)
process.stdin.once('data',chunk=>process.exit(chunk.toString()==='x'?0:17))
"""


def contender(file, barrier, winners):
    with file.open("rb") as stream:
        barrier.wait()
        try:
            plan.lock_model(stream.fileno())
        except plan.ModelBusy:
            pass
        else:
            with winners.get_lock():
                winners.value += 1
        barrier.wait()  # The winner holds the lock until every attempt has finished.


def race(file):
    file.write_bytes(b"fixture")
    ctx = mp.get_context("fork")
    barrier, winners = ctx.Barrier(16, timeout=8), ctx.Value("i", 0)
    jobs = [ctx.Process(target=contender, args=(file, barrier, winners)) for _ in range(16)]
    try:
        for job in jobs:
            job.start()
        for job in jobs:
            job.join(12)
            assert job.exitcode == 0
        assert winners.value == 1
    finally:
        for job in jobs:
            if job.is_alive():
                job.kill()
                job.join()
    print("PASS 16 independent read-only opens, one winner, 15 busy", flush=True)


def start(root, runtime, node, studio):
    # In particular, no parent copy of the lock may mask a missing bwrap
    # --sync-fd. The Studio path uses the real exec-based Python launcher.
    env = dict(HOME=str(root), XDG_RUNTIME_DIR=str(root), LANG="C")
    with ExitStack() as stack, patch.dict(os.environ, env):
        if studio:
            cmd, fds = [sys.executable, "-IB", root/"local_wish.py", runtime, node], ()
        else:
            cmd, fds = plan.command(stack, runtime, node)
        return sp.Popen(cmd, pass_fds=fds, cwd="/", env=env,
                        stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0)


def exercise(first, other, runtime, node, studio, cancel):
    proc = start(first, runtime, node, studio)
    try:
        if not studio:
            proc.stdin.write(b"A")
        assert select.select([proc.stdout], [], [], 10)[0] and proc.stdout.readline() == b"ready\n"
        with (runtime/plan.MODEL).open("rb") as independent:
            try:
                fcntl.flock(independent, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                raise AssertionError("fixture running without an exclusive model lease")
        started = monotonic()
        with (patch.dict(os.environ, HOME=str(other), XDG_RUNTIME_DIR=str(other)),
              patch.object(plan, "SCRIPT", other/"intent.mjs"),
              patch.object(plan.sp, "Popen", side_effect=AssertionError("spawn while busy"))):
            try:
                if studio:
                    plan.classify("查看窗口", runtime, node)
                else:
                    with ExitStack() as attempt:
                        plan.command(attempt, runtime, node, studio=True)
            except plan.ModelBusy:
                pass
            else:
                raise AssertionError("second runtime did not report ModelBusy")
        assert proc.poll() is None and monotonic()-started < 3, "busy request queued"
        if not studio:
            refused = sp.run([sys.executable, "-IB", other/"local_wish.py", runtime, node],
                             env=dict(HOME=str(other), XDG_RUNTIME_DIR=str(other), LANG="C"),
                             cwd="/", stdin=sp.DEVNULL, capture_output=True, timeout=4)
            assert refused.returncode == 75 and not refused.stdout and not refused.stderr
        if cancel:
            proc.kill()
        else:
            proc.stdin.write(b"x")
        assert proc.wait(5) == (-signal.SIGKILL if cancel else 0)
        assert select.select([proc.stdout], [], [], 5)[0] and proc.stdout.read(1) == b""
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(5)
        proc.stdin.close()
        proc.stdout.close()
    with patch.dict(os.environ, HOME=str(other), XDG_RUNTIME_DIR=str(other)):
        assert plan.classify("查看窗口", runtime, node) == "status"
    print("PASS", "studio" if studio else "assistant", "cancel" if cancel else "finish",
          "busy across runtimes, no model fd in Node, manual retry", flush=True)


if __name__ == "__main__":
    if not __debug__ or os.geteuid() == 0:
        raise SystemExit("Run as a regular user without Python optimization")
    os.umask(0o077)
    runtime = Path(os.environ["TANDEM_AGENT_MODEL_DIR"]).resolve(strict=True)
    node = Path(os.environ["TANDEM_AGENT_NODE"]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="td-lease-") as folder:
        a, b = Path(folder)/"assistant", Path(folder)/"studio"
        a.mkdir()
        b.mkdir()
        race(a/"small")
        if os.environ.get("TANDEM_TEST_LAUNCHER_BUSY")=="1":
            env = dict(HOME=str(b), XDG_RUNTIME_DIR=str(b), LANG="C.UTF-8", PATH="/usr/bin:/bin",
                       TANDEM_AGENT_NODE=str(node), TANDEM_AGENT_MODEL_DIR=str(runtime),
                       TANDEM_AGENT_PYTHON=os.environ["TANDEM_AGENT_PYTHON"])
            with (runtime/plan.MODEL).open("rb") as held:
                fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
                refused = sp.run([TOOLS/"local-assistant", "--studio", "--check"], env=env,
                                 cwd="/", stdin=sp.DEVNULL, capture_output=True, timeout=12)
                assert refused.returncode == 75 and not refused.stdout
                assert refused.stderr.decode().strip()=="本机模型正在使用中，请稍后重试"
                assert not list(b.glob("ta-*"))
            print("PASS local-assistant --studio --check busy returned 75, no pairing", flush=True)
        for root in (a, b):
            for name in ("local_plan.py", "local_wish.py"):
                shutil.copyfile(TOOLS/name, root/name)
            for name in ("intent.mjs", "studio.mjs"):
                (root/name).write_text(FIXTURE)
            (root/"wish-model").mkdir()
            for name in ("frames.mjs", "planner.mjs", "compute.mjs"):
                (root/"wish-model"/name).touch()
        plan.SCRIPT = a/"intent.mjs"
        for studio, first, other in [(False,a,b), (True,b,a)]:
            for cancel in (False, True):
                exercise(first,other,runtime,node,studio,cancel)
