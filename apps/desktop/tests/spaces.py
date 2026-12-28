#!/usr/bin/env python3
"""Exercise the actual desktop through the opt-in inspector, with a private profile."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

arg = argparse.ArgumentParser(description=__doc__)
arg.add_argument('theme', choices=['light', 'dark'], nargs='?', default='light')
arg.add_argument('--output', type=Path, help='Optional folder for PNGs')
arg.add_argument('--pointer', action='store_true', help='Use menus on seats without keyboard focus')
opts = arg.parse_args()
second = '桌面 2' if opts.pointer else '写作'
folder = '新建文件夹' if opts.pointer else '工作'
root = Path(__file__).resolve().parents[1]
profile = tempfile.TemporaryDirectory()
ctrl_alt = 0x0c000000
shift = 0x02000000
left, right = 0x01000012, 0x01000014
f3, enter, esc = 0x01000032, 0x01000004, 0x01000000


def start():
    global app
    app = subprocess.Popen(
        [str(root / 'run.sh'), '--inspect', '--offline', '--' + opts.theme],
        env=dict(os.environ, XDG_CONFIG_HOME=profile.name),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    time.sleep(.7)


def run(action='state', **kwargs):
    app.stdin.write(json.dumps(dict(action=action, **kwargs)) + '\n')
    app.stdin.flush()
    if action != 'quit':
        line = app.stdout.readline()
        if not line:
            raise RuntimeError(app.poll())
        return json.loads(line)


def stop():
    if app.poll() is None:
        run('quit')
        assert app.wait(timeout=5) == 0


def check(**test):
    state = run()
    assert all(state.get(k) == v for k, v in test.items()), (test, state)


def image(name):
    if opts.output:
        opts.output.mkdir(parents=True, exist_ok=True)
        fn = opts.output / (name + '-' + opts.theme + '.png')
        run('capture', file=str(fn.resolve()))
        assert fn.is_file()


def find(name):
    items = run('items')
    for key, label, x, y, *_ in reversed(items):
        if key == name or label == name:
            return x, y
    raise AssertionError((name, [i[0] for i in items if i[0]], run()))


def click(name, right_button=False):
    x, y = find(name)
    run('move', x=x, y=y)
    run('press', x=x, y=y, right=right_button)
    run('release', x=x, y=y, right=right_button)
    time.sleep(.32)


def drag(source, target):
    x, y = find(source)
    u, v = find(target)
    run('move', x=x, y=y)
    run('press', x=x, y=y)
    for i in range(1, 10):
        run('move', x=x+(u-x)*i/9, y=y+(v-y)*i/9, held=True)
        time.sleep(.02)
    run('release', x=u, y=v)
    time.sleep(.38)


def key(code, mod=0):
    run('key', key=code, mod=mod)
    time.sleep(.35)


start()
try:
    click('dock-files')
    click('dock-notes')
    click('dock-studio')
    click("status-overview") if opts.pointer else key(f3)
    check(panel='overview')
    drag('overview-notes', 'add-space')
    check(locations=[0, 1, 0], space=0)
    if not opts.pointer:
        click('rename-space-1')
        run('text', text=second)
        key(enter)
    check(spaces=['桌面 1', second])
    image('overview')
    click('space-1')
    click('overview-notes')
    check(active='notes', panel='', space=1)
    if opts.pointer:
        click('menu-window')
        click('上一个桌面')
    else:
        key(left, ctrl_alt)
    check(active='studio', space=0)
    if opts.pointer:
        click('menu-window')
        click('将窗口移到「桌面 2」')
    else:
        key(right, ctrl_alt | shift)
    check(active='studio', locations=[0, 1, 1], space=1)
    click('dock-files')
    check(active='files', space=0)
    drag('dock-notes', 'dock-files')
    order = ['launcher', 'notes', 'files', 'studio', 'settings']
    check(dockOrder=order)
    click('dock-launcher')
    drag('launch-notes', 'launch-files')
    find('folder-name')
    if not opts.pointer:
        run('text', text=folder)
        key(enter)
    image('folder')
    click('folder-back')
    find(folder)
    click("finder-close") if opts.pointer else key(esc)
    stop()
    start()
    check(active='files', space=0, spaces=['桌面 1', second], locations=[0, 1, 1], dockOrder=order)
    click('dock-launcher')
    click(folder)
    click('folder-remove-notes')
    find('launch-files')
    find('launch-notes')
    click("finder-close") if opts.pointer else key(esc)
    click('dock-files', True)
    click('恢复默认排列')
    check(dockOrder=['launcher', 'files', 'notes', 'studio', 'settings'])
    click("status-overview") if opts.pointer else key(f3)
    drag('overview-files', 'space-1')
    check(space=0, active='', locations=[1, 1, 1])
    click('remove-space-0')
    check(locations=[0, 0, 0], spaces=[second])
    click('space-0') if opts.pointer else key(enter)
    check(panel='')
    click("dock-studio")
    if opts.pointer:
        click("旅行清单")
    else:
        click("studioPrompt")
        run("text", text="做一个「向日葵」清单，包括车票、相机、薄外套")
    click("studioSubmit")
    time.sleep(1.4)
    generated = run()["active"]
    assert generated.startswith("generated:")
    # Trash is a Files location. Seven built-ins plus two generated
    # windows put the older one on page two, sorted by modification time.
    click("menu-wish")
    click("新建许愿窗口")
    click("旅行清单")
    click("studioSubmit")
    time.sleep(1.4)
    assert run()["active"].startswith("generated:") and run()["active"] != generated
    click("dock-launcher")
    assert all(obj != "launch-trash" for obj, *_ in run("items"))
    click("launcher-next")
    find("launch-" + generated)
    image("launcher-page2")
    if opts.pointer:
        click("launch-" + generated)
    else:
        click("launcher-prev")
        click("finderInput")
        run("text", text="向日葵")
        key(enter)
    check(active=generated, panel="")
    print('PASS desktop spaces, launcher, Dock and session restore', opts.theme)
finally:
    stop()
    profile.cleanup()
