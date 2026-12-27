"""Drag independent Qt toplevels across private Sway outputs. No move IPC."""
from contextlib import ExitStack
import json
from pathlib import Path
import re
import runpy
import time

from PIL import ImageStat

base = runpy.run_path("/lab/outputs.py")
keyboard = runpy.run_path("/lab/pointer.py")["private_key_events"]
until = base["until"]
focus = base["focus"]
read, grant = focus["read"], focus["grant"]
first, second = base["PANELS"]
keys = ("own", "qt")
left, right = (0, 1000, 1), (1000, 850, 2)
split = ((1000, 425, 2), (1425, 425, 2))
move_request = re.compile(r"xdg_toplevel[#@]\d+\.move\(")


def launch(lab, theme):
    for slot, (key, panel) in enumerate(zip(keys, (first, second)), 1):
        lab.command("focus output " + panel)
        env = dict(base["qt_env"](lab, theme), TANDEM_LAB_SLOT=str(slot))
        lab.clients[key] = lab.launch(key, ["/lab/client", "own", "/lab/Dual.qml"], env)
        base["frame"](lab, key, panel)
        until("first focus in " + key, lambda: "LAB focus 1" in lab.log(key))
    lab.focus("own")
    ids = [(lab.clients[key].pid, lab.node(key)["id"]) for key in keys]
    assert ids[0][0] != ids[1][0] and ids[0][1] != ids[1][1]
    return ids


def drag(mouse, modifiers, start, end, *, super_key=True):
    mouse.move(*start)
    time.sleep(.16)
    if super_key:
        modifiers(64)  # Mod4 on this test seat
        time.sleep(.12)
    try:
        mouse.press()
        try:
            for step in range(1, 17):
                mouse.move(*(a + (b-a) * step // 16 for a, b in zip(start, end)))
                time.sleep(.045)
            time.sleep(.17)
        finally:
            mouse.release()
            time.sleep(.14)
    finally:
        if super_key:
            modifiers(0)
    time.sleep(.26)


def check(lab, ids, positions, theme, name):
    # A client's request is insufficient. Inspect the compositor's tiled
    # children, both process IDs, Qt buffers, bar geometry and visible pixels.
    base["outputs"](lab)
    frames = []
    for key, (pid, ident), (x, w, scale) in zip(keys, ids, positions):
        bar = 50 if w < 560 else 54
        panel = second if x >= 1000 else first
        target = dict(x=x, y=0, width=w, height=600)
        latest = f"{w}x600 scale {scale:.2f} bar {bar}"
        def ready():
            screen = next(n for n in lab.msg("get_tree")["nodes"] if n["name"] == panel)
            def tiled(n):
                yield n
                for child in n.get("nodes", []):
                    yield from tiled(child)
            nodes = [n for n in tiled(screen) if n.get("pid") == pid]
            if len(nodes) != 1:
                return False
            node, = nodes
            assert node["id"] == ident and node["app_id"] == "org.tandem.LabOwn"
            assert node["shell"] == "xdg_shell" and node["deco_rect"]["height"] == 0
            sizes = re.findall(r"LAB frame (.+)", lab.log(key))
            return node["visible"] and node["rect"] == target and sizes and sizes[-1] == latest
        until(f"{name}, {key} on {panel}, {latest}", ready)
        frames.append(dict(output=panel, x=x, width=w, buffer_scale=scale, bar_height=bar))
    assert lab.node("own")["focused"]
    # The first preview contains the bright coast and the other the dark peak.
    def rendered():
        image = base["shot"](lab)
        assert image.size == (1850, 600)
        for key, frame in zip(keys, frames):
            x, w = frame["x"], frame["width"]
            photo = ImageStat.Stat(image.crop((x+20, 100, x+w-20, 470)).convert("L"))
            if photo.stddev[0] < 20 or (photo.mean[0] > 120) != (key == "own"):
                return False  # reject empty or not-yet-updated surfaces
            for dx, rgb in zip((28, 49, 71), ((255, 100, 93), (255, 190, 64), (79, 202, 134))):
                pixel = image.getpixel((x + dx, frame["bar_height"] // 2))
                if key == "own" and max(abs(a-b) for a, b in zip(pixel, rgb)) > 10:
                    return False
                if key == "qt" and max(pixel) - min(pixel) > 36:
                    return False
        return image
    image = until("two painted previews and correct focus lights", rendered)
    if name != "plain_drag":
        image.save(Path("/shots") / f"{theme}-{name}.jpg", quality=92, subsampling=0)
    print("PASS", theme, name, [(f["x"], f["width"], f["bar_height"]) for f in frames], flush=True)
    return frames


def exercise(lab, mouse, modifiers, theme, ids, recording):
    result = {}
    def mark(name):
        if recording:
            result.setdefault("seconds", {})[name] = round(time.monotonic() - recording, 3)
            time.sleep(1.35)
    result["start"] = check(lab, ids, (left, right), theme, "start")
    mark("start")
    # Ordinary movement of a client-side title may send xdg_toplevel.move
    # but leave a tiled container in place. Test the actual Sway 1.10 policy.
    drag(mouse, modifiers, (455, 27), (1430, 300), super_key=False)
    assert len(move_request.findall(lab.log("own"))) == 1
    assert check(lab, ids, (left, right), theme, "plain_drag") == result["start"]
    result["plain_drag"] = dict(move_requests=1, moved=False)
    mark("plain_drag")
    with focus["observe"](lab) as (observer, control):
        read(observer, focus["OFF"])
        for scene, start, end, expected in (
                ("swapped", (455, 27), (1430, 300), (right, left)),
                ("returned", (1410, 27), (510, 300), (left, right)),
                ("split", (455, 27), (1025, 300), split),
                ("restored", (1200, 25), (505, 300), (left, right))):
            grant(control)
            read(observer, focus["TILED"])
            drag(mouse, modifiers, start, end)
            print("INFO", scene, [(k, lab.node(k)["rect"], lab.node(k)["focused"]) for k in keys], flush=True)
            read(observer, focus["OFF"])
            # Sway's center drop can leave focus on the peer at the
            # original position. Require a local click on the moved window.
            peer_focused = lab.node("qt")["focused"]
            if peer_focused:
                grant(control, permitted=False)
                read(observer, focus["OFF"])
                x, w, _ = expected[0]
                mouse.click(x + w//2, 566)
                until("click on the moved preview", lambda: lab.node("own")["focused"])
                read(observer, focus["OFF"])
            frames = check(lab, ids, expected, theme, scene)
            result[scene] = dict(frames=frames, revoked=True, peer_focused=peer_focused)
            mark(scene)
            assert len(move_request.findall(lab.log("own"))) == 1
        # No extra click to prime the title bar after the handoff.
        grant(control)
        read(observer, focus["TILED"])
        base["menu"](lab, mouse, "own", first)
        mark("menu_tested")
        lab.focus("qt")
        grant(control, permitted=False)
        read(observer, focus["OFF"])
        lab.focus("own")
        grant(control)
        read(observer, focus["TILED"])
        base["dispatch"](lab, mouse, 28)
        assert lab.clients["own"].wait(timeout=4) == 0
        assert observer.wait(timeout=4) == 0 and not observer.stdout.read()
    assert not any(re.search(r"\.qml:\d+:|\.js:\d+:", lab.log(k)) for k in keys)
    lab.clients["qt"].terminate()
    lab.clients["qt"].wait(timeout=4)
    lab.clients.clear()
    result.update(stable_processes=True, same_app_refused=True, fullscreen_cycle=True, close_reclaimed=True)
    print("PASS", theme, "4 real tiled drops, 4 revocations, fullscreen, same-ID denial and cleanup", flush=True)
    return result


def run(lab, mouse, modifiers, theme):
    with ExitStack() as cleanup:
        if Path("/lab/swaybg").is_file():
            bg = lab.launch("wallpaper", ["/lab/swaybg", "-i", f"/lab/{theme}.jpg", "-m", "fill"], lab.env)
            cleanup.callback(bg.wait, timeout=3)
            cleanup.callback(bg.terminate)
        else:
            bg = None
        ids = launch(lab, theme)
        recording = None
        if Path("/lab/record.py").is_file():
            recorder = runpy.run_path("/lab/record.py")["Recorder"](
                Path("/shots") / (theme + ".mp4"), outer=lab.env, tiled=True)
            recording = time.monotonic()
            recorder.start()
            cleanup.callback(recorder.finish)
        result = exercise(lab, mouse, modifiers, theme, ids, recording)
        if bg is not None:
            assert bg.poll() is None, "wallpaper process exited"
        result["wallpaper"] = bg is not None
        return result


def main():
    lab = base["probe"]["Lab"](base["T"])
    try:
        lab.connect()
        base["outputs"](lab)
        display = base["RUN"] / lab.env["WAYLAND_DISPLAY"]
        assert display.parent == lab.ipc.parent == base["RUN"] and not Path("/run/user").exists()
        lab.command("floating_modifier Mod4 normal")
        lab.command("tiling_drag enable")
        report = dict(sway=lab.msg("get_version")["human_readable"], input="Super+left", physical=False)
        with ExitStack() as stack:
            pointer = base["pointer"](display, 1850, 600)
            stack.callback(pointer.close)
            modifiers = keyboard(stack, pointer)
            for theme in ("light", "dark"):
                report[theme] = run(lab, pointer, modifiers, theme)
        Path("/shots/report.json").write_text(json.dumps(report, indent=2) + "\n")
    except Exception:
        for k in lab.clients:
            print(k, [s for s in lab.log(k).splitlines() if "LAB " in s or ".qml:" in s][-6:])
        raise
    finally:
        lab.close()


if __name__ == "__main__":
    main()
