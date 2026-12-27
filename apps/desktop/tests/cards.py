#!/usr/bin/env python3
"""Exercise desktop cards through the native Qt window at 1440x810."""
import argparse
import json
from pathlib import Path
import subprocess
import time
import os
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--output", type=Path)
parser.add_argument("--dark", action="store_true")
options = parser.parse_args()
if options.output:
    options.output.mkdir(parents=True, exist_ok=True)
root = Path(__file__).resolve().parents[1]
profile = tempfile.TemporaryDirectory()

def start():
    command = [str(root/"run.sh"), "--inspect", "--offline", "--reduced-motion", "--dark" if options.dark else "--light"]
    return subprocess.Popen(command, env=dict(os.environ, XDG_CONFIG_HOME=profile.name),
                            text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE)

def issue(action, **kwargs):
    app.stdin.write(json.dumps(dict(action=action, **kwargs))+"\n")
    app.stdin.flush()
    if action != "quit":
        line = app.stdout.readline()
        assert line, app.poll()
        return json.loads(line)

def point(name):
    for obj, label, x, y, *_ in reversed(issue("items")):
        if obj == name or label == name:
            return x, y
    raise AssertionError((name, [item[0] for item in issue("items") if item[0]], issue("state")))

def wait_visible(name, timeout=6):
    deadline = time.monotonic()+timeout
    while time.monotonic() < deadline:
        if any(item[0] == name for item in issue("items")):
            return
        time.sleep(.08)
    raise AssertionError(("not visible", name, issue("state")))

def click(name, right=False):
    x, y = name if isinstance(name, tuple) else point(name)
    for action in ("move", "press", "release"):
        issue(action, x=x, y=y, right=right)
        time.sleep(.025)
    time.sleep(.13)
    if name == "widgetsClose":
        assert not issue("state")["widgets"], "Widget sheet did not close"

def check_hidden():
    assert not any(row[0].startswith("widget-") for row in issue("items"))
    assert point("desktop-icon-design")[0] < 120
    assert point("desktop-icon-local")[0] < 120

def capture(name):
    if options.output:
        target = options.output / (name + ("-dark" if options.dark else "-light") + ".png")
        issue("capture", file=str(target.resolve()))

def close():
    if app.poll() is None:
        issue("quit")
        assert app.wait(timeout=4) == 0

app = start()
try:
    time.sleep(.55)
    check_hidden()
    click((760, 410), right=True)
    click("显示桌面小组件")
    point("widget-weather")
    assert point("desktop-icon-design")[0] > 1200
    click("menu-view")
    click("隐藏桌面小组件")
    check_hidden()
    click("menu-desk")
    click("编辑小组件…")
    click("widgetsClose")
    click("widget-weather", right=True)
    click("编辑小组件…")
    capture("catalogue")
    for name in ("world", "focus", "battery", "media", "storage", "cpu", "gpu", "memory", "activity", "clipboard"):
        click("switch-"+name)
    click("widgetsClose")
    issue("move", x=811, y=750)
    capture("dashboard")
    click("widget-memory")
    point("内存")
    close_point = point("widgetsClose")
    wait_visible("history-memory")
    wait_visible("history-cpu")
    assert point("widgetsClose") == close_point, "Sampling moved the close button"
    capture("history")
    click("widgetsClose")
    click("focusToggle")
    point("暂停")
    click("widget-world", right=True)
    click("stackPicker")
    click("stackAdd-weather")
    click("stackSmart")
    click("stackUp-weather")
    capture("stack")
    click("widgetsClose")
    click("widget-world", right=True)
    click("stackEdit")
    click("stackSplit")
    point("widget-weather")
    click("widget-focus", right=True)
    click("widgetPop")
    time.sleep(.4)
    assert issue("state")["active"] == "card:focus"
    capture("timer-window")
    click("focusReset")
    click("cardPin")
    time.sleep(.4)
    point("widget-focus")
    click("widget-clipboard")
    click("clipboardEnable")
    point("关闭并清空")
    click("widgetsClose")
    close()
    app = start()
    time.sleep(.5)
    point("widget-focus")
    click("widget-clipboard")
    point("本次开启记录")
    click("widgetsClose")
    pins = issue("state")["cards"]
    click("menu-view")
    click("隐藏桌面小组件")
    close()
    app = start()
    time.sleep(.55)
    check_hidden()
    assert issue("state")["cards"] == pins
    click("menu-view")
    click("显示桌面小组件")
    point("widget-focus")
    print("PASS: catalogue, focus, stacking, reorder, split, window conversion, persistence and session-only clipboard.")
finally:
    close()
