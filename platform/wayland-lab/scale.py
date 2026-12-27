"""Private two-output Wayland test. Outputs, processes and inputs are fixed here."""
import contextlib
import json
from pathlib import Path
import re
import runpy
from statistics import median

# Same bootstrap as the integer-scale suite. Checks the isolated namespace,
# initializes a fresh runtime directory, loads only the trusted test drivers.
base = runpy.run_path("/lab/outputs.py")
panels = base["PANELS"]
first, second = panels
focus = base["focus"]
read, grant = focus["read"], focus["grant"]
off, tiled = focus["OFF"], focus["TILED"]
until = base["until"]
boot = panels[second]


def configure(lab, mouse, width, height, scale):
    """Use integral logical sizes, including a change with identical Qt bounds."""
    w, h = int(width / scale), int(height / scale)
    assert (w * scale, h * scale) == (width, height)
    lab.command(f"output {second} mode {width}x{height} scale {scale}")
    def ready():
        live = [o for o in lab.msg("get_outputs") if o["active"]]
        assert len(live) == 2
        active = next(o for o in live if o["name"] == second)
        mode = active["current_mode"]
        return (active["scale"] == scale and (mode["width"], mode["height"]) == (width, height)
                and active["rect"] == dict(x=1000, y=0, width=w, height=h))
    until("new physical and logical output size", ready)
    panels[second] = (1000, w, h, scale)
    base["outputs"](lab)
    mouse.width, mouse.height = 1000 + w, h


def capture(lab):
    """Check the actual composited pixels, not the reported window size alone."""
    _, w, h, scale = panels[second]
    def rendered():
        raw = base["shot"](lab, second)
        if raw.size != (w * scale, h * scale):
            return None
        controls = [(28, (255,100,93)), (49, (255,190,64)), (71, (79,202,134))]
        for dx, rgb in controls:
            pixel = raw.getpixel((round(dx * scale), round(27 * scale)))
            if max(abs(a-b) for a,b in zip(rgb,pixel)) > 5:
                return None
        # Across the empty strip between the lights and the heading, locate
        # the strongest colour transition from the bar into the photo.
        def contrast(y):
            def delta(x):
                a, b = raw.getpixel((x, y-1)), raw.getpixel((x, y))
                return max(abs(i-j) for i,j in zip(a,b))
            return median(delta(x) for x in range(round(100*scale), round(155*scale), 2))
        edge = max(range(round(44*scale), round(66*scale)), key=contrast)
        if abs(edge - 54*scale) > 1 or contrast(edge) < 10:
            return None
        return raw, edge
    return until("RGB lights and physical photo boundary", rendered)


def exercise(lab, mouse, theme):
    env = base["qt_env"](lab, theme)
    for key, screen in (("qt",first), ("own",second)):
        lab.command("focus output " + screen)
        lab.clients[key] = lab.launch(key, ["/lab/client","own","/lab/Dual.qml"], env)
        until("client mapped", lambda: lab.node(key))
        base["frame"](lab, key, screen)
    assert lab.clients["qt"].pid != lab.clients["own"].pid
    lab.focus("own")
    checks = []
    with focus["observe"](lab) as (proc, ctrl):
        read(proc, off)
        # The first transition changes logical dimensions. The second
        # preserves them while changing physical mode and fractional scale.
        for width, height, scale in [(1800,1200,1.5),(1500,1000,1.25),(1800,1200,1.25)]:
            mouse.move(400, 220)
            previous = lab.node("own")
            grant(ctrl)
            read(proc, tiled)
            configure(lab, mouse, width, height, scale)
            base["frame"](lab, "own", second, buffer_scale=2)
            now = lab.node("own")
            assert now["focused"] and previous["id"] == now["id"]
            same_rect = previous["rect"] == now["rect"]
            assert same_rect == (width == 1500)
            read(proc, off)
            read(proc, off)
            image, edge = capture(lab)
            if width == 1800:
                image.save(Path("/shots") / f"{theme}-{round(scale*100)}.jpg",
                           quality=90, subsampling=1)
            grant(ctrl)
            read(proc, tiled)
            base["menu"](lab, mouse, "own", second, buffer_scale=2)
            checks.append(dict(scale=scale, physical=list(image.size), logical=list(panels[second][1:3]),
                               qt_buffer_scale=2, title_physical=edge, same_rect=same_rect,
                               old_grant_revoked=True, fullscreen_cycle=True))
            print("PASS", theme, scale, "edge", edge, "same_rect", same_rect, "menu and revocation", flush=True)

        # No query in between. Even an equal final output/window snapshot
        # cannot revalidate the lease from before the compositor events.
        grant(ctrl)
        read(proc, tiled)
        original = lab.node("own")["rect"]
        configure(lab, mouse, 1800, 1200, 1.5)
        base["frame"](lab, "own", second, buffer_scale=2)
        configure(lab, mouse, 1800, 1200, 1.25)
        base["frame"](lab, "own", second, buffer_scale=2)
        assert lab.node("own")["rect"] == original
        read(proc, off)
        read(proc, off)
        grant(ctrl)
        read(proc, tiled)
        # Move to the 1x output then use a real xdg_toplevel.move to
        # re-enter the fractional output. No input is sent to another seat.
        lab.change("own", "move container to output " + first)
        lab.change("qt", "move container to output " + second)
        lab.focus("own")
        base["frame"](lab, "own", first)
        base["frame"](lab, "qt", second, buffer_scale=2)
        read(proc, off)
        def before_drag():
            grant(ctrl)
            read(proc, focus["FLOATING"])
        base["drag"](lab, mouse, grant=before_drag)
        read(proc, off)
        grant(ctrl)
        read(proc, focus["FLOATING"])
        # A silent position change must also invalidate the old snapshot.
        old_pos = lab.node("own")["rect"]
        lab.change("own", "move right 24 px")
        until("new window position", lambda: lab.node("own")["rect"] != old_pos)
        read(proc, off)
        base["dispatch"](lab, mouse, 71)
        until("green control", lambda: ".set_maximized(" in lab.log("own"))
        base["dispatch"](lab, mouse, 28)
        assert lab.clients["own"].wait(timeout=4) == 0
        assert proc.wait(timeout=4) == 0 and not proc.stdout.read()
        assert not any(re.search(r"\.qml:\d+:|\.js:\d+:",lab.log(k)) for k in ("own","qt"))
        print("PASS",theme,"scale round trip, drag, reposition, first click, close",flush=True)
    return dict(transitions=checks, scale_roundtrip_revoked=True, fractional_drag_revoked=True,
                reposition_revoked=True, first_click_maximize_requested=True, closed=True)


def main():
    lab = base["probe"]["Lab"](base["T"])
    try:
        lab.connect()
        assert (base["RUN"]/lab.env["WAYLAND_DISPLAY"]).parent == lab.ipc.parent == base["RUN"]
        assert not Path("/tmp/.X11-unix").exists()
        base["outputs"](lab)
        report = {"compositor":"Sway","renderer":"pixman","protocol":"Wayland","outputs":2}
        with contextlib.closing(base["pointer"](base["RUN"]/lab.env["WAYLAND_DISPLAY"],1850,600)) as mouse:
            for theme in ("light","dark"):
                report[theme] = exercise(lab, mouse, theme)
                lab.clients["qt"].terminate()
                lab.clients["qt"].wait(timeout=4)
                lab.clients.clear()
                configure(lab, mouse, 1700, 1200, 2)
                assert panels[second] == boot
        Path("/shots/report.json").write_text(json.dumps(report,indent=2)+"\n")
    except Exception:
        for k in lab.clients:
            print(k,[s for s in lab.log(k).splitlines() if "LAB " in s or ".qml:" in s][-6:])
        raise
    finally:
        lab.close()


if __name__ == "__main__":
    main()
