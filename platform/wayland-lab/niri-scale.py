"""Dynamic output scaling. Only ever run inside check-native-glass.sh --scale."""
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import re
import runpy
import statistics
import time
from PIL import Image

LAB, RUN, OUT = Path("/lab"), Path("/tmp/run"), Path("/shots")
if (not __debug__ or Path(__file__) != LAB/"niri-scale.py" or Path.cwd() != LAB
        or Path("/run/user").exists() or os.geteuid() == 0
        or any(k in os.environ for k in ("DISPLAY", "WAYLAND_DISPLAY", "NIRI_SOCKET", "SWAYSOCK"))):
    raise SystemExit("Use check-native-glass.sh --scale")
Pointer = runpy.run_path("/lab/pointer.py")["_Pointer"]
# First complete an unassisted round trip. Then test 1.5 separately, keeping
# the uncorrected bounds before explicitly centring this private test window.
SCALES = (1, 1.25, 1, 1.5, 1)
WIDTH, HEIGHT = 908, 580
BUTTONS = ((28.25, (255, 100, 93)), (49.75, (255, 190, 64)), (71.25, (79, 202, 134)))
LIMITS = dict(button_center_px=2, button_diameter_px=3, title_edge_px=2, photo_delta_min=20,
              menu_delta_min=15, photo_return_max=1, corner_match_min=.90, shadow_near_min=.04,
              shadow_far_fraction_max=.60, blur_ratio_max=.50, texture_min=1, drift_max=1)
GREY = Image.new("RGB", (1, 1), "#8793a1").convert("L").getpixel((0, 0))


def lights(im, x, y, scale, maxerr):
    # Extract connected cores on the expected horizontal and vertical axes.
    measured = []
    for offset, rgb in BUTTONS:
        cx, cy = x+offset*scale, y+27*scale
        span = round(9*scale)
        axes = []
        for vertical in (False, True):
            pixels = []
            for d in range(-span, span+1):
                i, j = int(cx)+(0 if vertical else d), int(cy)+(d if vertical else 0)
                if maxerr(im.getpixel((i, j)), rgb) <= 12:
                    pixels.append(j if vertical else i)
            if not pixels or pixels[-1]-pixels[0]+1 != len(pixels):
                return None
            axes.append((statistics.mean(pixels)+.5, len(pixels)))
        measured.append(dict(center=[a[0] for a in axes], core=[a[1] for a in axes],
                             error=round(max(abs(cx-axes[0][0]), abs(cy-axes[1][0])), 2)))
    return measured


def chart(api, im, rect, scale):
    x, y, w, h = rect
    # The independent chart stays centred as the tiled client's logical size changes.
    stripe = (round(720-215*scale), y+round(10*scale), round(720-110*scale), y+round(43*scale))
    assert x+90*scale < stripe[0] < stripe[2] < x+w-130*scale
    # Reference samples from flat grey at each side. The 1.50x output may
    # have too little clearance vertically for a drop shadow measurement.
    side = 1 if im.width-(x+w) > x else -1
    start = x+w if side == 1 else x-1
    def sample(distance):
        i = start + side * round(distance*scale)
        assert 0 <= i < im.width
        return api["avg"](im, (i, y+h//3, i+1, y+2*h//3))

    # Test the interior and exterior of all four 22-logical-pixel corners.
    rates = []
    for bottom in (False, True):
        for right in (False, True):
            inner, outer = [], []
            for j in range(round(16*scale)):
                py = y+(h-1-j if bottom else j)
                ref = im.getpixel((x+(w-1-round(42*scale) if right else round(42*scale)), py))
                for i in range(round(22*scale)):
                    px = x+(w-1-i if right else i)
                    radius2 = (22-(i+.5)/scale)**2 + (22-(j+.5)/scale)**2
                    err = api["maxerr"](im.getpixel((px, py)), ref)
                    if radius2 <= 18**2:
                        inner.append(err <= 5)
                    if radius2 >= 25**2:
                        outer.append(err > 8)
            rates.append(round(min(statistics.mean(inner), statistics.mean(outer)), 3))
    return dict(texture=round(api["texture"](im, stripe), 3), corners=rates,
                near=round(1-sample(2)/GREY, 4), far=round(1-sample(23)/GREY, 4),
                control=im.crop((x+w//3, y+h//3, x+2*w//3, y+2*h//3)))


def trial(api, parent, env, mouse, theme, background, blur, assist=False):
    launch, wait = api["launch"], api["wait"]
    with ExitStack() as stack:
        niri, path, display = api["start_niri"](stack, parent, env, blur)
        def query(request, reply):
            with api["common"]["connection"](path, niri) as sock, sock.makefile("rb") as stream:
                sock.sendall(json.dumps(request).encode()+b"\n")
                line = stream.readline(65537)
                assert len(line) <= 65536 and line.endswith(b"\n")
                result = json.loads(line)["Ok"]
                return result if reply is None else result[reply]

        def output_matches(s):
            outputs = query("Outputs", "Outputs")
            assert list(outputs) == ["winit"]
            row = outputs["winit"]
            mode = row["modes"][row["current_mode"]]
            assert (mode["width"], mode["height"]) == (1440, 900)
            logical = row["logical"]
            return (logical["scale"], logical["width"], logical["height"]) == (s, 1440/s, 900/s)

        def frame():
            return api["capture"](parent, env)
        qt = dict(env, WAYLAND_DISPLAY=display, QT_QPA_PLATFORM="wayland", QT_QUICK_BACKEND="software",
                  QT_WAYLAND_SHELL_INTEGRATION="xdg-shell", QT_WAYLAND_DISABLE_WINDOWDECORATION="1")
        if Path("/qt/lib").is_dir():
            qt.update(LD_LIBRARY_PATH="/qt/lib", QML2_IMPORT_PATH="/qt/qml", QT_PLUGIN_PATH="/qt/plugins")
        if background == "desk":
            scene = launch(stack, "desktop", ["/desktop/tandem-os", "--windowed", "--fresh",
                           "--offline", "--reduced-motion", "--"+theme], qt)
        else:
            scene = launch(stack, "chart", [LAB/"client", "scene", LAB/"NiriScaleChart.qml"],
                           dict(qt, TANDEM_LAB_GLASS="1"))
        wait(scene, lambda: (query("FocusedWindow", "FocusedWindow") or {}).get("pid") == scene.pid)
        time.sleep(.85)
        viewer = launch(stack, "preview", [LAB/"client", "own", LAB/"NativeGlass.qml"],
                        dict(qt, TANDEM_LAB_THEME=theme, TANDEM_LAB_GLASS="1",
                             TANDEM_LAB_TITLE_BLUR="1" if blur else "0"))
        key = wait(viewer, lambda: api["binding"](path, niri, viewer))
        wait(viewer, lambda: "LAB frame 908x580 scale 1.00 bar 54" in viewer.log.read_text())
        assert "NATIVE glass 0 22 54" in viewer.log.read_text()
        assert ("LAB title-blur 0 0 908 54" in viewer.log.read_text()) == blur
        fit = runpy.run_path("/lab/niri-fit.py")["BoundFit"](query,viewer,key) if assist else None

        def geometry(s):
            row = query("FocusedWindow", "FocusedWindow")
            assert (row["id"], row["workspace_id"]) == key and row["pid"] == viewer.pid
            assert row["is_floating"] and row["is_focused"] and row["app_id"] == "org.tandem.LabOwn"
            g = row["layout"]
            assert fit or g["window_size"] == [WIDTH, HEIGHT]
            pos = [a+b for a,b in zip(g["tile_pos_in_workspace_view"],g["window_offset_in_tile"])]
            return tuple(round(c*s) for c in (*pos, *g["window_size"]))

        events = []
        for seq, s in enumerate((1,1.25,1.5,2,1) if fit else SCALES):
            mouse.move(2, 2)
            if seq:
                action = {"Scale": {"scale": {"Specific": s}}}
                change = {"Output": {"output": "winit", "action": action}}
                assert query(change, "OutputConfigChanged") == "Applied"
            # Applied only names an output. Wait for IPC state and painted content.
            wait(niri, lambda: output_matches(s))
            time.sleep(.65)
            raw = geometry(s)
            if fit:
                actions = fit.poll()
                assert not fit.poll(), "repeated adjustment without an output change"
                if actions:
                    time.sleep(.38)
            elif seq >= 3:
                # Even when the menu has fallen off the right edge, check the
                # actual pixels at the three still-visible button locations.
                unassisted = frame()
                raw_dots = lights(unassisted, *raw[:2], s, api["maxerr"])
                assert raw_dots and all(dot["error"] <= LIMITS["button_center_px"] for dot in raw_dots)
                if background == "desk" and s == 1.5:
                    unassisted.save(OUT/f"{theme}-150-before.jpg", quality=90, subsampling=0)
                assert query({"Action":{"CenterWindow":{"id":key[0]}}}, None) == "Handled"
                time.sleep(.36)
            rect = geometry(s)
            print(theme, background, "blur", blur, "scale", s, "raw", raw, "rect", rect, flush=True)
            x, y, w, h = rect
            assert x >= 0 and y >= 0 and x+w <= 1440 and y+h <= 900
            first = frame()
            dots = lights(first, x, y, s, api["maxerr"])
            assert dots, "missing traffic lights"
            time.sleep(.12)
            second = frame()
            assert geometry(s) == rect and dots == lights(second, x, y, s, api["maxerr"])
            data = dict(scale=s, logical=[round(1440/s), round(900/s)], rect=rect, lights=dots,
                        unassisted_rect=raw, center_requested=("CenterWindow" in actions if fit else seq>=3),
                        fits_before_center=raw[0]>=0 and raw[1]>=0 and raw[0]+raw[2]<=1440 and raw[1]+raw[3]<=900)
            if fit:
                data["actions"] = actions
                if s == 1.5:
                    second.save(OUT/f"{theme}-150-auto.jpg", quality=90, subsampling=0)
            elif seq >= 3:
                data.update(raw_red_center=raw_dots[0]["center"],
                            overflow_right_px=max(0, raw[0]+w-1440), overflow_bottom_px=max(0, raw[1]+h-900))
            if background == "chart":
                data.update(chart(api, second, rect, s))
            else:
                if not fit and s == 1.25:
                    second.save(OUT/f"{theme}.jpg", quality=90, subsampling=0)
                if not fit and theme == "light" and s == 1.5:
                    second.save(OUT/"light-150-centered.jpg", quality=90, subsampling=0)
                data.update(buttons(api, mouse, viewer, frame, second, rect, s))
            assert output_matches(s) and geometry(s) == rect and scene.poll() is None
            logs = re.findall(r"LAB frame (\d+)x(\d+) scale ([0-9.]+) bar (\d+)", viewer.log.read_text())
            assert logs and logs[-1][:2] == (str(round(w/s)), str(round(h/s))) and logs[-1][-1] == "54"
            if blur:
                assert f"LAB title-blur 0 0 {round(w/s)} 54" in viewer.log.read_text()
            data["qt_dpr"] = float(logs[-1][2])
            events.append(data)
        assert events[0]["rect"] == events[-1]["rect"]
        if not fit:
            assert events[0]["rect"] == events[2]["rect"]
        for proc in (scene,viewer):
            assert ".qml:" not in proc.log.read_text(), proc.log.read_text()[-400:]
        if background == "desk":
            mouse.click(x+28, y+27)
            assert viewer.wait(timeout=5) == 0
            wait(scene, lambda: (query("FocusedWindow", "FocusedWindow") or {}).get("pid") == scene.pid)
            if fit:
                # The same binding must reject the real desktop that becomes
                # focused after close. No fallback to an unqualified action.
                try:
                    fit.poll()
                except AssertionError as error:
                    assert str(error) == "lost focused private preview"
                else:
                    raise AssertionError("revived stale preview binding")
                assert not fit.actions and query("FocusedWindow","FocusedWindow")["pid"] == scene.pid
        return events


def buttons(api, mouse, viewer, frame, image, rect, scale):
    x, y, w, h = rect
    def click(dx, painted):
        mouse.click(round(x+w-dx*scale), round(y+27*scale), delay=.09)
        mouse.move(2, 2)
        deadline = time.monotonic()+3
        while True:
            time.sleep(.14)
            result = frame()
            if painted(result) or time.monotonic()>=deadline:
                return result

    count = viewer.log.read_text().count("PREVIEW image")
    photo = (x+w//4, y+h//4, x+3*w//4, y+3*h//4)
    popup = (x+w-round(150*scale), y+round(55*scale), x+w-round(30*scale), y+round(115*scale))
    changed = click(74,lambda im:api["diff"](image,im,photo)>=LIMITS["photo_delta_min"])
    assert viewer.log.read_text().count("PREVIEW image") == count+1
    original = click(108,lambda im:api["diff"](image,im,photo)<=LIMITS["photo_return_max"])
    assert viewer.log.read_text().count("PREVIEW image") == count+2
    menu = click(33,lambda im:api["diff"](original,im,popup)>=LIMITS["menu_delta_min"])
    dismissed = click(33,lambda im:api["diff"](original,im,popup)<=LIMITS["photo_return_max"])
    # First scanline changed by photo navigation, excluding the title text.
    def row(i):
        region = (x+round(110*scale), y+i, x+round(290*scale), y+i+1)
        return api["diff"](image, changed, region)
    edge = next(i for i in range(round(45*scale),round(65*scale)) if row(i) > 15)
    return dict(title_edge=edge, next_delta=round(api["diff"](image,changed,photo), 3),
                previous_delta=round(api["diff"](image,original,photo), 3),
                menu_delta=round(api["diff"](original,menu,popup), 3),
                dismissed_delta=round(api["diff"](original,dismissed,popup), 3))


def controls(d, *calibrations):
    return dict(
        lights=all(dot["error"] <= LIMITS["button_center_px"] and
            all(abs(size-13*d["scale"]) <= LIMITS["button_diameter_px"] for size in dot["core"])
            for event in (d,*calibrations) for dot in event["lights"]),
        edge=abs(d["title_edge"]-54*d["scale"]) <= LIMITS["title_edge_px"],
        navigation=d["next_delta"] >= LIMITS["photo_delta_min"]
            and d["previous_delta"] <= LIMITS["photo_return_max"],
        popup=d["menu_delta"] >= LIMITS["menu_delta_min"]
            and d["dismissed_delta"] <= LIMITS["photo_return_max"])


def exercise(api, parent, env, assist=False):
    assert (RUN/parent).is_socket() and not Path("/tmp/.X11-unix").exists()
    report = dict(niri="26.04", backend="winit", renderer="software", physical=[1440,900],
                  limits=LIMITS, passed=True, scope="1 to 1.25 to 1 unassisted, then 1.5 and 1 with explicit centring")
    with closing(Pointer(RUN/parent,1440,900)) as mouse:
        for theme in ("light","dark"):
            if assist:
                report["scope"] = "bound preview fit, private lab only"
                steps = trial(api,parent,env,mouse,theme,"desk",True,True)
                assert steps[0]["actions"] == steps[1]["actions"] == []
                assert steps[2]["actions"] == ["CenterWindow"] and not steps[2]["fits_before_center"]
                assert steps[3]["rect"] == (16,16,1408,868)
                assert steps[4]["rect"] == steps[0]["rect"] and "MoveFloatingWindow" in steps[4]["actions"]
                for d in steps:
                    d["checks"] = controls(d)
                    report["passed"] &= all(d["checks"].values())
                report[theme] = dict(close_after_return=True, restored=True,
                                     closed_binding_rejected=True, steps=steps)
                continue
            off, on, desktop = [trial(api,parent,env,mouse,theme,bg,blur) for bg,blur in
                                (("chart",False), ("chart",True), ("desk",True))]
            for a,b,d in zip(off,on,desktop):
                assert a["rect"] == b["rect"] == d["rect"] and a["scale"] == b["scale"] == d["scale"]
                assert a["unassisted_rect"] == b["unassisted_rect"] == d["unassisted_rect"]
                assert a["qt_dpr"] == b["qt_dpr"] == d["qt_dpr"]
                crop1, crop2 = a.pop("control"), b.pop("control")
                drift = api["diff"](crop1,crop2,(0,0,*crop1.size))
                d.update(texture_off=a["texture"], texture_on=b["texture"], photo_drift=round(drift,3),
                         near=b["near"], far=b["far"], corner_match=b["corners"])
                d["checks"] = dict(controls(d,a,b),
                    blur=a["texture"] > LIMITS["texture_min"]
                        and b["texture"] < a["texture"]*LIMITS["blur_ratio_max"]
                        and drift <= LIMITS["drift_max"],
                    corners=min(b["corners"]) >= LIMITS["corner_match_min"],
                    shadow=b["near"] >= LIMITS["shadow_near_min"]
                        and abs(b["far"]) < b["near"]*LIMITS["shadow_far_fraction_max"])
                report["passed"] &= all(d["checks"].values())
            report[theme] = dict(close_after_return=True, unassisted_round_trip=True,
                                 fits_at_1_5_without_center=desktop[3]["fits_before_center"], steps=desktop)
            print(theme, "1.5 fits before centring:", desktop[3]["fits_before_center"], flush=True)
    (OUT/"metrics.json").write_text(json.dumps(report, indent=2)+"\n")
