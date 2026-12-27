"""Tk drawing on the UI thread. Keep the displayed image across updates."""
from PIL import Image, ImageTk

if __package__:
    from .transport import local_redraw
else:
    from transport import local_redraw


def next_draw_ms(elapsed):
    """Charge a GPU redraw to the 7 ms poll interval. Always yield to Tk."""
    return max(1, 7 - int(elapsed * 1000))


def _span(start, end, source, target):
    # Cover the bilinear filter footprint in output pixels in both directions.
    margin = (target + source - 1) // source
    return (max(0, start * target // source - margin),
            min(target, (end * target + source - 1) // source + margin))


class _Screen(ImageTk.PhotoImage):
    """Keep the horizontal pass between draws, only for a scaled viewport."""

    def __init__(self, scene, size):
        super().__init__(self.full(scene, size))

    def full(self, scene, size):
        self.source_size = scene.size
        self.rows = None
        if scene.size == size:
            return scene
        self.rows = scene.resize((size[0], scene.height), Image.Resampling.BILINEAR)
        return self.rows.resize(size, Image.Resampling.BILINEAR)

    def partial(self, scene, size, damage):
        boxes = damage if isinstance(damage, list) else [damage]
        area = scene.width * scene.height
        if not local_redraw(boxes, scene.size):
            return False
        # Each scaled tile resamples whole rows and columns. Several narrow
        # strips can cost more than a full redraw even with little dirty area.
        if self.rows is not None and len(boxes) > 1:
            work = sum((r-x)*scene.height + (b-y)*scene.width for x, y, r, b in boxes)
            if work * 2 >= area * 3:
                return False
        for box in boxes:
            self._tile(scene, size, box)
        return True

    def _tile(self, scene, size, box):
        x, y, right, bottom = box
        if self.rows is None:
            pixels = scene.crop(box)
        else:
            # Always sample each axis at its full length. A fractional resize
            # box can round differently from a full redraw, leaving seams.
            width, height = size
            left, end = _span(x, right, scene.width, width)
            top, stop = _span(y, bottom, scene.height, height)
            strip = scene.crop((0, y, scene.width, bottom))
            self.rows.paste(strip.resize((width, bottom-y), Image.Resampling.BILINEAR), (0, y))
            columns = self.rows.crop((left, 0, end, scene.height))
            scaled = columns.resize((end-left, height), Image.Resampling.BILINEAR)
            pixels = scaled.crop((0, top, end-left, stop))
            x, y = left, top
        tile = ImageTk.PhotoImage(pixels)
        self.tk.call(str(self), "copy", str(tile), "-to", x, y)


def present(photo, scene, size, box=None):
    if photo is None or (photo.width(), photo.height()) != size:
        return _Screen(scene, size)
    if box is not None and photo.source_size == scene.size and photo.partial(scene, size, box):
        return photo
    photo.paste(photo.full(scene, size))
    return photo
