"""Verify that Studio and Ctrl+Shift+K never reserve the same inference slot."""
from contextlib import ExitStack
import ctypes
import fcntl
import json
import os
from pathlib import Path
import runpy
import select
import shutil
import socket
import struct
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

# Reuse the test seat, default timeout and private compositor checks. No Qt
# inspector, fake broker, generated prediction or alternate model is involved.
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
seat = runpy.run_path(str(HERE / 'local-stale.py'))
check, wait = seat['check'], seat['wait']
RUNTIME, APP = seat['RUNTIME'], seat['APP']
THEME = os.environ.get('TANDEM_TEST_THEME', 'light')


def watch_runtime(stack):
    """Collect even very short-lived broker directory creations."""
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
    check(fd >= 0, 'inotify required')
    stack.callback(os.close, fd)
    # IN_MOVED_TO | IN_CREATE
    check(libc.inotify_add_watch(fd, os.fsencode(RUNTIME), 0x180) >= 0, 'runtime watch')
    observations = set()

    def created():
        while select.select([fd], [], [], 0)[0]:
            block = os.read(fd, 65536)
            cursor = 0
            while cursor < len(block):
                _, mask, _, length = struct.unpack_from('iIII', block, cursor)
                cursor += 16
                name = block[cursor:cursor + length].rstrip(b'\0')
                cursor += length
                check(not mask & (0x4000 | 0x8000), 'inotify overflow or watch removed')
                if name.startswith(b'ta-'):
                    observations.add(name)
        return len(observations)

    return created


def occupied(path=RUNTIME / 'tandem-inference.lock'):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
        return False
    finally:
        os.close(fd)


def prepare(work):
    app = work / 'app'
    tools = app / 'tools'
    tools.mkdir(parents=True)
    for entry in ('tandem-os', 'run.sh', 'tools/local-assistant', 'tools/local_wish.py',
                  'tools/local_plan.py', 'tools/tandem_host.py', 'tools/intent.mjs', 'tools/studio.mjs'):
        shutil.copy2(APP / entry, app / entry)
    for entry in ('assets', 'runtime', 'tandem-windows', 'aci-manager', 'aci-cli', 'aci-mcp',
                  'tools/tandem-agent'):
        if (APP / entry).exists():
            (app / entry).symlink_to(APP / entry)
    adapters = APP / 'tools/wish-model'
    if not adapters.exists():
        adapters = APP.parents[1] / 'workers/wish-model'
    (tools / 'wish-model').symlink_to(adapters.resolve(strict=True))

    # Only add observers to a copy of the sheet. The production bindings,
    # controls, busy decision and process lifecycle all remain unchanged.
    shutil.copytree(APP / 'qml', app / 'qml')
    sheet = app / 'qml/LocalAgent.qml'
    body = sheet.read_text().rstrip()
    check(body.endswith('}'), 'missing assistant root')
    sheet.write_text(body[:-1] + """
    readonly property bool sawBusy: visible && !busy && feedback === "本机模型正在使用中，请稍后重试"
    onSawBusyChanged: if(sawBusy)console.warn("TEST-CONTENTION busy")
    readonly property bool sawPair: visible && busy && pid>0 && reviewed===pid
    onSawPairChanged: if(sawPair)console.warn("TEST-CONTENTION pair", task)
    readonly property bool idleAgain: !busy && !windowActions.hosting && windowActions.canHost && !visible
    onIdleAgainChanged: if(idleAgain)console.warn("TEST-CONTENTION idle")
    readonly property bool pendingStudio: desk.wishes.networkJob
    onPendingStudioChanged: console.warn("TEST-CONTENTION", pendingStudio ? "studio-start" : "studio-end")
}
""")

    # The test socket receives only a constant readiness marker from the
    # isolated model, along with its credentials attached by the kernel.
    runner = tools / 'local_wish.py'
    original = runner.read_bytes()
    entry = b'        os.execve(args[0], args, {"LANG": "C"})'
    check(original.count(entry) == 1, 'unexpected model bootstrap')
    runner.write_bytes(original.replace(entry, b"""        import socket
        ready = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        ready.connect(str(Path(__file__).with_name("ready")))
        os.dup2(ready.fileno(), 2)
""" + entry))
    worker = tools / 'studio.mjs'
    code = worker.read_text()
    output = "const send = frame => process.stdout.write(JSON.stringify(frame)+'\\n')"
    check(code.count(output) == 1, 'unexpected studio adapter')
    worker.write_text(code.replace(output, """import {writeSync} from 'node:fs'
let first = true
const send = frame => {
  if (first && frame.surfaceUpdate) {
    first = false
    writeSync(2, 'qwen-ready')
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,24000)
  }
  return process.stdout.write(JSON.stringify(frame)+'\\n')
}"""))

    # Record interpreter dispatches, not inputs or model output. exec keeps
    # the real host's PPid and replaces this shim with the original interpreter.
    shim = work / 'python'
    shim.write_text(f"""#!/usr/bin/python3 -IB
import os,sys
from pathlib import Path
python={os.environ['TANDEM_AGENT_PYTHON']!r}
if len(sys.argv)>2 and sys.argv[2].endswith('/tools/tandem_host.py'):
    with Path(__file__).with_name('starts').open('a') as out:
        print(os.getpid(),file=out)
os.execv(python,[python,*sys.argv[1:]])
""")
    shim.chmod(0o700)
    return app, shim


def run(stack, work):
    movie = None
    if os.environ.get('CONTENTION_MOVIE'):
        from private_record import Recorder
        destination = Path(os.environ['CONTENTION_MOVIE'])
        check(destination.is_absolute() and not destination.exists(), 'choose a new absolute recording path')
        movie = Recorder(destination)
    app, shim = prepare(work)
    pointer = seat['connect_pointer']()
    stack.callback(pointer.close)
    chord = seat['keyboard'](stack, pointer)
    ipc, = RUNTIME.glob('sway-ipc.*.sock')
    sp.run(['dbus-send', '--session', '--print-reply', '--dest=org.freedesktop.login1',
            '/session', 'org.tandem.Test.SetState', 'string:active'], stdout=sp.DEVNULL,
           check=True, timeout=4)
    ready = stack.enter_context(socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM))
    ready.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
    ready.bind(str(app / 'tools/ready'))
    ready.settimeout(38)
    created = watch_runtime(stack)
    check(not list(RUNTIME.glob('ta-*')), 'unexpected existing broker')
    starts = work / 'starts'
    trace = work / 'trace'
    env = {k: os.environ[k] for k in (
        'PATH', 'LANG', 'TANDEM_QT_RUNTIME', 'LD_LIBRARY_PATH', 'XKB_CONFIG_ROOT',
        'QT_QUICK_BACKEND', 'DBUS_SESSION_BUS_ADDRESS', 'DBUS_SYSTEM_BUS_ADDRESS', 'XDG_DATA_DIRS',
        'HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_RUNTIME_DIR', 'WAYLAND_DISPLAY',
        'TANDEM_AGENT_NODE', 'TANDEM_AGENT_MODEL_DIR'
    ) if k in os.environ}
    env.update(TANDEM_AGENT_PYTHON=str(shim), QT_QPA_PLATFORM='wayland',
               TANDEM_INDEX_MODE='embedded', GIO_USE_VFS='local')
    if movie:
        env.pop('QT_QUICK_BACKEND', None)
        env['LIBGL_ALWAYS_SOFTWARE'] = '1'
    motion = [] if movie else ['--reduced-motion']
    out = stack.enter_context(trace.open('xb'))
    qt = stack.enter_context(sp.Popen([app / 'tools/local-assistant', '--studio', '--no-weather',
                                      '--' + THEME, *motion], env=env, stdin=sp.DEVNULL,
                                     stdout=sp.DEVNULL, stderr=out))

    def shutdown():
        if qt.poll() is None:
            qt.terminate()
            qt.wait(timeout=6)

    stack.callback(shutdown)

    def count(label):
        check(qt.poll() is None, 'test desktop exited')
        return trace.read_text(errors='replace').count('TEST-CONTENTION ' + label)

    def mapped():
        tree = json.loads(sp.check_output(['swaymsg', '-s', ipc, '-rt', 'get_tree'], timeout=3))

        def match(obj):
            return obj.get('pid') == qt.pid or any(match(c) for c in obj['nodes'] + obj['floating_nodes'])
        return match(tree)

    def click(x, y):
        pointer.click(x, y)
        sleep(.78 if movie else .4)

    def highlight(event):
        if movie:
            print('MARK', event, round(monotonic()-began, 2), flush=True)
            with destination.with_name(destination.stem+'-'+event+'.png').open('xb') as shot:
                sp.run(['grim','-'], check=True, stdout=shot, timeout=5)
            sleep(2.2)

    def ask():
        chord(4 | 1, 37)  # Ctrl+Shift+K
        click(499, 236)    # Status suggestion
        click(943, 184)    # Analyze

    def refused():
        check(not starts.exists(), 'assistant interpreter dispatched for a busy request')
        check(not count('pair') and not created() and not list(RUNTIME.glob('ta-*')),
              'a busy request reached pairing or created a grant')

    wait(mapped, 'private Qt desktop', 15)
    sleep(1.2)
    if movie:
        stack.callback(movie.finish)
        began = monotonic()
        movie.start()
        sleep(1)
    click(574, 743)  # Notes
    click(490, 743)  # Files
    click(657, 743)  # Studio
    click(465, 425)  # Synthetic travel list
    click(1056, 361)
    wait(lambda: count('studio-start') == 1, 'Studio request')
    n = struct.calcsize('3i')
    marker, ancillary, flags, _ = ready.recvmsg(32, socket.CMSG_SPACE(n))
    check(not flags and marker == b'qwen-ready' and len(ancillary) == 1, 'missing real model marker')
    level, kind, data = ancillary[0]
    check(level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS, 'missing worker credentials')
    pid, uid, gid = struct.unpack('3i', data)
    check(uid == os.getuid() and gid == os.getgid() and pid > 1, 'unexpected model sender')
    model = os.pidfd_open(pid)
    stack.callback(os.close, model)
    proc = Path('/proc') / str(pid)
    check((proc / 'exe').samefile(env['TANDEM_AGENT_NODE'])
          and (proc / 'root/app/studio.mjs').samefile(app / 'tools/studio.mjs'),
          'unexpected Node or adapter identity')
    weights = Path(env['TANDEM_AGENT_MODEL_DIR']) / 'Qwen3-0.6B-Q4_K_M.gguf'
    check(occupied() and occupied(weights), 'live model did not hold both locks')
    ask()
    wait(lambda: count('busy') == 1, 'visible busy feedback', 3)
    highlight('busy')
    check(not select.select([model], [], [], 0)[0] and not count('studio-end'), 'model already exited')
    refused()
    print('PASS real Studio model active, Ctrl+Shift+K refused, zero host starts and broker roots', flush=True)

    chord(0, 1)  # Escape the assistant sheet
    if movie:
        sleep(.7)
    click(1056, 361)  # Same Studio button now stops generation
    wait(lambda: count('studio-end') == 1, 'local cancellation')
    check(select.select([model], [], [], 5)[0], 'Studio worker did not exit')
    wait(lambda: not occupied() and not occupied(weights), 'release of both inference locks')
    sleep(1)
    refused()
    print('PASS Studio cancellation reaped Node without replaying the old command', flush=True)

    idle = count('idle')
    ask()
    wait(lambda: count('pair status') == 1, 'fresh assistant pairing', 38)
    highlight('pair')
    check(not occupied() and not occupied(weights), 'model lock still held while waiting for human approval')
    check(starts.read_text().count('\n') == 1 and created() == 1
          and len(list(RUNTIME.glob('ta-*'))) == 1, 'expected exactly one fresh host and broker')
    host = os.pidfd_open(int(starts.read_text()))
    stack.callback(os.close, host)
    click(820, 269)  # Cancel pairing. Never click Allow.
    check(select.select([host], [], [], 6)[0], 'pairing cancellation did not reap host')
    wait(lambda: count('idle') > idle and not list(RUNTIME.glob('ta-*')), 'grant removal')
    check(created() == 1 and count('pair') == 1 and starts.read_text().count('\n') == 1,
          'unexpected re-dispatch')
    print('PASS one manual retry reached status pairing, cancel removed the only broker root', flush=True)
    if movie:
        sleep(1.5)


if __name__ == '__main__':
    check(os.environ.get('TANDEM_WINDOW_TEST') == 'isolated' and os.environ.get('DBUS_SESSION_BUS_ADDRESS')
          and THEME in ('light', 'dark')
          and os.environ.get('DBUS_SYSTEM_BUS_ADDRESS') == os.environ['DBUS_SESSION_BUS_ADDRESS']
          and RUNTIME.parent.name.startswith('td-win.') and RUNTIME.parent.parent == Path('/tmp')
          and RUNTIME.resolve() == RUNTIME and RUNTIME.parent.stat().st_uid == os.getuid()
          and not RUNTIME.parent.stat().st_mode & 0o077 and Path.home() == RUNTIME.parent / 'home',
          'only run via tests/window-actions.sh local-contention')
    os.umask(0o077)
    print('Private Sway, theme', THEME, flush=True)
    with tempfile.TemporaryDirectory(dir=RUNTIME.parent, prefix='contention-') as tmp, ExitStack() as stack:
        run(stack, Path(tmp))
