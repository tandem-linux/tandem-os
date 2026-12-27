"""Measure the real desktop and a controlled background inside check-native-glass.sh."""
from contextlib import ExitStack
from io import BytesIO
import json
import os
from pathlib import Path
import runpy
import statistics
import subprocess as sp
import sys
import time
from PIL import Image, ImageChops, ImageStat

LAB = Path("/lab")
RUN = Path("/tmp/run")
OUT = Path("/shots")
if (not __debug__ or os.geteuid() == 0 or Path.cwd() != LAB
        or Path(__file__) != LAB / "native-glass.py" or Path("/run/user").exists()
        or any(k in os.environ for k in ("DISPLAY", "WAYLAND_DISPLAY", "NIRI_SOCKET", "SWAYSOCK"))):
    raise SystemExit("Use check-native-glass.sh")
common = runpy.run_path("/lab/niri-lab.py")
launch, wait, binding = (common[k] for k in ("launch", "wait", "binding"))
# The 908x580 floating surface is centred at scale 1. Verify its actual position
# by sampling all three opaque title buttons before relying on any other box.
X, Y, W, H = 266, 160, 908, 580
STRIPES = (396, 169, 518, 205)
GLASS = (614, 170, 652, 204)
PHOTO = (640, 286, 800, 442)
EXPOSED = (644, 76, 796, 96)
CONTROL = (50, 288, 150, 482)
LIMITS = dict(texture_min=1, blur_ratio_max=.50, control_max=1,
              background_delta_min=240, title_delta_min=30, photo_delta_max=1,
              corner_min=.90, near_min=.04, far_fraction_max=.60,
              glyph_pixels_min=16, contrast_min=4.5)
LOWER = (162, 74, 908, 580)
UPPER = (452, 292, 826, 452)
SCREEN = (1440, 900)
if os.getenv("COMPACT_MENU") == "1":
    assert sys.argv[1:] == ["--unified"] and os.getenv("MENU_LAYER") == "1"
    SCREEN = (1024,540)
    LOWER = (86,58,644,388)
    UPPER = (359,82,620,374)
RIDGE = (553, 300, 763, 338)
CONTROLS = ((218, 294, 372, 530), (533, 377, 1190, 662), (1340, 266, 1420, 650))
if sys.argv[1:] in (["--unified"], ["--unified-lock"]) and os.getenv("MENU_LAYER") != "1":
    # Keep the in-desktop window menu unobstructed at its default position.
    LOWER = (470, 74, 908, 580)
    UPPER = (136, 292, 826, 452)
    RIDGE = (636, 300, 802, 338)
    CONTROLS = ((1020, 330, 1190, 540), (244, 390, 810, 654), (35, 292, 80, 650))
OVERLAP_LIMITS = dict(texture_min=1, blur_ratio_max=.5, control_max=1,
                      correlation_min=.90, title_delta_min=2)


def capture(parent, env):
    assert (RUN / parent).is_socket() and not Path("/tmp/.X11-unix").exists()
    local = dict(env, WAYLAND_DISPLAY=parent)
    grim = "/usr/bin/grim"
    if Path("/sway").is_dir():
        grim = "/sway/bin/grim"
        local["LD_LIBRARY_PATH"] = "/sway/lib/x86_64-linux-gnu"
    im = Image.open(BytesIO(sp.check_output([grim, "-t", "ppm", "-"], env=local, timeout=6)))
    assert im.size == SCREEN and im.mode == "RGB"
    im.load()
    return im


def start_niri(stack, parent, env, blur, overlap=False, unified=False):
    config = Path("/tmp/native.kdl")
    config.write_text("""
xwayland-satellite { off; }
animations { off; }
hotkey-overlay { skip-at-startup; }
cursor { hide-after-inactive-ms 100; }
layout {
    gaps 0
    default-column-width { proportion 1.0; }
    focus-ring { off; }
    border { off; }
}
blur { passes 3; offset 3; noise 0; saturation 1.0; }
window-rule {
    match app-id="^org[.]tandem[.]LabOwn$"
    open-floating true
    geometry-corner-radius 22
    clip-to-geometry true
    draw-border-with-background false
    shadow { on; softness 30; spread 4; offset x=0 y=12; color "#00000050"; }
    background-effect { blur BLUR; xray false; }
}
""".replace("BLUR", str(blur and not overlap).lower()))
    if unified:
        with config.open("a") as stream:
            stream.write('workspace "TandemDesk"\nworkspace "TandemShelf"\n')
    if overlap:
        # Only the upper pane differs across the two trials. Avoid an
        # unrelated change to the lower frame or an IPC move after mapping.
        with config.open("a") as stream:
            for title, (x, y, _, _) in (("TandemLower", LOWER), ("TandemUpper", UPPER)):
                stream.write(f"""
window-rule {{
    match app-id="^org[.]tandem[.]LabOwn$" title="^{title}$"
    default-floating-position x={x} y={y} relative-to="top-left"
    background-effect {{ blur {str(blur and (unified or title=="TandemUpper")).lower()}; xray false; }}
}}
""")
    if (unified and os.getenv("TITLE_BLUR")) or sys.argv[1:] in (["--scale"], ["--scale-fit"]):
        # Enable only the client-requested region. Explicit true would
        # apply even in the absence of a working Wayland extension.
        source=config.read_text()
        for value in ("true","false"):
            source=source.replace(f"background-effect {{ blur {value}; xray false; }}",
                                  "background-effect { xray false; }")
        config.write_text(source)
    if unified and os.getenv("MENU_LAYER") == "1":
        # This rule is independent of the previews' client-requested blur
        # regions. Keep the menu above the lower window, not in a clear gap.
        with config.open("a") as stream:
            stream.write("""
layer-rule {
    match namespace="^tandem-menu$"
    background-effect { xray false; }
}
""")
    ne = dict(env, WAYLAND_DISPLAY=parent, WINIT_UNIX_BACKEND="wayland", RUST_LOG="warn")
    if Path("/niri-libs").is_dir():
        ne.update(LD_LIBRARY_PATH="/niri-libs")
    cmd = LAB / "niri"
    version = sp.check_output([cmd, "--version"], env=ne, timeout=4, text=True)
    assert version.split()[:2] == ["niri", "26.04"]
    sp.run([cmd, "validate", "-c", config], env=ne, timeout=5, check=True)
    niri = launch(stack, "niri", [cmd, "-c", config], ne)
    ipc = wait(niri, lambda: next(RUN.glob(f"niri.wayland-*.{niri.pid}.sock"), None))
    display = ipc.name.split(".")[1]
    assert display != parent and (RUN / display).is_socket()
    return niri, ipc, display


def trial(parent, env, theme, blur, target, overlap=False):
    with ExitStack() as stack:
        niri, ipc, display = start_niri(stack, parent, env, blur, overlap)
        qt = dict(env, WAYLAND_DISPLAY=display, QT_QPA_PLATFORM="wayland",
                  QT_QUICK_BACKEND="software", QT_WAYLAND_SHELL_INTEGRATION="xdg-shell")
        if Path("/qt/lib").is_dir():
            qt.update(QT_PLUGIN_PATH="/qt/plugins", QML2_IMPORT_PATH="/qt/qml",
                      LD_LIBRARY_PATH="/qt/lib")
        glass = dict(qt, TANDEM_LAB_THEME=theme, TANDEM_LAB_GLASS="1")
        if target:
            scene = launch(stack, "chart", [LAB/"client", "scene", LAB/"GlassTarget.qml"],
                           dict(glass, TANDEM_LAB_DYNAMIC="1"))
            wait(scene, lambda: "LAB frame 1440x900" in scene.log.read_text())
        else:
            scene = launch(stack, "desktop", ["/desktop/tandem-os", "--windowed", "--fresh",
                                              "--offline", "--reduced-motion", "--"+theme],
                           dict(qt, QT_WAYLAND_DISABLE_WINDOWDECORATION="1"))
            def active():
                with common["connection"](ipc, niri) as sock:
                    sock.sendall(b'"FocusedWindow"\n')
                    with sock.makefile("rb") as reader:
                        row = json.loads(reader.readline(16384))["Ok"]["FocusedWindow"]
                return row and row["pid"] == scene.pid and row["is_focused"]
            wait(scene, active)
        time.sleep(.75 if target else 1.3)
        if overlap:
            return capture_pair(stack, scene, niri, ipc, glass, parent, env)
        bare = capture(parent, env)
        viewer = launch(stack, "preview", [LAB/"client", "own", LAB/"NativeGlass.qml"], glass)
        key = wait(viewer, lambda: binding(ipc, niri, viewer))
        wait(viewer, lambda: "LAB frame 908x580 scale 1.00 bar 54" in viewer.log.read_text())
        assert "NATIVE glass 0 22 54" in viewer.log.read_text(), viewer.log.read_text()[-400:]
        time.sleep(.62)
        first = capture(parent, env)
        # Only mutate the calibration client. The viewer is never respawned
        # or instructed to redraw and it cannot read the chart's pixels.
        changed = None
        if target and blur:
            scene.stdin.write(b"1")
            scene.stdin.flush()
            wait(scene, lambda: "LAB settled" in scene.log.read_text())
            time.sleep(.42)
            changed = capture(parent, env)
        assert scene.poll() is None and binding(ipc, niri, viewer) == key
        for proc in (scene, viewer):
            assert ".qml:" not in proc.log.read_text(), proc.log.read_text()[-400:]
        return bare, first, changed


def avg(image, region):
    return ImageStat.Stat(image.crop(region).convert("L")).mean[0]


def diff(a, b, region):
    return ImageStat.Stat(ImageChops.difference(a.crop(region).convert("L"),
                                               b.crop(region).convert("L"))).mean[0]


def texture(image, region=STRIPES):
    x0, y0, x1, y1 = region
    return diff(image, image.crop((1, 0, image.width, image.height)), (x0, y0, x1, y1))


def maxerr(c1, c2):
    return max(abs(a-b) for a, b in zip(c1, c2))


def check_buttons(image, left=X, top=Y):
    for x, rgb in [(28, (255, 100, 93)), (49, (255, 190, 64)), (71, (79, 202, 134))]:
        sample = image.getpixel((left+x, top+27))
        assert maxerr(sample, rgb) <= 5, (x, sample)


def capture_pair(stack, scene, niri, ipc, glass, parent, env):
    def preview(slot, rect):
        left, top, width, height = rect
        child = launch(stack, f"slot-{slot}", [LAB/"client", "own", LAB/"NativeOverlap.qml"],
                       dict(glass, TANDEM_LAB_SLOT=str(slot)))
        key = wait(child, lambda: binding(ipc, niri, child))
        wait(child, lambda: f"LAB frame {width}x{height} scale 1.00 bar 54" in child.log.read_text())
        log = child.log.read_text()
        assert "NATIVE glass 0 22 54" in log and f"OVERLAP photo {slot-1}" in log, log[-500:]
        time.sleep(.65)
        image = capture(parent, env)
        check_buttons(image, left, top)
        return child, key, image

    lower, first, ridge = preview(2, LOWER)
    upper, last, both = preview(1, UPPER)
    assert first[0] != last[0] and first[1] == last[1]
    assert binding(ipc, niri, upper) == last
    assert len({scene.pid, lower.pid, upper.pid}) == 3
    for proc in (scene, lower, upper):
        assert proc.poll() is None and ".qml:" not in proc.log.read_text(), proc.log.read_text()[-400:]
    return ridge, both


def measure_pair(theme, parent, env):
    (lower_a, off), (lower_b, on) = [trial(parent, env, theme, blur, False, True)
                                      for blur in (False, True)]
    return compare_pair(theme, lower_a, off, lower_b, on)


def compare_pair(theme, lower_a, off, lower_b, on):
    for key, image in (("off", off), ("on", on)):
        image.save(OUT/f"{theme}-{key}.jpg", quality=92, subsampling=0)
        image.crop((UPPER[0]-20, UPPER[1]-42, UPPER[0]+UPPER[2]+20, UPPER[1]+80)).save(OUT/f"{theme}-{key}-bar.jpg", quality=96, subsampling=0)
    # Correlate local horizontal differences with the underlying photo.
    # The vertical tint gradient cancels between horizontally adjacent pixels.
    def gradients(im):
        roi = im.crop(RIDGE).convert("L")
        pix = roi.load()
        return [pix[x+1, y] - pix[x, y] for y in range(roi.height) for x in range(roi.width-1)]
    sharp = texture(off, RIDGE)
    blurred = texture(on, RIDGE)
    values = dict(texture_off=sharp, texture_on=blurred, texture_ratio=blurred/max(sharp, .001),
                  ridge_correlation=statistics.correlation(gradients(lower_a), gradients(off)),
                  title_delta=diff(off, on, RIDGE), bare_delta=diff(lower_a, lower_b, RIDGE),
                  lower_photo_delta=diff(off, on, CONTROLS[0]),
                  upper_photo_delta=diff(off, on, CONTROLS[1]),
                  desktop_delta=diff(off, on, CONTROLS[2]))
    limits = OVERLAP_LIMITS
    values["checks"] = {
        "ridge_through_title": values["ridge_correlation"] >= limits["correlation_min"],
        "strong_texture": sharp > limits["texture_min"],
        "blur": values["texture_ratio"] < limits["blur_ratio_max"],
        "visible_delta": values["title_delta"] > limits["title_delta_min"],
        "controls": max(values[k] for k in ("bare_delta", "lower_photo_delta",
                        "upper_photo_delta", "desktop_delta")) < limits["control_max"],
    }
    print(theme, json.dumps(values), flush=True)
    return values


def corners(image):
    # Compare each radial sample to an interior pixel on its own scanline.
    # The calibration background is uniform at all four corners.
    rates = {}
    for bottom in (False, True):
        for right in (False, True):
            name = ("bottom" if bottom else "top") + ("_right" if right else "_left")
            inner, outer = [], []
            for y in range(18):
                py = Y + (H-1-y if bottom else y)
                ref = image.getpixel((X + (W-42 if right else 41), py))
                for x in range(22):
                    px = X + (W-1-x if right else x)
                    d2 = (21.5-x)**2 + (21.5-y)**2
                    err = maxerr(image.getpixel((px, py)), ref)
                    if d2 <= 18**2:
                        inner.append(err <= 4)
                    if d2 >= 25**2:
                        outer.append(err > 8)
            rates[name] = [statistics.mean(inner), statistics.mean(outer)]
    return rates


def luminance(pixel):
    def linear(v):
        v /= 255
        return v/12.92 if v <= .04045 else ((v+.055)/1.055)**2.4
    return sum(linear(x)*k for x, k in zip(pixel, (.2126, .7152, .0722)))


def contrast(image, theme):
    # Sample the actual ink of the title, excluding partially covered pixels.
    # The black/white panel extends under the text and both flanks.
    ink = (25, 37, 55) if theme == "light" else (239, 245, 255)
    ratios = []
    for y in range(Y+12, Y+42):
        bg = statistics.median(luminance(image.getpixel((x, y)))
                               for x in (*range(654, 668), *range(772, 786)))
        for x in range(674, 766):
            pixel = image.getpixel((x, y))
            if maxerr(pixel, ink) <= 6:
                a, b = sorted((luminance(pixel), bg))
                ratios.append((b+.05)/(a+.05))
    return dict(core_pixels=len(ratios), minimum=min(ratios, default=0))


def shadow(bare, image):
    def sample(d):
        r = (X+250, Y+H+d, X+W-100, Y+H+d+10)
        return 1 - avg(image, r) / max(1, avg(bare, r))
    return dict(near=sample(4), far=sample(40))


def measure(theme, parent, env):
    charts = [trial(parent, env, theme, b, True) for b in (False, True)]
    desktops = [trial(parent, env, theme, b, False) for b in (False, True)]
    (plain, off, _), (base, on, changed) = charts
    (desk0, no, _), (desk1, yes, _) = desktops
    for img in (off, on, changed, no, yes):
        check_buttons(img)
    for key, img in (("on", yes), ("off", no)):
        img.save(OUT/f"{theme}-{key}.jpg", quality=94, subsampling=0)
    for key, img in (("chart-off", off), ("chart-on", on), ("chart-white", changed)):
        img.crop((218, 55, 1222, 252)).save(OUT/f"{theme}-{key}.jpg", quality=95, subsampling=0)
    ctr = {name: contrast(img, theme) for name, img in
           (("desktop", yes), ("black", on), ("white", changed))}
    ratios = corners(on)
    shade = shadow(base, on)
    data = dict(texture_off=texture(off), texture_on=texture(on),
                outside_delta=diff(off, on, CONTROL), chart_drift=diff(plain, base, STRIPES),
                title_delta=diff(on, changed, GLASS), background_delta=diff(on, changed, EXPOSED),
                photo_delta=diff(on, changed, PHOTO), shadow=shade, corners=ratios,
                contrast=ctr, desktop=dict(title_delta=diff(no, yes, GLASS),
                bare_delta=diff(desk0, desk1, GLASS), shadow=shadow(desk1, yes),
                photo_delta=diff(no, yes, PHOTO)))
    data["texture_ratio"] = data["texture_on"] / max(.001, data["texture_off"])
    tests = {
        "blur": data["texture_off"] > LIMITS["texture_min"]
                and data["texture_ratio"] < LIMITS["blur_ratio_max"],
        "controls": max(data["outside_delta"], data["chart_drift"], data["desktop"]["bare_delta"])
                    < LIMITS["control_max"],
        "replacement": data["title_delta"] > LIMITS["title_delta_min"]
                       and data["background_delta"] > LIMITS["background_delta_min"],
        "opaque_photo": max(data["photo_delta"], data["desktop"]["photo_delta"]) < LIMITS["photo_delta_max"],
        "shadow": shade["near"] >= LIMITS["near_min"]
                  and abs(shade["far"]) < LIMITS["far_fraction_max"] * shade["near"],
        "corners": min(min(pair) for pair in ratios.values()) >= LIMITS["corner_min"],
        "contrast": all(v["core_pixels"] >= LIMITS["glyph_pixels_min"]
                        and v["minimum"] >= LIMITS["contrast_min"] for v in ctr.values()),
    }
    data["checks"] = tests
    print(theme, json.dumps(data), flush=True)
    return data


def main():
    os.umask(0o077)
    RUN.mkdir(mode=0o700)
    Path("/tmp/home").mkdir()
    env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME="/tmp/home",
               XDG_RUNTIME_DIR=str(RUN), XDG_SESSION_TYPE="wayland",
               DBUS_SESSION_BUS_ADDRESS="unix:path=/tmp/no-bus",
               DBUS_SYSTEM_BUS_ADDRESS="unix:path=/tmp/no-bus",
               LIBGL_ALWAYS_SOFTWARE="1", TANDEM_PRIVATE_LAB="1")
    cfg = Path("/tmp/sway.conf")
    cfg.write_text(f"xwayland disable\noutput * mode {SCREEN[0]}x{SCREEN[1]} scale 1\n"
                   "focus_follows_mouse no\ndefault_border none\n")
    sway = "/usr/bin/sway"
    se = dict(env, WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_HEADLESS_OUTPUTS="1",
              WLR_LIBINPUT_NO_DEVICES="1")
    if Path("/sway").is_dir():
        sway = "/sway/bin/sway"
        se.update(LD_LIBRARY_PATH="/sway/lib/x86_64-linux-gnu", XDG_DATA_DIRS="/sway/share:/usr/share")
    with ExitStack() as stack:
        outer = launch(stack, "sway", [sway, "-c", cfg], se)
        parent = wait(outer, lambda: next((p.name for p in RUN.glob("wayland-*") if p.is_socket()), None))
        if sys.argv[1:] in (["--scale"], ["--scale-fit"]):
            runpy.run_path("/lab/niri-scale.py")["exercise"](globals(), parent, env, sys.argv[1] == "--scale-fit")
            return
        if sys.argv[1:] in (["--unified"], ["--unified-lock"]):
            runpy.run_path("/lab/niri-pair.py")["exercise"](globals(), parent, env, se)
            return
        report = dict(niri="26.04", renderer="software", desktop_size=[1440, 900],
                      preview_rect=[X, Y, W, H], limits=LIMITS)
        overlap = sys.argv[1:] == ["--overlap"]
        if overlap:
            report = dict(niri="26.04", renderer="software", desktop_size=[1440, 900],
                          lower_rect=LOWER, upper_rect=UPPER, ridge=RIDGE, limits=OVERLAP_LIMITS)
        for theme in ("light", "dark"):
            report[theme] = (measure_pair if overlap else measure)(theme, parent, env)
        report["passed"] = all(all(report[t]["checks"].values()) for t in ("light", "dark"))
        (OUT/"metrics.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
