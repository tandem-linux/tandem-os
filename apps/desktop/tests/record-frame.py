"""Capture real compositor frames, UI state and pointer on an isolated output."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from private_record import Recorder
import time
from zipfile import ZipFile

from headless_pointer import connect_pointer

theme, destination = sys.argv[1:]
dest = Path(destination)
root = Path(os.environ["XDG_RUNTIME_DIR"]).parent
home = Path.home()
assert __debug__ and root.name.startswith("td-review.") and root.parent == Path("/tmp")
assert home == root / "home" and os.environ["DBUS_SYSTEM_BUS_ADDRESS"] == os.environ["DBUS_SESSION_BUS_ADDRESS"]
assert theme in ("light", "dark")
pointer = connect_pointer(width=1440, height=810)
for name in ["品牌素材", "旅行资料", "设计项目"]:
    (home / name).mkdir()
for palette, name in [("light", "白崖海岸"), ("dark", "蓝调时刻")]:
    shutil.copyfile(f"assets/wallpaper-{palette}.jpg", home / (name + ".jpg"))
for key, name in [("form", "构成练习"), ("wave", "涟漪"), ("dawn", "东方日出")]:
    sp.run(["inkscape", f"tests/art/{key}.svg", "--export-width=820",
            "--export-filename=" + str(home / (name + ".png"))], check=True, capture_output=True)
(home / "拍摄清单.md").write_text("海岸拍摄计划\n\n记忆卡 / 三脚架 / 防风外套")
with ZipFile(home / '图标资源.zip', 'w') as z:
    z.write('assets/icons/settings.png', 'settings.png')


def run(action="state", **args):
    proc.stdin.write(json.dumps(dict(action=action, **args)) + "\n")
    proc.stdin.flush()
    if action != "quit":
        return json.loads(proc.stdout.readline())


def find(name):
    for _ in range(20):
        for obj, label, x, y, *_ in reversed(run("items")):
            if name in (obj, label) and x > 0 and y > 0:
                return x, y
        time.sleep(.1)
    raise AssertionError((name, run()))


pos = (1130, 660)


def move(x, y, duration=.36):
    global pos
    start = time.monotonic()
    while True:
        t = min(1, (time.monotonic() - start) / duration)
        k = t * t * (3 - 2 * t)
        pointer.move(round(pos[0] + (x-pos[0])*k), round(pos[1] + (y-pos[1])*k))
        if t >= 1:
            break
        time.sleep(.015)
    pos = x, y
    time.sleep(.12)


def click(name, delay=.65):
    move(*find(name))
    pointer.press()
    time.sleep(.1)
    pointer.release()
    time.sleep(delay)


def shot(name, **expected):
    time.sleep(.3)
    state = run()
    print(name, state["active"], state["menu"], flush=True)
    assert all(state[k] == v for k,v in expected.items()), (name, state)
    sp.run(["grim", "-l", "5", dest / f"{name}-{theme}.png"], check=True, timeout=5)


worker = Recorder(dest / f"windows-{theme}.mp4")
with sp.Popen(["./run.sh", "--inspect", "--fresh", "--offline", "--"+theme],
              stdin=sp.PIPE, stdout=sp.PIPE, text=True) as proc:
    try:
        run()
        time.sleep(1.0)
        pointer.move(*pos)
        worker.start()
        time.sleep(.8)
        click("dock-settings", 1.1)
        shot("settings", active="settings")
        x, y = find("settings-title")
        move(x, y)
        pointer.press()
        time.sleep(.14)
        move(x-190, y+38, .82)
        pointer.release()
        time.sleep(.4)
        click("settings-layout")
        shot("layout", menu="layout")
        click("layout-option-1", .9)
        assert next(f for f in run()["frames"] if f[0]=="settings")[8] == "right"
        click("settings-minimize", 1)
        click("dock-files", 1)
        shot("files", active="files")
        for name in ["白崖海岸.jpg", "东方日出.png", "蓝调时刻.jpg"]:
            click("fm-entry-0-"+name, .25)
            run("key", key=32)
            time.sleep(.95)
            assert run()["files"]["overlay"] == "quick"
            run("key", key=0x01000000)
            time.sleep(.35)
        click("fm-side-used", .9)
        assert run()["files"]["shown"] == 3
        shot("recent", active="files")
        click("files-minimize", 1)
        click("dock-studio")
        click("旅行清单")
        click("studioSubmit", 2.0)
        assert run()["active"].startswith("generated:")
        shot("wish")
        click(run()["active"] + "-layout")
        click("layout-option-0")
        click("dock-settings", 1.3)
        shot("split", active="settings")
        time.sleep(1.1)
    finally:
        worker.finish()
        pointer.close()
        if proc.poll() is None:
            run("quit")
            proc.wait(timeout=8)
