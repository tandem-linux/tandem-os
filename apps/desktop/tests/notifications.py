"""Run /usr/bin/python3 -IB tests/notifications.py after building the desktop."""
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import time

sender = runpy.run_path(str(Path(__file__).with_name("notify-action.py")))
connect, call, post, pump, GLib = (sender[key] for key in ("connect", "call", "post", "pump", "GLib"))


def exercise(desktop, address):
    def run(action="state", **fields):
        desktop.stdin.write(json.dumps(dict(action=action, **fields)) + "\n")
        desktop.stdin.flush()
        return json.loads(desktop.stdout.readline())

    def find(name):
        return next((item for item in run("items") if item[0] == name), None)

    def wait(condition, limit=4):
        until = time.monotonic() + limit
        while time.monotonic() < until:
            pump()
            result = condition()
            if result:
                return result
            time.sleep(.025)
        raise AssertionError((run(), events, observer, [i for i in run("items") if "action-" in i[0]]))

    def tap(name):
        x, y = wait(lambda: find(name))[2:4]
        # Menu-bar slots are rebuilt when the first/last notification arrives.
        time.sleep(.05)
        x, y = wait(lambda: find(name))[2:4]
        for op in ["move", "press", "release"]:
            run(op, x=x, y=y)
        time.sleep(.08)

    def received(*expected):
        wait(lambda: len(events) >= len(expected))
        assert events == list(expected), events
        assert not observer, observer
        events.clear()

    def invoked(number, key):
        received(("ActionInvoked", number, key), ("NotificationClosed", number, 2))

    bus, events = connect(address)
    spy, observer = connect(address)
    wait(lambda: run()["service"])
    assert {"actions", "body"} <= set(call(bus, "GetCapabilities")[0])
    number = post(bus)
    tap("banner-action-1")
    invoked(number, "later")
    number = post(bus)
    tap("banner-body")
    invoked(number, "default")

    # Same ID, same label, different key. A held press must not transfer.
    number = post(bus)
    x, y = wait(lambda: find("banner-action-0"))[2:4]
    run("press", x=x, y=y)
    assert post(bus, ["new", "查看清单", "next", "稍后提醒"], number) == number
    time.sleep(.05)
    run("release", x=x, y=y)
    tap("banner-action-0")
    invoked(number, "new")
    print("PASS default, explicit, targeted callbacks and in-flight replacement")

    number = post(bus, hints={"resident": GLib.Variant("b", True)})
    tap("banner-action-0")
    received(("ActionInvoked", number, "open"))
    tap("status-bell")
    tap("notice-action-0-1")
    received(("ActionInvoked", number, "later"))
    tap("dismiss-0")
    received(("NotificationClosed", number, 2))
    tap("quietMode")
    tap("status-bell")
    number = post(bus, ["open", "<b>纯文本</b>"])
    assert not find("banner-body")
    tap("status-bell")
    assert wait(lambda: find("notice-action-0-0"))[1] == "<b>纯文本</b>"
    tap("notice-action-0-0")
    invoked(number, "open")
    tap("quietMode")

    number = post(bus, hints={"value": GLib.Variant("i", 42)})
    tap("activity-action-0-0")
    invoked(number, "open")
    number = post(bus, timeout=350)
    wait(lambda: find("notice-action-0-0"))
    received(("NotificationClosed", number, 1))
    assert find("notice-0") and not find("notice-action-0-0")
    tap("notice-0")
    assert not events
    tap("noticeClear")
    print("PASS resident, quiet mode, plain text, progress and expired history")

    number = post(bus)
    assert post(spy, ["bad"], number) != number
    call(bus, "CloseNotification", GLib.Variant("(u)", (number,)))
    received(("NotificationClosed", number, 3))
    assert not find("notice-action-0-0")
    tap("noticeClear")
    wait(lambda: observer)
    observer.clear()
    temporary, _ = connect(address)
    post(temporary)
    wait(lambda: find("notice-action-0-0"))
    temporary.close_sync(None)
    wait(lambda: not find("notice-action-0-0"))
    assert find("notice-0")
    tap("noticeClear")
    tap("status-bell")
    number = post(bus)
    wait(lambda: find("banner-action-0"))
    # No real lock service exists on either private bus. Even an unsuccessful
    # lock request must revoke old buttons rather than reusing a pending click.
    assert not run()["devices"]["locker"]
    run("key", key=76, mod=0x0c000000)
    wait(lambda: not find("banner-action-0"))
    tap("status-bell")
    assert find("notice-0") and not find("notice-action-0-0")
    tap("dismiss-0")
    received(("NotificationClosed", number, 2))
    print("PASS sender ownership, close, disconnect, malformed input and lock intent")


with tempfile.TemporaryDirectory(prefix="tandem-notices-") as tmp:
    env = dict(HOME=tmp, PATH="/usr/bin:/bin", XDG_CONFIG_HOME=tmp, XDG_RUNTIME_DIR=tmp,
               LANG="C.UTF-8", QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
               QT_SCALE_FACTOR=".56", QML_DISABLE_DISK_CACHE="1", PULSE_SERVER="unix:"+tmp+"/pulse")
    daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"],
                              env=env, stdout=subprocess.PIPE, text=True)
    try:
        address = daemon.stdout.readline().strip()
        assert address.startswith("unix:")
        env.update(DBUS_SESSION_BUS_ADDRESS=address, DBUS_SYSTEM_BUS_ADDRESS=address)
        root = Path(__file__).resolve().parents[1]
        desktop = subprocess.Popen([root/"tandem-os", "--notifications", "--offline", "--fresh",
                                    "--inspect", "--reduced-motion"], env=env, cwd=tmp,
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        try:
            exercise(desktop, address)
        finally:
            if desktop.poll() is None:
                desktop.communicate('{"action":"quit"}\n', timeout=5)
    finally:
        daemon.terminate()
        daemon.wait(4)
