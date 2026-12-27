"""Exercise real assistant entry points on an isolated, single-output Sway seat."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess as sp
from tempfile import TemporaryDirectory
import time

from headless_pointer import connect_pointer, private_key_events


def pixels(rect):
    x, y, w, h = rect
    raw = sp.check_output(["grim", "-g", f"{x},{y} {w}x{h}", "-t", "ppm", "-"], timeout=5)
    header, size, depth, data = raw.split(b"\n", 3)
    assert (header, size, depth, len(data)) == (b"P6", f"{w} {h}".encode(), b"255", w*h*3)
    return data


def difference(a, b):
    assert len(a) == len(b)
    return sum(abs(x-y) > 10 for x, y in zip(a, b)) / len(a)


def wait_painted(desktop, ipc):
    def mapped(obj):
        return obj.get("pid") == desktop.pid or any(mapped(c) for c in obj["nodes"] + obj["floating_nodes"])

    deadline = time.monotonic()+18
    while desktop.poll() is None and time.monotonic() < deadline:
        tree = json.loads(sp.check_output(["swaymsg", "-s", ipc, "-rt", "get_tree"], timeout=4))
        if mapped(tree) and len(set(pixels((20, 0, 140, 38)))) > 12:
            time.sleep(.85)
            return
        time.sleep(.1)
    raise RuntimeError("No painted tandem desktop")


def exercise(args):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    app = Path(os.environ["TANDEM_DESKTOP_DIR"])
    assert os.environ["DBUS_SYSTEM_BUS_ADDRESS"] == os.environ["DBUS_SESSION_BUS_ADDRESS"]
    assert all(os.environ.get("TANDEM_AGENT_"+key) for key in ("MODEL_DIR", "NODE", "PYTHON"))
    w, h = args.width, args.height
    assert (w, h) in ((1024, 540), (1440, 810))
    assert app.is_absolute() and args.output.is_dir()
    tag = f"{w}-{args.theme}"
    bar = 33 if w == 1024 else 38
    left, top = (w-556)//2, bar + round(h*.072)
    panel = (left+36, top+15, 480, 182)
    # Exclude the left penumbra of the centered 556px panel.
    menu = (32, bar+15, 128, 367)

    def save(name):
        path = args.output / f"{name}-{tag}.png"
        png = sp.check_output(["grim", "-t", "png", "-"], timeout=6)
        with path.open("xb") as handle:
            handle.write(png)

    def click(x, y):
        pointer.click(x, y)
        time.sleep(.45)

    with ExitStack() as stack:
        pointer = connect_pointer(w, h)
        stack.callback(pointer.close)
        key = private_key_events(stack, pointer)
        ipc, = runtime.glob("sway-ipc.*.sock")
        root = Path(stack.enter_context(TemporaryDirectory(prefix="td-assistant-", dir="/tmp")))
        env = dict(os.environ, TANDEM_INDEX_MODE="embedded", QT_QPA_PLATFORM="wayland")
        env.pop("TANDEM_WISH_URL", None)
        for name in ("HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"):
            (root / name).mkdir(mode=0o700)
            env[name] = str(root / name)
        # --fresh and --inspect would disable the production local assistant.
        desktop = stack.enter_context(sp.Popen(
            [app / "run.sh", "--offline", "--reduced-motion", "--"+args.theme],
            env=env, stdin=sp.DEVNULL, stdout=sp.DEVNULL))
        try:
            wait_painted(desktop, ipc)
            pointer.move(w-6,h-8)
            time.sleep(.25)
            before, blank_menu = pixels(panel), pixels(menu)
            click(64, bar//2)
            opened = pixels(menu)
            assert difference(blank_menu, opened) > .09, "brand menu missing"
            save("menu")
            if w == 1024:
                # The bottom of the brand menu is outside the viewport.
                key(0, 107)  # End
                assert difference(opened, pixels(menu)) > .025, "menu did not scroll"
                key(0, 102)  # Home
            click(107, bar+136)  # Fourth item, 本机助手
            pointer.move(w-6,h-8)
            time.sleep(.3)
            reference = pixels(panel)
            shown = difference(before, reference)
            remaining = difference(blank_menu, pixels(menu))
            assert shown > .09 and remaining < .14*difference(blank_menu, opened), ("brand action", shown, remaining, difference(blank_menu, opened))
            save("assistant")
            # The first suggestion only populates the field. No inference or
            # host connection is needed to prove the sheet accepts input.
            field = (left+38, top+67, 220, 38)
            empty = pixels(field)
            click(left+61, top+141)
            assert difference(empty, pixels(field)) > .012, "suggestion did not fill prompt"
            key(0, 1)  # Escape
            assert difference(before, pixels(panel)) < .02, "Escape did not dismiss"
            key(4 | 1, 37)  # Ctrl+Shift+K
            reopened = difference(reference, pixels(panel))
            assert reopened < .025, ("shortcut did not restore empty prompt", reopened)
            click(left+520, top+33)  # Close button
            assert difference(before, pixels(panel)) < .02, "close button did not dismiss"
            if w == 1440:
                click(490, 743)  # Files switches the bar from compact to full status items
                background = pixels(panel)
                click(946, 18)
                assert difference(background, pixels(panel)) > .055, "top-bar assistant missing"
                key(0, 1)
                assert difference(background, pixels(panel)) < .02, "top-bar sheet remained"
            assert desktop.poll() is None and not list(runtime.glob("ta-*"))
            print("PASS", tag, "brand, suggestion, Escape, Ctrl+Shift+K, close,",
                  "menu scroll" if w == 1024 else "top-bar entry",
                  "visible delta", round(shown, 4), "reopen delta", round(reopened, 4), flush=True)
        except Exception:
            save("failed")
            raise
        finally:
            if desktop.poll() is None:
                desktop.terminate()
                try:
                    desktop.wait(timeout=4)
                except sp.TimeoutExpired:
                    desktop.kill()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Tests require Python assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--width", type=int, required=True)
    parser.add_argument("--height", type=int, required=True)
    parser.add_argument("--theme", choices=("light", "dark"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    exercise(parser.parse_args())
