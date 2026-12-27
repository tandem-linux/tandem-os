"""Windows VM viewer helpers. Decode every patch before dropping stale redraws."""
import io
import queue
import struct
import threading
import time
from PIL import Image


def read_patch(pipe):
    header = pipe.read(20)
    if len(header) != 20:
        raise EOFError()
    size, w, h, x, y = struct.unpack("<5I", header)
    if (size, w, h, x, y) == (0, 1440, 900, 0, 0):
        # Drop the last user frame while SDDM switches Wayland sessions.
        return (w, h), (0, 0, w, h), Image.new("RGB", (w, h), "#122439"), 0
    if not (0 < size <= 32*1024*1024 and 0 < w <= 4096 and 0 < h <= 4096 and x < w and y < h):
        raise ValueError("Invalid display frame")
    payload = pipe.read(size)
    if len(payload) != size:
        raise EOFError()
    with Image.open(io.BytesIO(payload), formats=["JPEG"]) as change:
        if x+change.width > w or y+change.height > h:
            raise ValueError("Invalid damage region")
        # Finish decoding before taking any lock shared with the UI thread.
        change.load()
        return (w, h), (x, y, x+change.width, y+change.height), change, size


def compose(scene, size, box, patch):
    if scene is None or scene.size != size:
        if patch.size != size:
            raise ValueError("Missing initial display frame")
        scene = Image.new("RGB", size)
    scene.paste(patch, box)
    return scene


def read_update(pipe, scene):
    size, box, patch, count = read_patch(pipe)
    return compose(scene, size, box, patch), count


class LatestFrame:
    """Merge every packet, then snapshot just the area due for the next draw."""

    def __init__(self):
        self.lock = threading.Lock()
        self.scene = self.damage = None
        self.closed = False

    def receive(self, pipe):
        size, box, patch, _ = read_patch(pipe)
        with self.lock:
            resized = self.scene is None or self.scene.size != size
            self.scene = compose(self.scene, size, box, patch)
            if self.damage and not resized:
                x, y, right, bottom = self.damage
                box = (min(x, box[0]), min(y, box[1]), max(right, box[2]), max(bottom, box[3]))
            self.damage = box

    def finish(self):
        with self.lock:
            self.closed = True

    def take(self):
        with self.lock:
            if not self.damage:
                return False if self.closed else None
            box, self.damage = self.damage, None
            return self.scene.size, box, self.scene.crop(box)


def next_batch(events, blocking):
    # Keep both axes together. Collapse motion only between input boundaries,
    # so a queued click still lands at the position at which it happened.
    batch = []
    moving = False
    coalesce = blocking
    while len(batch) < 200:
        try:
            event = events.get(block=blocking and not batch)
        except queue.Empty:
            # Drain already queued keys and clicks first. Only pure motion
            # gets one coalescing window. A timed queue wait can take an
            # entire Windows timer tick even when the timeout is just 3 ms.
            if coalesce and moving:
                coalesce = False
                time.sleep(.003)
                continue
            break
        if isinstance(event, tuple):
            if moving:
                del batch[-2:]
            batch.extend(event)
            moving = True
        else:
            coalesce = False
            batch.append(event)
            moving = False
    return batch
