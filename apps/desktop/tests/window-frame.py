#!/usr/bin/env python3
"""Exercise both variants of the shared title bar on an 800 px or wider desktop."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


def run(action="state", **fields):
    app.stdin.write(json.dumps(dict(action=action, **fields)) + "\n")
    app.stdin.flush()
    if action != "quit":
        line = app.stdout.readline()
        assert line, ("Inspector exited", app.poll())
        return json.loads(line)


def frame():
    return next(row for row in run()["frames"] if row[0] == current)


def items():
    # Inspector geometry is the scene-space centre and the local width/height.
    return {name: rect for name, _, *rect in run("items") if name}


def click(name):
    x, y = items()[name][:2]
    for event in ("move", "press", "release"):
        run(event, x=x, y=y)
    time.sleep(.08)


def double_click_title():
    x, y = items()[current + "-title"][:2]
    for event in ("move", "press", "release", "doubleClick", "release"):
        run(event, x=x, y=y)
    time.sleep(.08)


def drag(x, y, dx):
    run("move", x=x, y=y)
    run("press", x=x, y=y)
    for step in range(1, 6):
        run("move", x=x + dx * step / 5, y=y, held=True)
        time.sleep(.025)
    run("release", x=x + dx, y=y)
    time.sleep(.08)


def check_bar():
    controls = items()
    left, top, width = frame()[2:5]
    cx, cy, w, h = controls[current + "-titlebar"]
    assert w == width and abs(cx - left - w / 2) <= 1 and abs(cy - top - h / 2) <= 1
    edge = left
    names = [current + "-" + suffix for suffix in ("close", "minimize", "maximize", "title")]
    if current == "files":
        names.append("fm-search")
    elif current == "settings":
        assert h == (50 if width < 560 or frame()[5] < 370 else 54)
        assert abs(controls["settings-title"][0] - cx) <= 1
    names.append(current + "-layout")
    for name in names:
        x, y, w, _ = controls[name]
        assert abs(y - cy) <= 3, (name, y, cy)
        assert x - w / 2 >= edge - 1 and x + w / 2 <= left + width, (name, controls[name], edge)
        edge = x + w / 2
    assert controls[current + "-maximize"][0] < left + 100


def check_layout_button():
    initial = frame()[2:6]
    for index, mode in [(0, "left"), (1, "right"), (2, "max"), (4, "free")]:
        click(current + "-layout")
        assert run()["menu"] == "layout"
        click("layout-option-" + str(index))
        assert not run()["menu"] and frame()[8] == mode
        check_bar()
    assert frame()[2:6] == initial


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("theme", choices=["light", "dark"], nargs="?", default="light")
theme = parser.parse_args().theme
exe = Path(__file__).resolve().parents[1] / "run.sh"
with tempfile.TemporaryDirectory(prefix="tandem-frame-") as home:
    env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=home + "/config", XDG_DATA_HOME=home + "/data",
               XDG_CACHE_HOME=home + "/cache", TANDEM_INDEX_MODE="embedded", GIO_USE_VFS="local",
               QT_SCALE_FACTOR="1", QT_AUTO_SCREEN_SCALE_FACTOR="0")
    cmd = [str(exe), "--inspect", "--fresh", "--offline", "--reduced-motion", "--" + theme]
    with subprocess.Popen(cmd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as app:
        try:
            run()  # Wait for the inspector, then let the first fullscreen layout settle.
            time.sleep(.35)
            for current in ("files", "settings"):
                click("dock-" + current)
                assert run()["active"] == current
                check_bar()
                check_layout_button()
                if current == "files":
                    assert "fm-side-home" in items()
                    x, y, w, h = frame()[2:6]
                    drag(x + w - 2, y + h // 2, 560 - w)
                    assert frame()[4] == 560 and "fm-side-home" not in items()
                    check_bar()
                left = frame()[2]
                drag(*items()[current + "-title"][:2], 32)
                assert frame()[2] == left + 32
                saved = frame()[2:6]
                click(current + "-maximize")
                assert frame()[8] == "max"
                check_bar()
                click(current + "-maximize")
                assert frame()[8] == "free" and frame()[2:6] == saved
                double_click_title()
                assert frame()[8] == "max"
                double_click_title()
                assert frame()[8] == "free" and frame()[2:6] == saved
                click(current + "-minimize")
                assert frame()[6]
                click("dock-" + current)
                assert not frame()[6] and frame()[2:6] == saved
                click(current + "-close")
                assert not any(row[0] == current for row in run()["frames"])
        finally:
            if app.poll() is None:
                run("quit")
                assert app.wait(timeout=5) == 0
print("PASS B title, layout menu, tiling, compact controls, move, resize and restore", theme)
