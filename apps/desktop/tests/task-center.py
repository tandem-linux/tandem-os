#!/usr/bin/env python3
"""Exercise Qt, the private Rust ACI manager, real OCR and the persistent notebook."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import subprocess as sp
import tempfile
import time

from activation import Activation
from task_outputs import check_outputs
from task_selection import check_manual_selection, check_selection
from task_rename import check_rename
from task_move import check_move
from task_handoff import check_handoff
from task_review_copy import review_bundle
from task_reminder import check_reminders
from task_followup import check_followup
from task_notes import check_notes

BASE = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--bundle", type=Path, default=BASE)
parser.add_argument("--theme", choices=("light", "dark"), default="light")
parser.add_argument("--service", action="store_true")
parser.add_argument("--output", type=Path)
parser.add_argument("--fixture", type=Path, help="Prebuilt workers/semantic/screen-fixture.cpp")
args = parser.parse_args()
bundle = args.bundle.resolve()
if args.output:
    args.output.mkdir(exist_ok=True, parents=True)
profile = tempfile.TemporaryDirectory(prefix="td-task-", dir="/tmp")
base = Path(profile.name)
home = base / "Pictures"
runtime = base / "run"
home.mkdir()
runtime.mkdir(mode=0o700)
env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(base/"config"),
           XDG_CACHE_HOME=str(base/"cache"), XDG_DATA_HOME=str(base/"data"),
           XDG_STATE_HOME=str(base/"state"), XDG_RUNTIME_DIR=str(runtime),
           QT_SCALE_FACTOR="1", QT_AUTO_SCREEN_SCALE_FACTOR="0", QML_DISABLE_DISK_CACHE="1",
           TANDEM_INDEX_MODE="service" if args.service else "embedded")
if env.get("WAYLAND_DISPLAY", "").startswith("wayland-"):
    env["WAYLAND_DISPLAY"] = str(Path(os.environ["XDG_RUNTIME_DIR"])/env["WAYLAND_DISPLAY"])
for key in ("TANDEM_SEMANTIC_DIR", "TANDEM_WISH_URL", "TANDEM_SEMANTIC_WORKER"):
    env.pop(key, None)
env.setdefault("QT_QPA_PLATFORM", "offscreen")
if env["QT_QPA_PLATFORM"] == "offscreen":
    env.update(QT_QUICK_BACKEND="software", QT_SCALE_FACTOR="0.5")
app = service = None
notes_only = env.get("TANDEM_WINDOW_TEST") == "isolated" and env.get("TANDEM_TEST_NOTES_ONLY") == "1"


def render():
    fixture = args.fixture or base/"fixture"
    if not args.fixture:
        flags = sp.check_output(["pkg-config", "--cflags", "--libs", "Qt6Gui", "Qt6Core"], text=True)
        sp.run(["c++", "-std=c++17", "-fPIC", BASE.parents[1]/"workers/semantic/screen-fixture.cpp",
                "-o", fixture, *flags.split()], check=True)
    sp.run([fixture, home], input="差旅报销  上海出差交通费\n差旅报销  北京会议住宿费\n园艺日记  盆栽换土\n",
           env=dict(env, QT_QPA_PLATFORM="offscreen"), text=True, check=True)
    for n in range(1, 4):
        epoch = time.time()-n*86400
        os.utime(home/f"{n:02}.png", (epoch, epoch))
    (home/"差旅报销.txt").write_text("never include this document")
    (home/"差旅报销.png").symlink_to(home/"03.png")


def start():
    global app
    app = sp.Popen([bundle/"run.sh", "--offline", "--inspect", "--"+args.theme],
                   env=env, stdin=sp.PIPE, stdout=sp.PIPE, text=True)
    wait(lambda: find("task-center-launch"), 9)
    if env.get("TANDEM_WINDOW_TEST") == "isolated" and env["QT_QPA_PLATFORM"] == "wayland":
        # The inspector can see QML before the restarted desktop has keyboard focus.
        socket, = Path(os.environ["XDG_RUNTIME_DIR"]).glob("sway-ipc.*.sock")

        def focused(node):
            return (node.get("focused") and node.get("pid") == app.pid or
                    any(focused(child) for child in node["nodes"] + node["floating_nodes"]))

        def ready():
            tree = sp.check_output(["swaymsg", "-s", socket, "-rt", "get_tree"], timeout=4)
            return focused(json.loads(tree))

        wait(ready, 9)
    time.sleep(.95)


def run(action="state", **data):
    app.stdin.write(json.dumps(dict(action=action, **data))+"\n")
    app.stdin.flush()
    if action != "quit":
        assert select.select([app.stdout], [], [], 10)[0], "Qt did not respond"
        line = app.stdout.readline()
        assert line, app.poll()
        return json.loads(line)


def stop():
    if app and app.poll() is None:
        run("quit")
        assert app.wait(timeout=8) == 0


def find(name):
    return next((row for row in reversed(run("items")) if name in row[:2]), None)


def wait(condition, timeout=8):
    until = time.monotonic()+timeout
    while time.monotonic() < until:
        value = condition()
        if value:
            return value
        time.sleep(.08)
    if args.output:
        run("capture", file=str((args.output/("failure-"+args.theme+".png")).resolve()))
    raise AssertionError((run().get("files"), [item[:2] for item in run("items")][-30:]))


def tap(name):
    # Loading a different panel can move the target between QML layout passes.
    def settled():
        first = find(name)
        if first:
            time.sleep(.09)
            if first == find(name):
                return first
    x, y = wait(settled)[2:4]
    for op in ("move", "press", "release"):
        state = run(op, x=x, y=y)
        time.sleep(.025)
    if os.getenv("TANDEM_TASK_TRACE"):
        print(name, x, y, state["panel"], state["focus"], flush=True)
    time.sleep(.12)


def capture(name):
    if args.output:
        path = (args.output/(name+"-"+args.theme+".png")).resolve()
        time.sleep(.2)
        run("capture", file=str(path))
        assert path.stat().st_size > 10000


def search(prompt="帮我找出这个目录里所有和差旅报销有关的截图，按日期整理，生成一篇带原图引用的手记。"):
    tap("task-center-launch")
    tap("task-prompt")
    run("text", text=prompt)
    tap("task-submit")
    wait(lambda: find("task-authorize"))
    assert not find("task-item-0")
    tap("task-authorize")


def photos():
    return {f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in home.glob("0*.png")}


def sleep_fixture(on):
    assert env.get("TANDEM_WINDOW_TEST") == "isolated"
    assert env["DBUS_SESSION_BUS_ADDRESS"] == env["DBUS_SYSTEM_BUS_ADDRESS"]
    sp.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
            "/session", "org.tandem.Test.SetPower", "string:sleep-"+("on" if on else "off")],
           check=True, stdout=sp.DEVNULL, timeout=4, env=env)


def exercise():
    if notes_only:
        return check_notes(run, tap, find, wait, capture, start, stop, sleep_fixture, home)
    if env.get("TANDEM_WINDOW_TEST")=="isolated" and env.get("TANDEM_TEST_REMINDERS_ONLY")=="1":
        return check_reminders(run, tap, find, wait, capture, start, stop, sleep_fixture, home)
    tap("task-center-launch")
    tap("task-configure")
    time.sleep(.45)
    wait(lambda: run()["files"].get("indexOnline"))
    wait(lambda: run()["files"].get("overlay") == "index")
    manual_only = env.get("TANDEM_TEST_MANUAL_ONLY") == "1"
    if env.get("TANDEM_WINDOW_TEST") != "isolated" or manual_only:
        check_manual_selection(run, tap, find, wait, home, capture)
        if manual_only:
            return
    def settled():
        pos = find("fm-ocr")
        time.sleep(.38)
        return pos and pos == find("fm-ocr") and pos[3] < 650

    wait(settled)
    tap("fm-use-folder")
    tap("fm-ocr")
    wait(lambda: find("图片文字已选"))
    tap("fm-accept")
    wait(lambda: run()["files"]["ocr"])
    wait(lambda: run()["files"]["ocr"] and not run()["files"]["indexBusy"]
         and run()["files"]["indexed"] >= 4, 60)
    assert run()["files"]["indexRemote"] == args.service
    original = photos()
    if env.get("TANDEM_WINDOW_TEST") == "isolated":
        if env.get("TANDEM_TEST_FOLLOWUP_ONLY") == "1" or env.get("TANDEM_TEST_SAVE_COPY") == "1":
            assert env["DBUS_SESSION_BUS_ADDRESS"] == env["DBUS_SYSTEM_BUS_ADDRESS"]
            sp.run(["dbus-send","--session","--print-reply","--dest=org.freedesktop.login1",
                    "/session","org.tandem.Test.SetState","string:active"],
                   check=True,stdout=sp.DEVNULL,timeout=4,env=env)
        if env.get("TANDEM_TEST_FOLLOWUP_ONLY") == "1":
            check_followup(run, tap, find, wait, capture, start, stop, search, home)
            assert photos() == original
            return
        if os.environ.get("TANDEM_TEST_HANDOFF_ONLY") == "1":
            check_handoff(run, tap, find, wait, capture, start, stop, base/"data"/"tandem-inbox")
            assert photos() == original
            return
        check_rename(run, tap, find, wait, home, capture, sleep_fixture)
        check_move(run, tap, find, wait, home, capture)
        if os.environ.get("TANDEM_TEST_RENAME_ONLY") == "1":
            return
    check_selection(run, tap, find, wait, home, capture)

    search("查找蓝色鲸鱼标本的截图")
    wait(lambda: find("task-submit"), 18)
    assert not find("task-item-0") and not find("task-undo")
    tap("task-close")

    search("查找01.png的图片，整理成手记")
    tap("task-preview")
    excerpt = find("task-body")[1]
    assert "01.png" in excerpt and "报销" in excerpt and "02.png" not in excerpt, excerpt
    tap("task-close")
    print("PASS OCR excerpt retained on filename match", flush=True)

    if env.get("TANDEM_WINDOW_TEST") == "isolated":
        search()
        tap("task-preview")
        wait(lambda: find("task-save"))
        sleep_fixture(True)
        try:
            wait(lambda: not run()["panel"])
        finally:
            sleep_fixture(False)
        time.sleep(.5)
        tap("task-center-launch")
        assert not find("task-save") and not find("task-undo") and not find("task-item-0")
        assert photos() == original
        tap("task-close")
        print("PASS sleep invalidates the live review, waking cannot restore consent", flush=True)

    search()
    wait(lambda: find("task-item-1"), 18)
    assert not find("task-item-2") and find("02.png")[3] < find("01.png")[3]
    capture("review")
    tap("task-select-all")
    assert not find("task-preview")
    tap("task-item-1")
    tap("task-preview")
    assert "01.png" in find("task-body")[1] and "02.png" not in find("task-body")[1]
    tap("task-back")
    tap("task-item-0")
    tap("task-preview")
    assert "02.png" in find("task-body")[1]
    capture("draft")
    tap("task-save")
    wait(lambda: find("task-undo"), 14)
    capture("saved")
    print("PASS OCR-only matching, order, deselection, review, confirmed ACI write", flush=True)
    stop()
    start()
    tap("task-center-launch")
    tap("task-undo")
    wait(lambda: find("已移入废纸篓"), 15)
    assert not find("task-undo") and photos() == original
    tap("task-finish")

    search()
    tap("task-preview")
    tap("task-save")
    tap("task-open-note")
    wait(lambda: find("note-source-1"))
    time.sleep(.45)
    capture("note")
    tap("noteBody")
    run("text", text="手动补充")
    tap("task-center-launch")
    wait(lambda: find("已修改 · 保留手记"))
    assert not find("task-undo") and photos() == original
    tap("task-close")
    tap("note-source-0")
    wait(lambda: run()["active"] == "files" and str(home/"02.png") in run()["files"]["selected"])
    print("PASS restart and undo, manual edit preserved, source link, unchanged originals", flush=True)

    search()
    tap("task-preview")
    tap("task-save")
    tap("task-open-note")
    wait(lambda: find("note-review"))
    time.sleep(.45)
    tap("note-review")
    wait(lambda: find("wishCheck_source_1"))
    assert "02.png" in find("wishCheck_source_0")[1]
    tap("wishCheck_source_0")
    wait(lambda: "1/2" in find("note-review")[1])
    capture("checklist")
    stop()
    start()
    tap("task-center-launch")
    wait(lambda: find("已修改 · 保留手记"))
    assert not find("task-undo")
    tap("task-open-note")
    wait(lambda: find("note-review") and "1/2" in find("note-review")[1])
    assert photos() == original
    print("PASS local A2UI checklist, persistent progress and protected receipt", flush=True)

    check_outputs(run, tap, find, wait, search, start, stop, capture,
                  base/"data"/"tandem-inbox" if env.get("TANDEM_WINDOW_TEST") == "isolated" else None)
    check_recovery()
    assert photos() == original
    search("查找差旅报销截图")
    wait(lambda: find("task-item-1"))
    assert not find("task-preview")
    tap("task-close")
    search()
    tap("task-preview")
    # Deliberately replace one synthetic fixture after approval of the selection.
    shutil.copyfile(home/"03.png", base/"replacement.png")
    os.replace(base/"replacement.png", home/"02.png")
    tap("task-save")
    wait(lambda: find("所选原图或目录已更改，请重新查找"))
    assert not find("task-undo")
    print("PASS read-only search and refusal after same-name replacement", flush=True)


def check_recovery():
    # Reproduce a power loss between the two durable writes. Only change the
    # isolated fixture, while the sole QSettings writer is stopped.
    path = base / "config" / "tandem" / "desktop.ini"
    key = b"tandem.native.wishes.v1="
    previous, = [line for line in path.read_bytes().splitlines(True) if line.startswith(key)]
    handoff = env.get("TANDEM_WINDOW_TEST") == "isolated"
    search("找出差旅报销截图，整理成手记和核对清单" + ("，再把未完成项加入本机待办" if handoff else ""))
    wait(lambda: find("task-item-0") and find("task-item-1"), 15)
    assert not find("task-item-2")
    tap("task-preview")
    tap("task-save")
    wait(lambda: find("task-open-list") and find("task-open-note"), 15)
    stop()
    lines = path.read_bytes().splitlines(True)
    current, = [line for line in lines if line.startswith(key)]
    assert previous != current
    path.write_bytes(b"".join(previous if line == current else line for line in lines))
    start()
    tap("task-center-launch")
    wait(lambda: find("task-resume-list"))
    assert find("task-open-note") and not find("task-open-list")
    tap("task-resume-list")
    assert find("确认补建清单") and not find("task-output-both")
    capture("resume-list")
    tap("task-save")
    wait(lambda: find("撤销手记和清单"), 15)
    assert find("task-open-list") and find("task-open-note")
    if handoff:
        assert find("task-review-inbox") and not find("inbox-create")
    tap("task-undo")
    wait(lambda: find("已撤销手记和清单"), 15)
    tap("task-finish")
    print("PASS interrupted pair, restart, preview, separately approved continuation and undo", flush=True)


try:
    if (env.get("TANDEM_WINDOW_TEST") == "isolated" and
            env.get("TANDEM_TEST_HANDOFF_ONLY") == "1" and
            (env.get("TANDEM_TEST_REVIEW_COPY") == "1" or env.get("TANDEM_TEST_SAVE_COPY") == "1")):
        bundle = review_bundle(bundle, base, BASE.parents[1]/"services/aci/sdk/python")
    if not notes_only:
        render()
    if args.service and not notes_only:
        service = Activation(bundle, env, "run-indexd.sh", "index.sock", runtime)
        service.start()
    start()
    exercise()
finally:
    stop()
    if service:
        service.stop()
    profile.cleanup()
