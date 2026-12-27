"""Local Ctrl+Shift+K submission binding on a disposable Wayland desktop.

TANDEM_LOCAL_PARENT=1 selects parent-death tests instead of model inference.
"""
from contextlib import ExitStack
import ctypes
import fcntl
import json
import os
from pathlib import Path
import select
import shutil
import signal
import socket
import struct
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

from headless_pointer import connect_pointer, private_key_events as keyboard

RUNTIME = Path(os.environ['XDG_RUNTIME_DIR'])
APP = Path(os.environ['TANDEM_DESKTOP_DIR'])
CASES = ('control', 'pair', 'plan', 'first-state', 'approval', 'tile', 'focus-return')
PARENT_CASES = ('early', 'worker')


def check(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def wait(fn, reason, timeout=8):
    deadline = monotonic() + timeout
    while monotonic() < deadline:
        result = fn()
        if result:
            return result
        sleep(.055)
    raise RuntimeError('timeout waiting for ' + reason)


def observer(root, case):
    # Run the unmodified host with the same PID and direct child relationship.
    # Parent-death mode uses the production planner with a private JS barrier
    # in place of the inference script. No inference, generated task or grant.
    if case == 'worker':
        (root / 'waiting.mjs').write_text("""
import fs from 'node:fs'
if (typeof JSON.parse(fs.readFileSync(0, 'utf8')) !== 'string') process.exit(2)
fs.writeSync(2, 'worker-ready')
Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20000)
process.exit(3)
""")
    gate = {'plan': 'planned', 'first-state': 'discovered'}.get(case)
    script = root / 'observer'
    script.write_text(f"""#!{os.environ['TANDEM_AGENT_PYTHON']} -IB
import json,os,runpy,sys,time
from pathlib import Path
root=Path(__file__).parent
if sys.argv[1:2]!=['-IB'] or not sys.argv[2].endswith('/tools/tandem_host.py') or sys.argv[3]!='ask':
    sys.exit(2)
sys.argv=sys.argv[2:]
if {case in PARENT_CASES!r}:
    with (root/'starts').open('a') as out:
        print(os.getpid(),file=out)
(root/'pid').write_text(str(os.getpid()))
if {case!r} == 'early':
    time.sleep(20)  # Interpreter running, request still buffered by the pipe.
    sys.exit(3)
if {case!r} == 'worker':
    sys.path.insert(0, str(Path(sys.argv[0]).parent))
    import local_plan
    local_plan.SCRIPT = root/'waiting.mjs'
    # Test-only stderr for a kernel-authenticated readiness datagram.
    import socket,subprocess
    class Witness:
        PIPE=subprocess.PIPE
        DEVNULL=subprocess.DEVNULL
        @staticmethod
        def Popen(*args, **kwargs):
            with socket.socket(socket.AF_UNIX,socket.SOCK_DGRAM) as marker:
                marker.connect(str(root/'ready'))
                kwargs['stderr']=marker
                return subprocess.Popen(*args, **kwargs)
    local_plan.sp=Witness
class Events:
    line=''
    def write(self,data):
        self.line+=data
        return len(data)
    def flush(self):
        if not self.line:
            return
        record=json.loads(self.line)
        safe={{k:record[k] for k in ('stage','task','actions','windows','album') if k in record}}
        with (root/'events').open('a') as out:
            print(json.dumps(safe),file=out)
        if record['stage']=={gate!r}:
            deadline=time.monotonic()+8
            while not (root/'release').exists():
                if time.monotonic()>deadline:
                    os._exit(3)
                time.sleep(.025)
        sys.__stdout__.write(self.line)
        sys.__stdout__.flush()
        self.line=''
sys.stdout=Events()
runpy.run_path(sys.argv[0],run_name='__main__')
""")
    script.chmod(0o700)
    return script


def parent_death(root, case, desktop, host, stack, witness):
    """Pin only our own Qt -> Python -> bwrap -> Node chain before SIGKILL."""
    def proc(pid):
        return Path('/proc') / str(pid)

    def verify(pid, parent, executable):
        path = proc(pid)
        status = dict(line.split(':', 1) for line in (path / 'status').read_text().splitlines())
        check(int(status['PPid']) == parent and set(status['Uid'].split()) == {str(os.getuid())}
              and (path / 'exe').samefile(executable), 'unexpected private process identity')

    def worker_chain(witness):
        # Receive the actual sender PID across the private PID namespace.
        # /proc/.../children is optional in the host kernel. Instead, walk
        # verified parents from the sender back to our private interpreter.
        size = struct.calcsize('3i')
        message, creds, flags, _ = witness.recvmsg(32, socket.CMSG_SPACE(size))
        check(message == b'worker-ready' and len(creds) == 1 and not flags, 'missing JS barrier')
        level, kind, raw = creds[0]
        check(level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS,
              'missing worker credentials')
        pid, uid, gid = struct.unpack('3i', raw)
        check(uid == os.getuid() and gid == os.getgid() and pid > 1, 'wrong worker account')
        check((proc(pid) / 'root/app/intent.mjs').samefile(root / 'waiting.mjs'), 'wrong fixture')
        links = []
        while pid != host_pid:
            check(1 < pid and len(links) < 5, 'unexpected worker ancestry')
            path = proc(pid)
            parent = int(next(line.split()[1] for line in (path / 'status').read_text().splitlines()
                              if line.startswith('PPid:')))
            exe = '/usr/bin/bwrap' if links else os.environ['TANDEM_AGENT_NODE']
            verify(pid, parent, exe)
            links.append((pid, parent, exe))
            pid = parent
        check(len(links) >= 2, 'worker outside sandbox')
        return reversed(links)

    def exited(fd):
        return bool(select.select([fd], [], [], 0)[0])

    def occupied(path=RUNTIME / 'tandem-inference.lock'):
        with path.open('rb') as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
            return False

    qt = os.pidfd_open(desktop.pid)
    stack.callback(os.close, qt)
    verify(desktop.pid, os.getpid(), APP / 'tandem-os')
    host_pid = int((root / 'pid').read_text())
    verify(host_pid, desktop.pid, os.environ['TANDEM_AGENT_PYTHON'])
    pinned = [(host_pid, host, 'python')]
    model = Path(os.environ['TANDEM_AGENT_MODEL_DIR']) / 'Qwen3-0.6B-Q4_K_M.gguf'
    if case == 'worker':
        for pid, parent, exe in worker_chain(witness):
            fd = os.pidfd_open(pid)
            stack.callback(os.close, fd)
            verify(pid, parent, exe)
            pinned.append((pid, fd, Path(exe).name))
        check(occupied(model), 'assistant worker did not hold its model lock')
    check(not exited(qt) and all(not exited(fd) for _, fd, _ in pinned)
          and occupied(), 'test processes or inference lock already gone')
    try:
        signal.pidfd_send_signal(qt, signal.SIGKILL)
        check(desktop.wait(timeout=4) == -signal.SIGKILL, 'desktop did not exit on SIGKILL')
        deadline = monotonic() + 3
        for _, fd, _ in pinned:
            select.select([fd], [], [], max(0, deadline - monotonic()))
        survivors = [role for _, fd, role in pinned if not exited(fd)]
        print(case, 'observed', [role for _, _, role in pinned], 'survivors', survivors,
              'lock held', occupied(), 'weights held', occupied(model), flush=True)
        check(not survivors and not occupied() and not occupied(model), 'orphaned inference process or lock')
        check(os.waitpid(host_pid, 0) == (host_pid, signal.SIGKILL), 'unexpected host exit')
        check((root / 'starts').read_text().splitlines() == [str(host_pid)]
              and not (root / 'events').exists() and not list(RUNTIME.glob('ta-*')),
              'unexpected replay, host output or broker')
    finally:
        # A vulnerable baseline leaves the interpreter running. Signal only
        # verified pidfds, after recording the failure, and reap adopted PIDs.
        for pid, fd, _ in pinned:
            try:
                if not exited(fd):
                    signal.pidfd_send_signal(fd, signal.SIGKILL)
                if select.select([fd], [], [], 2)[0]:
                    os.waitpid(pid, 0)
            except (ProcessLookupError, ChildProcessError):
                pass


def trial(root, case):
    home = root / 'home'
    home.mkdir(mode=0o700)
    # These are new copies, never the packaged originals. The replacement
    # changes the inode and content, but preserves the selected path and count.
    picture = home / 'private-1.jpg'
    replacement = root / 'new-photo.jpg'
    for dest, palette in ((picture, 'light'), (replacement, 'dark')):
        with dest.open('xb') as out, (APP / f'assets/wallpaper-{palette}.jpg').open('rb') as src:
            shutil.copyfileobj(src, out)
    original_inode = picture.stat().st_ino
    stale = case != 'control'
    log = root / 'events'

    def replace():
        check(picture.stat().st_ino == original_inode and not picture.is_symlink(), 'unexpected fixture')
        replacement.replace(picture)
        check(picture.stat().st_ino != original_inode, 'failed to replace sample')

    def event(stage):
        if not log.exists():
            return None
        return next((v for v in map(json.loads, log.read_text().split('\n')[:-1]) if v['stage'] == stage), None)

    def click(x, y):
        pointer.click(x, y)
        sleep(.35)

    def front(name, mode='free'):
        # Only this trial's private Qt state. Do not treat a sent key event
        # as proof that the expected focus or layout actually changed.
        settings = root / 'config/tandem/desktop.ini'
        if not settings.exists():
            return False
        for line in settings.read_text().splitlines():
            if line.startswith('session='):
                data = json.loads(line.partition('=')[2])
                rows = json.loads(data) if isinstance(data, str) else data
                return any(row.get('front') and row['id'] == name and row['mode'] == mode
                           for row in rows)
        return False

    def ready():
        data = json.loads(sp.check_output(['swaymsg', '-s', ipc, '-rt', 'get_tree'], timeout=3))

        def mapped(obj):
            return obj.get('pid') == desktop.pid or any(mapped(c) for c in obj['nodes'] + obj['floating_nodes'])
        return mapped(data)

    env = os.environ.copy()
    env.update(HOME=str(home), XDG_CONFIG_HOME=str(root / 'config'), XDG_CACHE_HOME=str(root / 'cache'),
               XDG_DATA_HOME=str(root / 'data'), XDG_STATE_HOME=str(root / 'state'),
               TANDEM_AGENT_PYTHON=str(observer(root, case)), TANDEM_INDEX_MODE='embedded')
    env.pop('TANDEM_WISH_URL', None)
    with ExitStack() as stack:
        witness = None
        if case == 'worker':
            witness = stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM))
            witness.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
            witness.bind(str(root / 'ready'))
            witness.settimeout(15)
        desktop = stack.enter_context(sp.Popen([APP / 'run.sh', '--offline', '--light', '--reduced-motion'],
                  stdin=sp.DEVNULL, stdout=sp.DEVNULL, env=env))
        try:
            wait(ready, 'private desktop', 15)
            sleep(1.2)
            click(574, 743)  # Notes
            click(490, 743)  # Files
            click(306, 18)   # Edit
            click(341, 65)   # Select all (one synthetic JPEG)
            chord(4 | 1, 37)  # Ctrl+Shift+K
            click(668, 236)   # Temporary album
            click(943, 184)   # Analyze
            pidfile = root / 'pid'
            wait(lambda: pidfile.exists() and pidfile.stat().st_size, 'real local host')
            host = os.pidfd_open(int(pidfile.read_text()))
            stack.callback(os.close, host)
            if case in PARENT_CASES:
                return parent_death(root, case, desktop, host, stack, witness)
            planned = wait(lambda: event('planned') or event('stopped'), 'model plan', 35)
            check(planned.get('task') == 'album', 'wrong model output')
            if case == 'plan':
                replace()
                (root / 'release').touch(exist_ok=False)
            else:
                wait(lambda: list(RUNTIME.glob('ta-*')), 'new broker')
                sleep(1.9)
                check(not event('discovered') and not select.select([host], [], [], 0)[0],
                      'host did not wait for local pairing')
                if case == 'pair':
                    replace()
                elif case == 'tile':
                    chord(8, 106)  # Alt+Right
                    wait(lambda: front('files', 'right'), 'right-tiled Files', 3)
                elif case == 'focus-return':
                    wait(lambda: front('files'), 'initial Files focus', 3)
                    chord(8, 41)  # Alt+` to Notes
                    wait(lambda: front('notes'), 'Notes focus', 3)
                    chord(8, 41)  # back to Files
                    wait(lambda: front('files'), 'restored Files focus', 3)
                click(919, 269)    # Local pairing, distinct from action approval
                if case == 'first-state':
                    wait(lambda: event('discovered'), 'MCP discovery')
                    replace()
                    (root / 'release').touch(exist_ok=False)
            wait(lambda: event('confirm-apply') or select.select([host], [], [], 0)[0],
                 'rejection or unexpected proposal')
            if event('confirm-apply'):
                check(event('discovered')['actions'] == ['get_context', 'request_album'], 'wrong catalog')
                sleep(.95)
                if case == 'approval':
                    replace()
                click(862, 145)  # Only the isolated synthetic album
                wait(lambda: event('applied') or select.select([host], [], [], 0)[0], 'decision')
                if event('applied'):
                    check(event('applied')['album'] is True, 'wrong operation')
                    sleep(.65)
                    click(772, 656)  # Undo and release the temporary card
                    restored = wait(lambda: event('original-layout'), 'normal undo')
                    check(not restored['album'], 'temporary album still active')
            check(select.select([host], [], [], 7)[0], 'host did not exit')
            wait(lambda: not list(RUNTIME.glob('ta-*')), 'broker teardown')
            check(desktop.poll() is None, 'desktop exited during the test')
            stages = [json.loads(row)['stage'] for row in log.read_text().splitlines()]
            print(case, '→', ', '.join(stages), flush=True)
            if stale:
                check('applied' not in stages, 'STALE OBJECT APPLIED after local approvals')
                if case in ('plan', 'pair', 'tile', 'focus-return'):
                    check(stages == ['planned'], 'old request reached discovery')
                elif case == 'first-state':
                    check('confirm-apply' not in stages, 'old request reached action approval')
                else:
                    check('confirm-apply' in stages, 'missing late replacement exercise')
            else:
                check('applied' in stages and 'original-layout' in stages, 'positive control failed')
        finally:
            if desktop.poll() is None:
                desktop.terminate()
                desktop.wait(timeout=6)


if __name__ == '__main__':
    check(os.environ.get('TANDEM_WINDOW_TEST') == 'isolated'
          and os.environ.get('DBUS_SESSION_BUS_ADDRESS')
          and os.environ.get('DBUS_SYSTEM_BUS_ADDRESS') == os.environ['DBUS_SESSION_BUS_ADDRESS']
          and RUNTIME.parent.name.startswith('td-win.') and RUNTIME.parent.parent == Path('/tmp')
          and RUNTIME.parent.stat().st_uid == os.getuid() and not RUNTIME.parent.stat().st_mode & 0o077
          and RUNTIME.resolve() == RUNTIME and Path.home() == RUNTIME.parent / 'home',
          'only run under tests/window-actions.sh local-stale')
    os.umask(0o077)
    choices = PARENT_CASES if os.environ.get('TANDEM_LOCAL_PARENT') == '1' else CASES
    cases = os.environ.get('TANDEM_STALE_CASES', ','.join(choices)).split(',')
    check(cases and set(cases) <= set(choices), 'unknown case')
    if choices == PARENT_CASES:
        # PR_SET_CHILD_SUBREAPER affects only this disposable test supervisor.
        check(ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0, 'cannot reap orphaned test processes')
    with ExitStack() as stack:
        pointer = connect_pointer()
        stack.callback(pointer.close)
        ipc, = RUNTIME.glob('sway-ipc.*.sock')
        chord = keyboard(stack, pointer)
        sp.run(['dbus-send', '--session', '--print-reply', '--dest=org.freedesktop.login1',
                '/session', 'org.tandem.Test.SetState', 'string:active'], check=True,
               stdout=sp.DEVNULL, timeout=4)
        sleep(.5)
        for case in cases:
            check(not list(RUNTIME.glob('ta-*')), 'unexpected pre-existing broker')
            with tempfile.TemporaryDirectory(dir=RUNTIME.parent, prefix='stale-') as tmp:
                trial(Path(tmp), case)
            print('PASS', case, flush=True)
