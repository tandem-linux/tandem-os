#!/usr/bin/env python3
"""Native window and output shortcuts on a disposable, one-seat headless Sway."""
from contextlib import ExitStack, closing
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time

from headless_pointer import connect_pointer, private_key_events

app = Path(__file__).resolve().parents[1]
config = app.parents[1] / "platform/session/sway.conf"


def wait(read, label):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        result = read()
        if result:
            return result
        time.sleep(.08)
    raise AssertionError("timeout: " + label)


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=3)
        except sp.TimeoutExpired:
            child.kill()
            child.wait()


def start(stack, *args):
    child = sp.Popen(args, stdin=sp.DEVNULL, stdout=sp.DEVNULL)
    stack.callback(stop, child)
    return child


def sway(*args):
    return json.loads(sp.check_output(["swaymsg", "-s", os.environ["SWAYSOCK"], "-r", *args], timeout=5))


def windows(node=None, output=None, workspace=None):
    if node is None:
        node = sway("-t", "get_tree")
    if node["type"] == "output":
        output = node["name"]
    if node["type"] == "workspace":
        workspace = node["name"]
    if node.get("pid"):
        yield node, output, workspace
    for child in node["nodes"] + node["floating_nodes"]:
        yield from windows(child, output, workspace)


def run(workspace):
    if not __debug__ or not os.getuid():
        raise SystemExit("run as a normal user with Python assertions enabled")
    with TemporaryDirectory(prefix="td-outputs.", dir="/tmp") as home, ExitStack() as stack:
        root = Path(home)
        runtime = root / "run"
        runtime.mkdir(mode=0o700)
        os.environ.clear()
        os.environ.update(HOME=home, PATH="/usr/bin:/bin", LANG="C.UTF-8", XDG_RUNTIME_DIR=str(runtime),
                          XDG_SESSION_TYPE="wayland", WLR_BACKENDS="headless", WLR_HEADLESS_OUTPUTS="1",
                          WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1", QT_QPA_PLATFORM="wayland",
                          QT_QUICK_BACKEND="software", GDK_BACKEND="wayland", NO_AT_BRIDGE="1", GIO_USE_VFS="local",
                          DBUS_SESSION_BUS_ADDRESS="unix:path=" + home + "/no-bus",
                          DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + home + "/no-bus")
        # Only the navigation bindings. Never launch a login session or locker.
        lines = [line for line in config.read_text().splitlines()
                 if line.startswith(("xwayland ", "default_border ", "default_floating_border ",
                                     "focus_follows_mouse ", "bindsym --no-repeat Ctrl+Mod1+"))
                 and "exec" not in line]
        conf = root / "sway.conf"
        conf.write_text("\n".join(lines + ["output HEADLESS-1 mode 1280x800 pos 0 0", ""]))
        compositor = start(stack, "sway", "-c", conf)
        ipc = runtime / f"sway-ipc.{os.getuid()}.{compositor.pid}.sock"
        wait(ipc.is_socket, "private compositor")
        display = wait(lambda: next((s for s in runtime.glob("wayland-*") if s.is_socket()), None), "Wayland socket")
        os.environ.update(SWAYSOCK=str(ipc), WAYLAND_DISPLAY=display.name)
        pointer = stack.enter_context(closing(connect_pointer(1280, 800)))
        key = private_key_events(stack, pointer)
        qt = start(stack, app / "run.sh", "--offline", "--fresh")
        wait(lambda: any(n["pid"] == qt.pid and n["focused"] for n, o, w in windows()), "desktop")
        sway("workspace " + workspace)
        clients = []
        for _ in range(2):
            child = start(stack, sys.executable, "-IB", "-c", GTK)
            clients.append(child.pid)
            wait(lambda: any(n["pid"] == child.pid and n["focused"] for n, o, w in windows()), "GTK client")

        original = {n["pid"]: (n["id"], w) for n, _, w in windows()}
        assert set(original) == {qt.pid, *clients} and all(original[p][1] == workspace for p in clients)
        print("Sway", sway("-t", "get_version")["human_readable"], "workspace", workspace)
        print("Qt and GTK container IDs", [original[p][0] for p in (qt.pid, *clients)])
        left = "HEADLESS-1"

        def check(label, desktop, external, focus, fullscreen=False):
            # Compare logical bounds, including nonzero origins after removing the left screen.
            outputs = {d["name"]: d["rect"] for d in sway("-t", "get_outputs") if d["active"]}
            tree = list(windows())
            assert len(tree) == 3 and {n["pid"]: (n["id"], w) for n, _, w in tree} == original, label
            assert [n["pid"] for n, o, w in tree if n["focused"]] == [focus], label
            for n, output, _ in tree:
                pid = n["pid"]
                own = pid == qt.pid
                assert output == (desktop if own else external), label
                assert n["app_id"] == ("tandem-os" if own else "org.tandem.LabGtk"), label
                assert n["fullscreen_mode"] == int(own or (fullscreen and pid == clients[1])), label
                expected = desktop != external or own == (focus == qt.pid)
                if fullscreen and pid == clients[0]:
                    expected = False
                assert n["visible"] == expected, label
                if not expected:
                    continue
                bounds = outputs[output].copy()
                if not own and not fullscreen:
                    bounds["width"] //= 2
                    bounds["x"] += clients.index(pid) * bounds["width"]
                assert n["rect"] == bounds, (label, n["rect"], bounds)
            print("PASS", label)

        def attach():
            sway("create_output")
            right, = [d["name"] for d in sway("-t", "get_outputs") if d["active"] and d["name"] != left]
            assert right.startswith("HEADLESS-") and right.removeprefix("HEADLESS-").isdigit()
            sway(f"output {right} mode 1920x1200 pos 1280 0 scale 2")
            wait(lambda: any(d["name"] == right and d["scale"] == 2 and d["rect"] ==
                             dict(x=1280, y=0, width=960, height=600)
                             for d in sway("-t", "get_outputs")), "2x output")
            return right

        def unplug(output):
            assert sway(f"output {output} unplug")[0]["success"]
            wait(lambda: len(sway("-t", "get_outputs")) == 1, "headless unplug")
            time.sleep(.3)

        # The only workspace IPC command above creates the test fixture. All
        # user actions below use the compositor's actual virtual keyboard.
        ctrl_alt, shift = 4 | 8, 1
        pgup, pgdn, home_key, end, f = 104, 109, 102, 107, 33
        right = attach()
        key(ctrl_alt | shift, pgdn)
        check("right, 2x: both tiles moved and desktop visible", left, right, clients[1])
        key(ctrl_alt, pgup)
        check("PgUp stays on current display", left, right, clients[1])
        key(ctrl_alt, f)
        check("fullscreen on focused client only", left, right, clients[1], True)
        key(ctrl_alt, f)
        check("both original half-width tiles restored", left, right, clients[1])
        key(ctrl_alt, home_key)
        check("cross-screen previous", left, right, qt.pid)
        key(ctrl_alt, f)
        check("desktop fullscreen protected", left, right, qt.pid)
        key(ctrl_alt, end)
        check("cross-screen next retains last active tile", left, right, clients[1])
        key(ctrl_alt | shift, pgup)
        check("left, 1x: both tiles moved back", left, left, clients[1])
        key(ctrl_alt | shift, pgdn)
        check("right again", left, right, clients[1])
        unplug(right)
        check("right removed: clients recovered on left", left, left, clients[1])
        key(ctrl_alt, pgdn)
        check("PgDn reaches original desktop", left, left, qt.pid)
        right = attach()
        key(ctrl_alt | shift, pgdn)
        check("fullscreen desktop on reconnected 2x output", right, left, qt.pid)
        unplug(left)
        check("left removed: desktop retains focus", right, right, qt.pid)
        key(ctrl_alt, home_key)
        check("both tiles reachable on surviving screen", right, right, clients[1])
        key(ctrl_alt, end)
        check("return to same fullscreen desktop", right, right, qt.pid)
        key(ctrl_alt | shift, pgdn)
        check("single display: no lost workspace", right, right, qt.pid)


# GTK is a separate Wayland client with its own event loop, not a QML window.
GTK = """
from ctypes import CDLL, c_void_p
gtk = CDLL('libgtk-3.so.0')
gtk.g_set_prgname(b'org.tandem.LabGtk')
assert gtk.gtk_init_check(None, None)
gtk.gtk_window_new.restype = c_void_p
window = c_void_p(gtk.gtk_window_new(0))
gtk.gtk_window_set_title(window, b'Independent GTK client')
gtk.gtk_widget_show_all(window)
gtk.gtk_main()
"""

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", choices=["tandem-terminal", "tandem-browser"], default="tandem-terminal")
    run(parser.parse_args().workspace)
