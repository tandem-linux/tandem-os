"""Offline Tk pixel check and timing. No guest input or visible window."""
import argparse
import statistics
import time
import tkinter as tk
from PIL import Image, ImageChops, ImageTk
from paint import present


def check(pic, expected):
    actual = ImageTk.getimage(pic).convert("RGB")
    assert actual.size == expected.size
    assert ImageChops.difference(expected, actual).getbbox() is None


def run(source, n):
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
        active = present(active, source, scaled, box)
        check(active, source.resize(scaled, Image.Resampling.BILINEAR))
        active = present(active, changed, size)
        check(active, changed)
        print("PASS native, partial updates, scaling, size changes and full redraw")
        if not n:
            return
        for size, box in [(source.size, None), (source.size, (675, 413, 835, 477)), (scaled, None)]:
            modified = flipped
            if box:
                modified = source.copy()
                modified.paste(flipped.crop(box), box)
            frames = [source, modified]
            for impl in ("new", "reuse"):
                active = None
                samples = []
                for i in range(n+4):
                    frame = frames[i % 2]
                    start = time.perf_counter()
                    if impl == "new":
                        pic = frame if frame.size == size else frame.resize(size, Image.Resampling.BILINEAR)
                        active = ImageTk.PhotoImage(pic)
                        canvas.itemconfig(item, image=active)
                    else:
                        previous = active
                        active = present(active, frame, size, box)
                        if previous is not active:
                            canvas.itemconfig(item, image=active)
                    root.update_idletasks()
                    if i >= 4:
                        samples.append((time.perf_counter()-start)*1000)
                expected = frame if frame.size == size else frame.resize(size, Image.Resampling.BILINEAR)
                check(active, expected)
                print(size, box or "full", impl, "median ms", round(statistics.median(samples), 2))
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
