"""Compare Tk redraw intervals on a busy, hidden viewer. No VM or input injection."""
import argparse
import statistics
import time
import tkinter as tk

from PIL import Image
from paint import next_draw_ms, present


def measure(root, canvas, frames, size, box, adaptive):
    image = present(None, frames[0], size)
    item = canvas.create_image(0, 0, anchor="nw", image=image)
    stamps = []
    # Run the real Tk timer. A requested 7 ms is not necessarily a 7 ms wait.
    def draw():
        started = time.monotonic()
        stamps.append(started)
        if len(stamps) == 20:
            root.quit()
            return
        present(image, frames[len(stamps) % 2], size, box)
        wait = next_draw_ms(time.monotonic() - started) if adaptive else 7
        root.after(wait, draw)

    root.after(10, draw)
    root.mainloop()
    canvas.delete(item)
    return [1000 * (b - a) for a, b in zip(stamps[4:], stamps[5:])]


def run(source):
    root = tk.Tk()
    root.withdraw()
    canvas = tk.Canvas(root)
    canvas.pack()
    try:
        flipped = source.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
        for size in (source.size, (1080, 675)):
            for box in (None, (675, 413, 835, 477)):
                changed = source.copy()
                if box:
                    changed.paste(flipped.crop(box), box)
                else:
                    changed = flipped
                timings = {False: [], True: []}
                for adaptive in (False, True, True, False):
                    timings[adaptive] += measure(root, canvas, (source, changed), size, box, adaptive)
                print(size, "partial" if box else "full", "median interval ms (fixed, adaptive)",
                      *(round(statistics.median(samples), 2) for samples in timings.values()))
    finally:
        root.destroy()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frame", help="1440 x 900 test image")
    with Image.open(parser.parse_args().frame) as frame:
        assert frame.size == (1440, 900)
        run(frame.convert("RGB"))
