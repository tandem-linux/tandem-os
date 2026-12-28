"""Windows VM viewer helpers. Decode every patch before dropping stale redraws."""
from collections import deque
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
    if box == (0, 0, *size):
        if patch.size != size:
            raise ValueError("Invalid display frame size")
        return patch if patch.mode == "RGB" else patch.convert("RGB")
    if scene is None or scene.size != size:
        raise ValueError("Missing initial display frame")
    if isinstance(box, list):
        for region, pixels in zip(box, patch, strict=True):
            scene.paste(pixels, region)
    else:
        scene.paste(patch, box)
    return scene


def read_update(pipe, scene):
    size, box, patch, count = read_patch(pipe)
    return compose(scene, size, box, patch), count


MAX_REGIONS = 8


def _area(box, pad=0):
    return (box[2] - box[0] + pad) * (box[3] - box[1] + pad)


def local_redraw(boxes, size):
    """One Tk tile stays cheaper up to 45%. Multiple tiles cost more."""
    area = size[0] * size[1]
    if len(boxes) == 1:
        return 20 * _area(boxes[0]) <= 9 * area
    return 0 < len(boxes) <= MAX_REGIONS and 3 * sum(map(_area, boxes)) < area


def _accumulate(regions, box, size):
    full = (0, 0, *size)
    if box == full or (regions and regions[0] == full):
        return [full]
    # A little extra area is cheaper than another pair of scaling passes
    # and Tk calls. Keep distant updates separate, even when they overlap
    # on one axis (e.g. clock and caret).
    for i in range(len(regions)-1, -1, -1):
        a = regions[i]
        union = (min(a[0], box[0]), min(a[1], box[1]), max(a[2], box[2]), max(a[3], box[3]))
        if _area(union, 24) <= _area(a, 24) + _area(box, 24):
            box = union
            regions.pop(i)
    regions.append(box)
    return regions if local_redraw(regions, size) else [full]


class LatestFrame:
    """Compose every packet, then snapshot bounded regions for a single redraw."""

    def __init__(self):
        self.lock = threading.Lock()
        self.scene = None
        self.damage = []
        self.closed = False

    def receive(self, pipe):
        size, box, patch, _ = read_patch(pipe)
        with self.lock:
            # Never apply a new stream's patches to the previous desktop.
            self.scene = compose(None if self.closed else self.scene, size, box, patch)
            self.closed = False
            self.damage = _accumulate(self.damage, box, size)

    def finish(self):
        with self.lock:
            self.closed = True

    def take(self):
        """Return (size, box, image) or (size, list of boxes, matching images)."""
        with self.lock:
            if not self.damage:
                return False if self.closed else None
            boxes, self.damage = self.damage, []
            if len(boxes) == 1:
                return self.scene.size, boxes[0], self.scene.crop(boxes[0])
            return self.scene.size, boxes, [self.scene.crop(box) for box in boxes]


class GpuInputQueue:
    """Keep one position per uninterrupted move, even if the pipe stalls."""

    def __init__(self):
        self.pending = deque()
        self.ready = threading.Condition()
        self.closed = False

    def put(self, event):
        with self.ready:
            if self.closed:
                return
            # A tuple holds x, y and optionally a button at those coordinates.
            # Only a plain x,y pair is replaceable.
            if isinstance(event, tuple) and self.pending:
                tail = self.pending[-1]
                if isinstance(tail, tuple) and len(tail) == 2:
                    self.pending[-1] = event
                    return
            self.pending.append(event)
            self.ready.notify()

    def get(self, block=True):
        with self.ready:
            while not self.pending:
                if not block:
                    raise queue.Empty
                if self.closed:
                    return None
                self.ready.wait()
            return self.pending.popleft()

    def get_nowait(self):
        return self.get(False)

    def close(self, discard=False):
        with self.ready:
            self.closed = True
            if discard:
                self.pending.clear()
            self.ready.notify_all()


def next_batch(events, blocking, motion_after=0):
    # Keep both axes together. Collapse motion only between input boundaries,
    # so a queued click still lands at the position at which it happened.
    batch = []
    moving = False
    coalesce = blocking
    while len(batch) < 200:
        try:
            event = events.get(block=blocking and not batch)
        except queue.Empty:
            # Send the leading point immediately. Rate-limit only trailing
            # motion, checking for keys and buttons between short sleeps.
            # A timed queue wait can take an entire Windows timer tick.
            if coalesce and moving:
                left = motion_after - time.perf_counter()
                if left > 0:
                    time.sleep(min(.00075, left))
                    continue
            break
        if event is None:
            break
        if isinstance(event, tuple):
            if moving:
                del batch[-2:]
            batch.extend(event)
            moving = len(event) == 2
            if not moving:
                coalesce = False
        else:
            coalesce = False
            batch.append(event)
            moving = False
    return batch
