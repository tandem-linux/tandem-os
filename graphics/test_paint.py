"""Offline Tk pixel check and timing. No guest input or visible window."""
import argparse
import random
import statistics
import time
import tkinter as tk
from PIL import Image, ImageChops, ImageTk
from paint import next_draw_ms, present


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


def run(source, n):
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
        print("PASS native, scaled partial updates, edges, strips, size changes and full redraw")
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
    args = parser.parse_args()
    source = Image.new("RGB", (1440, 900), "#485170")
    if args.benchmark:
        with Image.open(args.benchmark) as frame:
            assert frame.size == source.size
            source = frame.convert("RGB")
    run(source, 30 if args.benchmark else 0)
