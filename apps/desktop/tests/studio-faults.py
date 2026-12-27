#!/usr/bin/env python3
"""Interrupt a private worker, its Qt parent, or switch internal desktops."""
from contextlib import ExitStack, contextmanager
import fcntl
import json
import os
from pathlib import Path
import re
import select
import shutil
import signal
import socket
import struct
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

ROOT = Path(os.environ['TANDEM_DESKTOP_DIR']).resolve()
NODE = Path(os.environ['TANDEM_AGENT_NODE']).resolve(strict=True)
BWRAP = Path('/usr/bin/bwrap')
CREATE = '做一个「落日之旅」清单，包括车票、相机、薄外套'
TIMER = '保持现在的列数，只加 2 分钟倒计时'
EDIT = '改成两列，再加一个 6 秒倒计时'


def check(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def wait(condition, label, timeout=9):
    deadline = monotonic() + timeout
    while monotonic() < deadline:
        result = condition()
        if result:
            return result
        sleep(.04)
    raise RuntimeError('timeout waiting for ' + label)


def private_session():
    run = Path(os.environ['XDG_RUNTIME_DIR'])
    socket_path = run / os.environ['WAYLAND_DISPLAY']
    check(os.environ.get('TANDEM_WINDOW_TEST') == 'isolated'
          and os.environ.get('WLR_BACKENDS') == 'headless'
          and os.environ.get('DBUS_SESSION_BUS_ADDRESS')
          and os.environ.get('DBUS_SYSTEM_BUS_ADDRESS') == os.environ['DBUS_SESSION_BUS_ADDRESS']
          and os.environ.get('TANDEM_TEST_THEME', 'light') in ('light', 'dark')
          and socket_path.parent == run and socket_path.is_socket() and not socket_path.is_symlink()
          and run.resolve() == run and run.name == 'run'
          and run.parent.parent == Path('/tmp') and run.parent.name.startswith('td-win.')
          and run.parent.stat().st_uid == os.getuid() and run.parent.stat().st_mode & 0o077 == 0
          and Path(os.environ['HOME']) == run.parent / 'home',
          'only use tests/window-actions.sh studio-faults')
    check(hasattr(os, 'pidfd_open') and hasattr(signal, 'pidfd_send_signal'), 'pidfds required')
    return run.parent


class Desktop:
    def __init__(self, stack, home):
        self.app = home / 'app'
        tools = self.app / 'tools'
        tools.mkdir(parents=True)
        for file in ('tandem-os', 'run.sh', 'tools/local-assistant', 'tools/local_wish.py',
                     'tools/local_plan.py', 'tools/studio.mjs'):
            shutil.copy2(ROOT / file, self.app / file)
        for file in ('qml', 'assets', 'tools/tandem-agent', 'aci-mcp', 'aci-cli',
                     'aci-manager', 'tandem-windows', 'runtime'):
            if (ROOT / file).exists():
                (self.app / file).symlink_to(ROOT / file)
        adapters = ROOT / 'tools/wish-model'
        if not adapters.exists():
            adapters = ROOT.parents[1] / 'workers/wish-model'
        (tools / 'wish-model').symlink_to(adapters.resolve(strict=True))
        self.entry = tools / 'studio.mjs'
        self.original = self.entry.read_bytes()
        self.runner = tools / 'local_wish.py'
        self.runner_bytes = self.runner.read_bytes()
        self.witness = stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM))
        self.witness.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
        self.witness.bind(str(tools / 'witness'))
        self.witness.settimeout(2)

        runtime = home / 'run'
        runtime.mkdir(mode=0o700)
        env = {k: os.environ[k] for k in (
            'PATH', 'LANG', 'TANDEM_QT_RUNTIME', 'LD_LIBRARY_PATH', 'XKB_CONFIG_ROOT',
            'QT_QUICK_BACKEND', 'DBUS_SESSION_BUS_ADDRESS', 'DBUS_SYSTEM_BUS_ADDRESS',
            'XDG_DATA_DIRS', 'TANDEM_AGENT_PYTHON', 'TANDEM_AGENT_NODE', 'TANDEM_AGENT_MODEL_DIR'
        ) if k in os.environ}
        env.update(HOME=str(home), XDG_CONFIG_HOME=str(home / 'config'), XDG_CACHE_HOME=str(home / 'cache'),
                   XDG_RUNTIME_DIR=str(runtime), WAYLAND_DISPLAY=str(
                       Path(os.environ['XDG_RUNTIME_DIR']) / os.environ['WAYLAND_DISPLAY']),
                   QT_QPA_PLATFORM='wayland', TANDEM_INDEX_MODE='embedded', GIO_USE_VFS='local')
        self.env = env
        self.process = stack.enter_context(ExitStack())
        self.launch()
        self.tap('dock-studio')
        self.get('本机 Qwen3')

    def launch(self):
        self.diagnostics = self.process.enter_context(tempfile.TemporaryFile(dir=self.app.parent))
        self.proc = sp.Popen([self.app / 'tools/local-assistant', '--studio', '--inspect', '--no-weather',
                              '--reduced-motion', '--' + os.environ.get('TANDEM_TEST_THEME', 'light')],
                             env=self.env, stdin=sp.PIPE, stdout=sp.PIPE, stderr=self.diagnostics,
                             bufsize=0, umask=0o077)
        self.fd = os.pidfd_open(self.proc.pid)
        self.process.callback(self.close)
        self.get('dock-studio')
        self.identity()

    def crash(self):
        self.identity()
        signal.pidfd_send_signal(self.fd, signal.SIGKILL)
        check(self.proc.wait(timeout=3) == -signal.SIGKILL and exited(self.fd), 'Qt did not crash')

    def relaunch(self):
        check(self.proc.returncode == -signal.SIGKILL and exited(self.fd), 'previous Qt still running')
        self.process.close()
        self.launch()
        # Do not click the dock on restart. Studio must be restored by the
        # saved session, and its presence means loadSession has actually run.
        wait(lambda: any(row[0] == 'studio' for row in self.qt()['frames']), 'saved Studio window')

    def identity(self):
        check(self.proc.poll() is None and not exited(self.fd)
              and (Path('/proc') / str(self.proc.pid) / 'exe').samefile(self.app / 'tandem-os')
              and info(self.proc.pid)['PPid'] == str(os.getpid()), 'private Qt identity changed')

    def close(self):
        try:
            if self.proc.poll() is None:
                try:
                    self.proc.stdin.write(b'{"action":"quit"}\n')
                    self.proc.wait(timeout=5)
                except (BrokenPipeError, sp.TimeoutExpired):
                    if not exited(self.fd):
                        self.identity()
                        signal.pidfd_send_signal(self.fd, signal.SIGKILL)
                    self.proc.wait(timeout=5)
        finally:
            self.proc.stdin.close()
            self.proc.stdout.close()
            os.close(self.fd)
            self.diagnostics.seek(0)
            log = self.diagnostics.read().decode('utf-8', 'replace')
            sys.stderr.write(log)
            check(not any(token in log for token in ('QGridLayoutEngine', 'Layout:', 'Binding loop',
                                                      'WishPane.qml:', 'WishCell.qml:')),
                  'Qt layout warning during generation or rollback')

    def delay(self, frame=None, *, before=False):
        # Only modify the private copy. No fixture or substitute output.
        body = self.original
        self.runner.write_bytes(self.runner_bytes)
        if frame:
            pattern = b"const send = frame => process.stdout.write(JSON.stringify(frame)+'\\n')"
            check(body.count(pattern) == 1, 'production adapter changed')
            # Route the test worker's otherwise unused stderr to an owner-only
            # socket, so Linux supplies the actual writer PID across namespaces.
            exec_line = b'        os.execve(args[0], args, {"LANG": "C"})'
            hook = b"""        import socket
        witness = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        witness.connect(str(Path(__file__).with_name("witness")))
        os.dup2(witness.fileno(), 2)
"""
            check(self.runner_bytes.count(exec_line) == 1, 'production runner changed')
            self.runner.write_bytes(self.runner_bytes.replace(exec_line, hook + exec_line))
            output = pattern.split(b'=> ', 1)[1] + b';'
            # In the space regression a broken build must resume on its own
            # and expose its late output, not just run into the model timeout.
            marker = (b"if (!paused && frame." + frame.encode() +
                      b") { paused=true; writeSync(2,'test-pause'); "
                      b"Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,"
                      + (b"3000" if before else b"28000") + b") } ")
            pause = (b"import {writeSync} from 'node:fs'; let paused=false; const send = frame => { "
                     + (marker + output if before else output + marker) + b"}")
            body = body.replace(pattern, pause)
        self.entry.write_bytes(body)
        if not frame:
            check(self.entry.read_bytes() == self.original and self.runner.read_bytes() == self.runner_bytes,
                  'adapter restore failed')

    def qt(self, action='state', **args):
        self.proc.stdin.write(json.dumps(dict(action=action, **args)).encode() + b'\n')
        check(select.select([self.proc.stdout], [], [], 8)[0], 'no Qt response')
        return json.loads(self.proc.stdout.readline())

    def item(self, name):
        return next((row for row in reversed(self.qt('items')) if name in row[:2]), None)

    def get(self, name, timeout=9):
        return wait(lambda: self.item(name), name, timeout)

    def tap(self, name):
        x, y = self.get(name)[2:4]
        for op in ('move', 'press', 'release'):
            self.qt(op, x=x, y=y)
            sleep(.025)
        sleep(.1)

    def send(self, prompt, edit=False):
        if edit:
            self.tap('wishEdit')
        self.tap('studioPrompt')
        self.qt('text', text=prompt)
        check(self.item('studioPrompt')[1] == prompt, 'wrong request')
        self.tap('studioSubmit')

    def frame(self):
        frames = [row for row in self.qt()['frames'] if row[0].startswith('generated:')]
        check(len(frames) <= 1, 'duplicate generated window')
        return frames[0] if frames else None

    def checks(self):
        return {row[1]: (row[0], *row[2:6]) for row in self.qt('items')
                if row[0].startswith('wishCheck_')}


def info(pid):
    return {key: value.strip() for key, value in (line.split(':', 1) for line in
            (Path('/proc') / str(pid) / 'status').read_text().splitlines())}


def argv(pid):
    return (Path('/proc') / str(pid) / 'cmdline').read_bytes().rstrip(b'\0').split(b'\0')


def exited(fd):
    return bool(select.select([fd], [], [], 0)[0])


def sender(desk, expected):
    desk.identity()
    n = struct.calcsize('3i')
    marker, ancillary, flags, _ = desk.witness.recvmsg(32, socket.CMSG_SPACE(n))
    check(not flags and marker == expected and len(ancillary) == 1, 'missing test-only frame marker')
    level, kind, payload = ancillary[0]
    check(level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS, 'missing kernel credentials')
    pid, uid, gid = struct.unpack('3i', payload)
    check(uid == os.getuid() and gid == os.getgid() and pid > 1, 'unknown witness sender')
    return pid, uid


def crash_parent(desk, fds, phase, *, has_weights=False):
    # Never signal a worker in this test. A leaked child must fail the check
    # well before its 28 s test pause or the normal Studio timeout can expire.
    lease = desk.app.parent / 'run' / 'tandem-inference.lock'
    model = Path(os.environ['TANDEM_AGENT_MODEL_DIR']) / 'Qwen3-0.6B-Q4_K_M.gguf'
    with lease.open('rb') as lock, model.open('rb') as weights:
        if has_weights:
            try:
                fcntl.flock(weights, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                raise RuntimeError('Studio worker did not hold its model lock')
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            pass
        else:
            raise RuntimeError('Studio was not holding the inference lease')
        desk.identity()
        check(fds and not any(exited(fd) for fd in fds), 'child exited before Qt')
        started = monotonic()
        desk.crash()
        wait(lambda: all(exited(fd) for fd in fds), 'worker exit on Qt death', 4)
        check(os.path.samestat(lease.stat(), os.fstat(lock.fileno())), 'lease file replaced')
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        check(os.path.samestat(model.stat(), os.fstat(weights.fileno())), 'model file replaced')
        fcntl.flock(weights, fcntl.LOCK_EX | fcntl.LOCK_NB)
        print('PASS', phase, 'only private Qt signalled, child pidfds exited', len(fds),
              'session and weights released, ms' if has_weights else 'session released, weights free, ms', round(1000*(monotonic()-started)), flush=True)


def parent_before_exec(desk):
    # --die-with-parent cannot cover Python until it execs the sandbox.
    # Hold this direct child before reading any model assets. If a broken
    # build leaks it, the pause expires without starting another process.
    marker = b'    with ExitStack() as stack:'
    check(desk.runner_bytes.count(marker) == 1, 'production runner changed')
    desk.runner.write_bytes(desk.runner_bytes.replace(marker, marker + b"""
        import socket, time
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as witness:
            witness.sendto(b'python-ready', str(Path(__file__).with_name('witness')))
        time.sleep(28)
        os._exit(77)"""))
    desk.send(CREATE)
    pid, uid = sender(desk, b'python-ready')
    fd = os.pidfd_open(pid)
    try:
        status = info(pid)
        check(not exited(fd) and status['PPid'] == str(desk.proc.pid)
              and set(status['Uid'].split()) == {str(uid)}
              and (Path('/proc') / str(pid) / 'exe').samefile(os.environ['TANDEM_AGENT_PYTHON'])
              and argv(pid)[1:3] == [b'-IB', os.fsencode(desk.runner)], 'wrong direct Python worker')
        crash_parent(desk, [fd], 'pre-exec Python')
    finally:
        os.close(fd)


@contextmanager
def pinned_worker(desk):
    pid, uid = sender(desk, b'test-pause')
    with ExitStack() as pinned:
        links = []
        init_pinned = False
        while pid != desk.proc.pid:
            check(pid > 1 and len(links) < 5, 'unexpected worker ancestry')
            fd = os.pidfd_open(pid)
            pinned.callback(os.close, fd)
            status = info(pid)
            parent = int(status['PPid'])
            args = argv(pid)
            proc = Path('/proc') / str(pid)
            check(not exited(fd) and set(status['Uid'].split()) == {str(uid)}, 'child identity mismatch')
            if not links:
                isolated_pidns = proc / 'ns/pid'
                check((proc / 'exe').samefile(NODE)
                      and args == [b'/usr/bin/node', b'--max-old-space-size=256', b'/app/studio.mjs']
                      and (proc / 'root/app/studio.mjs').samefile(desk.entry)
                      and len(status['NSpid'].split()) > len(info(desk.proc.pid)['NSpid'].split()),
                      'cannot verify private inference process')
            else:
                check((proc / 'exe').samefile(BWRAP) and b'--unshare-all' in args
                      and b'/app/studio.mjs' in args, 'unexpected sandbox launcher')
            if status['NSpid'].split()[-1] == '1' and (proc / 'ns/pid').samefile(isolated_pidns):
                init_pinned = True
            links.append((pid, parent, fd))
            pid = parent
        desk.identity()
        check(init_pinned and len(links) >= 2 and all(not exited(fd) and int(info(pid)['PPid']) == parent
                                      for pid, parent, fd in links), 'worker changed before signal')
        yield [fd for _, _, fd in links]


def interrupt(desk, phase, *, parent_only=False):
    with pinned_worker(desk) as fds:
        if parent_only:
            initial = wait(desk.frame, 'provisional title', 3)
            check(initial[1] == '落日之旅' and desk.item('停止生成') and not desk.checks(),
                  'expected live model output before Qt death')
            crash_parent(desk, fds, 'sandbox PID 1, bwrap and Node', has_weights=True)
            return
        signal.pidfd_send_signal(fds[0], signal.SIGKILL)
        wait(lambda: all(exited(fd) for fd in fds), 'all private worker pidfds exited')
        desk.identity()
        print('PASS', phase, 'private Node SIGKILL after frame, exited pidfds', len(fds),
              'including sandbox PID 1', flush=True)


def exercise(desk):
    desk.delay('beginRendering')
    desk.send(CREATE)
    initial = wait(desk.frame, 'provisional title', 43)
    check(initial[1] == '落日之旅' and desk.item('停止生成') and not desk.checks(), 'wrong create phase')
    interrupt(desk, 'create')
    wait(lambda: not desk.frame() and not desk.item('停止生成'), 'discard provisional surface')
    check(initial[0] not in desk.qt()['cards'], 'provisional pin survived')
    desk.get('studioStatus')
    check('未能完成本机生成' in desk.item('studioStatus')[1], 'missing local failure')
    desk.delay()
    desk.tap('studioSubmit')
    desk.get('0 / 3 项已完成', 43)
    wait(lambda: not desk.item('停止生成'), 'commit fresh surface')
    surface = desk.frame()[0]
    original = {name: row[0] for name, row in desk.checks().items()}
    check(surface != initial[0] and set(original) == {'车票', '相机', '薄外套'}, 'reused failed surface')
    desk.tap(original['车票'])
    desk.get('1 / 3 项已完成')
    print('PASS fresh checklist retry', flush=True)

    desk.send(TIMER, edit=True)
    desk.get('wishTimerToggle', 43)
    check(desk.item('wishTimerDigits')[1] == '02:00', 'missing baseline timer')
    desk.tap('wishTimerToggle')
    wait(lambda: desk.item('wishTimerDigits')[1] != '02:00', 'advancing timer')
    desk.tap('wishTimerToggle')
    check(desk.item('wishTimerToggle')[1] == '继续', 'timer did not pause')
    timer = desk.item('wishTimerDigits')
    remaining = timer[1]
    before, rows = desk.frame(), desk.checks()
    check(len({row[1] for row in rows.values()}) == 1, 'expected original single column')

    # On a two-column surface the three checks share the left column,
    # and the timer occupies the right one. Disabled timers are intentionally
    # absent from the inspector until commit.
    def narrower():
        current = desk.checks()
        return (current.keys() == rows.keys() and
                all(current[k][3] < rows[k][3] * .75 and current[k][1] < rows[k][1] for k in rows))

    print('PASS single-column baseline, 2-minute timer paused at', remaining, flush=True)
    desk.delay('surfaceUpdate')
    desk.send(EDIT, edit=True)
    wait(narrower, 'provisional grid', 43)
    check(desk.frame()[0] == surface and desk.qt()['active'] == surface and desk.item('停止生成')
          and not desk.item('wishTimerToggle'), 'not in provisional edit')
    interrupt(desk, 'edit')
    wait(lambda: not desk.item('停止生成') and desk.item('wishTimerToggle'), 'restore edited surface')
    check('未能完成本机生成' in desk.item('studioStatus')[1], 'missing local edit failure')
    # Qt Quick may settle the new layout on a later render pass than the
    # enablement of its controls. Check the final state, with a short bound.
    expected = (before, rows, True, timer, '继续')

    def restored():
        return (desk.frame(), desk.checks(), bool(desk.item('1 / 3 项已完成')),
                desk.item('wishTimerDigits'), desk.item('wishTimerToggle')[1])

    try:
        wait(lambda: restored() == expected, 'restore frame, bindings and timer', 2)
    except RuntimeError:
        print('Expected rollback', expected, 'observed', restored(), flush=True)
        raise
    desk.tap(original['车票'])
    desk.get('0 / 3 项已完成')
    desk.tap(original['车票'])
    desk.get('1 / 3 项已完成')
    print('PASS original frame', before[2:6], 'check IDs and geometry', list(rows.values()),
          'paused timer', remaining, flush=True)

    desk.delay()
    desk.send(EDIT, edit=True)
    desk.get('wishTimerToggle', 43)
    check(not desk.item('停止生成') and desk.frame() == before and desk.item('1 / 3 项已完成')
          and desk.item('wishTimerDigits')[1] == '00:06' and desk.item('wishTimerToggle')[1] == '开始'
          and narrower() and desk.item('wishTimerDigits')[2] > desk.checks()['车票'][1]
          and {name: row[0] for name, row in desk.checks().items()} == original,
          'retry failed to commit the intended layout and bindings')
    print('PASS normal edit retry, two columns and 6-second timer', flush=True)


def crash_restore(desk):
    """Distinguish a live preview from a committed, restorable window."""
    settings = desk.app.parent / 'config/tandem/desktop.ini'
    key = 'tandem.native.wishes.v1'

    def persisted():
        if not settings.exists():
            return [], {}
        check(not settings.is_symlink() and settings.stat().st_uid == os.getuid()
              and not settings.stat().st_mode & 0o077, 'unexpected private settings file')
        section, values = '', {}
        for line in settings.read_text().splitlines():
            if line.startswith('['):
                section = line
            name, _, raw = line.partition('=')
            if section != '[General]' or name not in ('session', key):
                continue
            # Qt 5 INI may escape the fixture's Chinese text as \xhhhh.
            raw = re.sub(r'\\x([\da-fA-F]{1,4})', lambda m: '\\u' + m[1].zfill(4), raw)
            value = json.loads(raw)
            values[name] = json.loads(value) if isinstance(value, str) else value
        return values.get('session', []), values.get(key, {})

    def saved():
        frames, documents = persisted()
        return [row['id'] for row in frames], documents

    desk.witness.settimeout(43)
    wait(lambda: 'studio' in saved()[0], 'initial Studio session on disk')
    desk.delay('beginRendering')
    desk.send(CREATE)
    with pinned_worker(desk) as fds:
        preview = wait(desk.frame, 'new provisional title', 3)
        # Give the 135 ms layout save timer several turns before killing Qt.
        sleep(.7)
        check(preview[1] == '落日之旅' and desk.qt()['active'] == preview[0]
              and desk.item('停止生成') and not desk.checks(), 'not in the pre-commit preview')
        crash_parent(desk, fds, 'uncommitted window', has_weights=True)
    ids, wishes = saved()
    print('After preview crash: provisional ID on disk, session', preview[0] in ids,
          'documents', preview[0] in wishes, flush=True)
    desk.delay()
    desk.relaunch()
    state = desk.qt()
    check(not desk.frame() and preview[0] not in state['cards'] and not desk.item('停止生成'),
          'restarted with an orphan preview: ' + str(state['frames']))
    check(preview[0] not in ids and preview[0] not in wishes, 'uncommitted preview persisted')
    print('PASS restart without orphan frame, widget or saved preview', flush=True)

    if state['active'] != 'studio':
        desk.tap('dock-studio')
    desk.get('本机 Qwen3')
    desk.send(CREATE)
    desk.get('0 / 3 项已完成', 43)
    wait(lambda: not desk.item('停止生成'), 'committed checklist')
    frame, rows = desk.frame(), desk.checks()
    check(frame and frame[0] != preview[0] and frame[1] == '落日之旅'
          and set(rows) == {'车票', '相机', '薄外套'}, 'expected a fresh committed checklist')
    ticket = rows['车票'][0]
    desk.tap(ticket)
    desk.get('1 / 3 项已完成')

    def committed():
        ids, wishes = saved()
        doc = wishes.get(frame[0], {})
        return (ids.count(frame[0]) == 1 and doc.get('root') == 'root'
                and doc['data'].get('/' + ticket.removeprefix('wishCheck_')) is True)

    wait(committed, 'committed frame, document and checked ticket on disk')
    desk.crash()
    # Simulate an older profile left with the uncommitted ID, alongside the
    # valid document. This file is private, and its sole writer has exited.
    frames, documents = persisted()
    legacy = dict(next(item for item in frames if item['id'] == frame[0]))
    legacy.update(id=preview[0], front=True, group=preview[0])
    frames.append(legacy)
    text = settings.read_text()
    replacement = "session=" + json.dumps(json.dumps(frames, ensure_ascii=True, separators=(',', ':')))
    updated, n = re.subn(r'^session=.*$', lambda _: replacement, text, flags=re.M)
    check(n == 1 and preview[0] not in documents, "expected a single private session")
    settings.write_text(updated)
    check(saved()[0].count(preview[0]) == 1, "failed to install old stale session entry")
    desk.relaunch()
    wait(lambda: preview[0] not in saved()[0], 'old stale session entry removed on disk')
    check(not any(f[0] == preview[0] for f in desk.qt()['frames']), 'old stale preview restored')
    print('PASS stale session row removed alongside the valid document', flush=True)
    desk.get('1 / 3 项已完成')
    wait(lambda: desk.frame() == frame and desk.checks() == rows, 'restored frame and checkbox geometry')
    check(desk.qt()['active'] == frame[0] and not desk.item('停止生成'), 'wrong foreground after restart')
    desk.tap(ticket)
    desk.get('0 / 3 项已完成')
    print('PASS committed checklist survived restart with same ID, geometry and working checked ticket',
          flush=True)


def space_case(stack, home, mode):
    desk = Desktop(stack, home)
    destination = os.environ.get('TANDEM_STUDIO_MOVIE')
    if not destination:
        return space_retry(desk, mode)
    # Keep recording independent of model timeouts. Only the isolated
    # compositor provisioned by window-actions.sh may be recorded here.
    import runpy
    Recorder = runpy.run_path(str(Path(__file__).with_name("private_record.py")))["Recorder"]
    output = Path(destination)
    check(mode == 'create' and output.is_absolute() and output.suffix == '.mp4'
          and output.parent.is_dir() and private_session() not in output.resolve().parents
          and not os.path.lexists(output), 'use a new absolute .mp4 path for the create trial')
    movie = Recorder(output)
    movie.start()
    start = monotonic()
    def mark(label, duration):
        sleep(.16)
        print('FRAME', label, round(monotonic()-start, 3), flush=True)
        sleep(duration)
    try:
        mark('studio', .9)
        space_retry(desk, mode, mark)
    finally:
        movie.finish()


def space_retry(desk, mode, mark=None):
    """Switch the app's own desktops on one real private Wayland surface."""
    check(mode in ('1', 'create', 'edit'), 'TANDEM_STUDIO_SPACE must be 1, create or edit')
    left, right, f3, ctrl_alt = 0x01000012, 0x01000014, 0x01000032, 0x0c000000
    desk.witness.settimeout(43)
    check(desk.qt()['spaces'] == ['桌面 1'], 'expected a fresh profile')
    desk.qt('key', key=f3)
    desk.tap('add-space')
    wait(lambda: desk.qt()['space'] == 1, 'new desktop')
    if desk.qt()['panel'] == 'overview':
        desk.qt('key', key=f3)
    wait(lambda: not desk.qt()['panel'], 'close overview')
    desk.qt('key', key=left, mod=ctrl_alt)
    wait(lambda: desk.qt()['space'] == 0 and desk.qt()['active'] == 'studio', 'return to Studio')
    check(len(desk.qt()['spaces']) == 2, 'second desktop missing')

    if mark:
        mark('ready', .65)

    def unlocked(stream):
        try:
            fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
        fcntl.flock(stream, fcntl.LOCK_UN)
        return True

    def switch_away(label, prompt, *, staged=False):
        before = desk.qt()
        desk.delay('surfaceUpdate', before=not staged)
        if staged:
            # Retry the retained draft without typing or selecting it again.
            desk.tap('studioSubmit')
        else:
            desk.send(prompt, edit=prompt == EDIT)
        with pinned_worker(desk) as fds, ExitStack() as pins:
            if staged:
                wait(lambda: (desk.qt()['active'].startswith('generated:') and
                              not desk.item('wishTimerToggle')), 'provisional edit', 3)
                def provisional():
                    current = desk.checks()
                    return current.keys() == rows.keys() and all(
                        row[3] < rows[key][3] * .75 for key, row in current.items())
                wait(provisional, 'two columns staged', 2)
            else:
                check(desk.qt()['active'] == 'studio' and desk.qt()['frames'] == before['frames'],
                      'surface changed before first model frame')
            check(desk.item('停止生成'), 'generation was not pending')
            files = [desk.app.parent / 'run' / 'tandem-inference.lock',
                     Path(os.environ['TANDEM_AGENT_MODEL_DIR']) / 'Qwen3-0.6B-Q4_K_M.gguf']
            locks = [pins.enter_context(path.open('rb')) for path in files]
            check(all(not unlocked(lock) for lock in locks), 'model locks not held before switch')
            if mark:
                mark('generating', .48)
            started = monotonic()
            desk.qt('key', key=right, mod=ctrl_alt)
            wait(lambda: desk.qt()['space'] == 1, 'Ctrl+Alt+Right', 1)

            def away():
                state = desk.qt()
                check(state['space'] == 1, label + ': late output switched back to desktop 1')
                check(not state['active'] and state['frames'] == before['frames']
                      and state['locations'] == before['locations'] and state['cards'] == before['cards'],
                      label + ': generated window or widget escaped onto desktop 2')
                return all(exited(fd) for fd in fds)

            # Never signal the worker here. Only the product may cancel it.
            wait(away, label + ' sandbox exit after desktop switch', 6)
            for path, lock in zip(files, locks):
                wait(lambda: unlocked(lock), label + ' lease release', 2)
                check(os.path.samestat(path.stat(), os.fstat(lock.fileno())), 'lock path replaced')
            elapsed = monotonic() - started
            if mark:
                mark('away', 1.1)
            for _ in range(6):
                sleep(.1)
                away()
            check(elapsed < 2.8, label + ': worker not cancelled before test pause elapsed')
            desk.identity()
        desk.delay()
        desk.qt('key', key=left, mod=ctrl_alt)
        wait(lambda: desk.qt()['space'] == 0, 'Ctrl+Alt+Left')
        if desk.qt()['active'] != 'studio':
            desk.tap('dock-studio')
        desk.get('studioPrompt')
        for _ in range(6):
            sleep(.12)
            check(desk.qt()['space'] == 0 and desk.qt()['active'] == 'studio'
                  and desk.item('studioPrompt')[1] == prompt
                  and desk.item('studioSubmit')[1] == ('生成窗口' if prompt == CREATE else '更新窗口')
                  and desk.qt()['frames'] == before['frames'],
                  label + ': request lost, committed or automatically retried')
        if mark:
            mark('retained', 1.25)
        print('PASS', label, 'stayed on desktop 2, cancelled worker and released both locks in',
              round(elapsed * 1000), 'ms, retained prompt on return, no automatic retry', flush=True)

    if mode != 'edit':
        switch_away('create before first frame', CREATE)
        check(not desk.frame(), 'provisional checklist survived')
        desk.tap('studioSubmit')
    else:
        desk.send(CREATE)
    desk.get('0 / 3 项已完成', 43)
    wait(lambda: not desk.item('停止生成'), 'commit original checklist')
    check(set(desk.checks()) == {'车票', '相机', '薄外套'}, 'unexpected checklist')
    if mode != 'edit':
        print('PASS explicit create retry committed three real items on desktop 1', flush=True)
    if mode == 'create':
        if mark:
            mark('committed', 1.55)
        return

    desk.tap(desk.checks()['车票'][0])
    desk.get('1 / 3 项已完成')
    desk.send(TIMER, edit=True)
    desk.get('wishTimerToggle', 43)
    desk.tap('wishTimerToggle')
    wait(lambda: desk.item('wishTimerDigits')[1] != '02:00', 'advancing timer')
    desk.tap('wishTimerToggle')
    timer, rows, frame = desk.item('wishTimerDigits'), desk.checks(), desk.frame()
    check(desk.item('wishTimerToggle')[1] == '继续' and timer[1] != '02:00'
          and len(rows) == 3 and len({row[1] for row in rows.values()}) == 1,
          'expected a paused timer and three rows in one column')

    for staged in (False, True):
        switch_away('edit after first patch' if staged else 'edit before first frame', EDIT, staged=staged)
        check(desk.frame() == frame and desk.checks() == rows and desk.item('1 / 3 项已完成')
              and desk.item('wishTimerDigits') == timer and desk.item('wishTimerToggle')[1] == '继续',
              'original geometry, checklist bindings or paused timer lost on return')
    desk.tap('studioSubmit')
    wait(lambda: desk.item('wishTimerToggle') and not desk.item('停止生成'), 'manual edit retry', 43)
    current = desk.checks()
    check(desk.qt()['space'] == 0 and desk.frame() == frame and desk.item('1 / 3 项已完成')
          and desk.item('wishTimerDigits')[1] == '00:06' and desk.item('wishTimerToggle')[1] == '开始'
          and {k: v[0] for k, v in current.items()} == {k: v[0] for k, v in rows.items()}
          and desk.item('wishTimerDigits')[2] > current['车票'][1], 'manual edit failed to commit')
    print('PASS both edit cancellations restored geometry, bindings and paused timer; manual retry committed', flush=True)


def busy_retry(desk):
    prompt = '本机模型正在使用中，请稍后重试'
    model = Path(os.environ['TANDEM_AGENT_MODEL_DIR']) / 'Qwen3-0.6B-Q4_K_M.gguf'
    with model.open('rb') as weights:
        fcntl.flock(weights, fcntl.LOCK_EX | fcntl.LOCK_NB)
        desk.send(CREATE)
        wait(lambda: prompt in (desk.item('studioStatus') or ['', ''])[1], 'busy status')
        check(not desk.frame() and not desk.item('停止生成'), 'preview while busy')
    sleep(.8)
    check(desk.item('studioPrompt')[1] == CREATE and prompt in desk.item('studioStatus')[1]
          and not desk.frame() and not desk.item('停止生成'), 'lost prompt or automatic retry')
    print('PASS busy status, retained Studio prompt, no preview', flush=True)
    desk.tap('studioSubmit')
    desk.get('0 / 3 项已完成', 43)
    wait(lambda: not desk.item('停止生成'), 'commit retry')
    check(set(desk.checks()) == {'车票', '相机', '薄外套'}, 'unexpected retry content')
    print('PASS manual Studio retry committed three real items', flush=True)


if __name__ == '__main__':
    os.umask(0o077)
    if os.environ.get('TANDEM_STUDIO_CRASH_RESTORE') == '1':
        with tempfile.TemporaryDirectory(prefix='restore-', dir=private_session()) as tmp, ExitStack() as stack:
            crash_restore(Desktop(stack, Path(tmp)))
    elif os.environ.get('TANDEM_STUDIO_SPACE'):
        with tempfile.TemporaryDirectory(prefix='space-', dir=private_session()) as tmp, ExitStack() as stack:
            space_case(stack, Path(tmp), os.environ['TANDEM_STUDIO_SPACE'])
    elif os.environ.get('TANDEM_STUDIO_BUSY') == '1':
        with tempfile.TemporaryDirectory(prefix='busy-', dir=private_session()) as tmp, ExitStack() as stack:
            busy_retry(Desktop(stack, Path(tmp)))
    elif os.environ.get('TANDEM_STUDIO_PARENT') == '1':
        for phase in ('launcher', 'inference'):
            with tempfile.TemporaryDirectory(prefix='parent-', dir=private_session()) as tmp, ExitStack() as stack:
                desk = Desktop(stack, Path(tmp))
                desk.witness.settimeout(43)
                if phase == 'launcher':
                    parent_before_exec(desk)
                else:
                    desk.delay('beginRendering')
                    desk.send(CREATE)
                    interrupt(desk, phase, parent_only=True)
    else:
        with tempfile.TemporaryDirectory(prefix='faults-', dir=private_session()) as tmp, ExitStack() as stack:
            exercise(Desktop(stack, Path(tmp)))
    print('PASS no Qt layout warnings', flush=True)
