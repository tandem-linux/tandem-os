"""Offline Tk pixel check and timing. No guest input or visible window."""
import argparse
import io
import random
import statistics
import time
import tkinter as tk
from unittest.mock import patch
from PIL import Image, ImageChops, ImageTk
from paint import next_draw_ms, present
import transport
from test_transport import jpeg


def check(pic, expected):
    actual = ImageTk.getimage(pic).convert("RGB")
    assert actual.size == expected.size
    assert ImageChops.difference(expected, actual).getbbox() is None


def check_scaled_updates():
    rng = random.Random(72341)
    scene = Image.frombytes("RGB", (1440, 900), rng.randbytes(1440*900*3))
    active = None
    for size in [(1080, 675), (1199, 749), (1920, 1200)]:
        active = present(active, scene, size)
        check(active, scene.resize(size, Image.Resampling.BILINEAR))
        for box in [(0, 0, 1, 1), (1439, 899, 1440, 900), (675, 413, 835, 477),
                    (0, 0, 1440, 120), (40, 0, 41, 900), (82, 89, 1358, 790),
                    (674, 411, 827, 467)]:
            scene.paste(tuple(rng.randrange(256) for _ in range(3)), box)
            assert present(active, scene, size, box) is active
            check(active, scene.resize(size, Image.Resampling.BILINEAR))
    # The guest may change resolution while the Windows viewport stays fixed.
    scene = Image.new("RGB", (640, 400), "#124567")
    assert present(active, scene, size, (0, 0, *scene.size)) is active
    scene.paste("red", (300, 200, 301, 201))
    assert present(active, scene, size, (300, 200, 301, 201)) is active
    check(active, scene.resize(size, Image.Resampling.BILINEAR))


def check_window_damage():
    size = (1440, 900)
    full = (0, 0, *size)
    for target in (size, (1152, 720)):
        scene = Image.new("RGB", size, "#26374e")
        active = present(None, scene, target)
        for i, (boxes, local) in enumerate([
                ([(41, 57, 905, 557)], True),  # exactly a third
                ([(17, 41, 989, 641)], True),  # 45%
                ([(792, 0, 1440, 900)], True),
                ([(17, 41, 990, 641)], False),
                ([(0, 0, 640, 400), (800, 500, 1440, 900)], False)]):
            regions = []
            for box in boxes:
                scene.paste((20+i*40, 147, 192), box)
                regions = transport._accumulate(regions, box, size)
            assert regions == (boxes if local else [full])
            # Test the painter's own cutoff, independent of snapshot policy.
            damage = boxes[0] if len(boxes) == 1 else boxes
            with patch.object(active, "_tile", wraps=active._tile) as tile:
                assert present(active, scene, target, damage) is active
                assert tile.call_count == int(local)
            check(active, scene.resize(target, Image.Resampling.BILINEAR))


def check_bursts():
    size = (1440, 900)
    rng = random.Random(1546)
    reader = transport.LatestFrame()
    initial = jpeg(size, "#485170", surface=size)
    reader.receive(io.BytesIO(initial))
    scene = transport.compose(None, *reader.take())
    expected, _ = transport.read_update(io.BytesIO(initial), None)
    active = None
    for target in [size, (1080, 675), (1199, 749), (1920, 1200)]:
        active = present(active, scene, target)
        for boxes in [
                [(32, 34, 32, 32), (1376, 834, 32, 32)],
                [(0, 0, 1, 1), (1439, 899, 1, 1), (0, 899, 1, 1), (1439, 0, 1, 1)],
                [(60, 15, 31, 31), (87, 26, 32, 42), (1000, 28, 52, 32)],
                [(400, 600, 280, 3), (550, 500, 3, 150)],  # intersecting strips
                [(10, 33, 1390, 2), (20, 798, 1410, 2)],  # costly when scaled
                [(i*120, i*33, 13, 17) for i in range(9)],
                [(145, 90, 1050, 650), (91, 24, 2, 3)]]:
            for x, y, w, h in boxes:
                rgb = tuple(rng.randrange(256) for _ in range(3))
                packet = jpeg((w, h), rgb, (x, y), size)
                reader.receive(io.BytesIO(packet))
                expected, _ = transport.read_update(io.BytesIO(packet), expected)
            frame = reader.take()
            scene = transport.compose(scene, *frame)
            assert present(active, scene, target, frame[1]) is active
            check(active, expected.resize(target, Image.Resampling.BILINEAR))


def _union(regions, box, size):
    # Previous single-rectangle policy. Use the same decode, snapshot and
    # presentation path in both cases so only the damage policy changes.
    if regions:
        x, y, r, b = regions[0]
        box = min(x, box[0]), min(y, box[1]), max(r, box[2]), max(b, box[3])
    return [box]


def benchmark_bursts(root, canvas, n=30):
    size = (1440, 900)
    initial = jpeg(size, "#485170", surface=size)
    modes = {"union": _union, "bounded": transport._accumulate}
    for target in [size, (1080, 675)]:
        for label, positions in [("distant", [(32, 34), (1376, 834)]),
                                 ("near", [(32, 34), (50, 45)])]:
            packets = [[jpeg((32, 32), color, pos, size) for pos in positions]
                       for color in ("#d65828", "#158bc2")]
            timings = {k: [] for k in modes}
            readers = {k: transport.LatestFrame() for k in modes}
            scenes, images, items = {}, {}, {}
            for k, reader in readers.items():
                reader.receive(io.BytesIO(initial))
                scenes[k] = transport.compose(None, *reader.take())
                images[k] = present(None, scenes[k], target)
                items[k] = canvas.create_image(0, 0, anchor="nw", image=images[k])
            for i in range(n+4):
                for k in modes if i % 2 else reversed(modes):
                    reader = readers[k]
                    with patch("transport._accumulate", modes[k]):
                        start = time.perf_counter()
                        for packet in packets[i % 2]:
                            reader.receive(io.BytesIO(packet))
                        frame = reader.take()
                        scenes[k] = transport.compose(scenes[k], *frame)
                        images[k] = present(images[k], scenes[k], target, frame[1])
                        root.update_idletasks()
                        elapsed = time.perf_counter()-start
                    if i >= 4:
                        timings[k].append(elapsed*1000)
            expected = scenes["union"].resize(target, Image.Resampling.BILINEAR)
            for k in modes:
                check(images[k], expected)
                canvas.delete(items[k])
                print(target, label, k, "median ms", round(statistics.median(timings[k]), 3))


def run(source, n, bursts=False):
    assert [next_draw_ms(x) for x in (0, .0001, .002, .006, .007, .018)] == [7, 7, 5, 1, 1, 1]
    root = tk.Tk()
    root.withdraw()
    canvas = tk.Canvas(root)
    canvas.pack()
    item = canvas.create_image(0, 0, anchor="nw")
    try:
        flipped = source.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
        size = source.size
        active = present(None, source, size)
        canvas.itemconfig(item, image=active)
        check(active, source)
        changed = source.copy()
        for box in [(0, 0, 40, 10), (1400, 890, 1440, 900), (675, 413, 835, 477)]:
            changed.paste((223, 5, 24), box)
            assert present(active, changed, size, box) is active
            check(active, changed)
        scaled = (1080, 675)
        active = present(active, changed, scaled)
        check(active, changed.resize(scaled, Image.Resampling.BILINEAR))
        active = present(active, source, scaled)
        check(active, source.resize(scaled, Image.Resampling.BILINEAR))
        active = present(active, changed, size)
        check(active, changed)
        check_scaled_updates()
        check_window_damage()
        check_bursts()
        print("PASS native, scaled updates, disjoint bursts, edges, strips, size changes and full redraw")
        if bursts:
            benchmark_bursts(root, canvas)
        if not n:
            return
        small = (675, 413, 835, 477)
        for size, box in [(source.size, None), (source.size, small), (scaled, None),
                          (scaled, small), ((1199, 749), small), (scaled, (0, 0, 1440, 120))]:
            modified = flipped
            if box:
                modified = source.copy()
                modified.paste(flipped.crop(box), box)
            frames = [source, modified]
            # Alternate execution order so the modes see similar host load.
            modes = ("new", "full-paste", "reuse")
            images = dict.fromkeys(modes)
            items = {k: canvas.create_image(0, 0, anchor="nw") for k in modes}
            timings = {k: [] for k in modes}
            for i in range(n+4):
                frame = frames[i % 2]
                for impl in (modes if i % 2 else reversed(modes)):
                    active = images[impl]
                    start = time.perf_counter()
                    if impl in ("new", "full-paste"):
                        pic = frame if frame.size == size else frame.resize(size, Image.Resampling.BILINEAR)
                        if impl == "full-paste" and active is not None:
                            active.paste(pic)
                        else:
                            active = ImageTk.PhotoImage(pic)
                            canvas.itemconfig(items[impl], image=active)
                    else:
                        previous = active
                        active = present(active, frame, size, box)
                        if previous is not active:
                            canvas.itemconfig(items[impl], image=active)
                    images[impl] = active
                    root.update_idletasks()
                    if i >= 4:
                        timings[impl].append((time.perf_counter()-start)*1000)
            expected = frame if frame.size == size else frame.resize(size, Image.Resampling.BILINEAR)
            for impl in modes:
                check(images[impl], expected)
                canvas.delete(items[impl])
                print(size, box or "full", impl, "median ms", round(statistics.median(timings[impl]), 2))
    finally:
        root.destroy()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--benchmark", metavar="FRAME", help="1440 x 900 RGB test image")
    parser.add_argument("--benchmark-bursts", action="store_true", help="synthetic JPEG pairs, no guest required")
    args = parser.parse_args()
    source = Image.new("RGB", (1440, 900), "#485170")
    if args.benchmark:
        with Image.open(args.benchmark) as frame:
            assert frame.size == source.size
            source = frame.convert("RGB")
    run(source, 30 if args.benchmark else 0, args.benchmark_bursts)
