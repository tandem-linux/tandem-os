"""Windows VM viewer helpers. Decode every patch before dropping stale redraws."""
import io
import queue
import struct
import time
from PIL import Image


def read_update(pipe, scene):
    header = pipe.read(20)
    if len(header) != 20:
        raise EOFError()
    size, w, h, x, y = struct.unpack("<5I", header)
    if not (0 < size <= 32*1024*1024 and 0 < w <= 4096 and 0 < h <= 4096 and x < w and y < h):
        raise ValueError("Invalid display frame")
    payload = pipe.read(size)
    if len(payload) != size:
        raise EOFError()
    with Image.open(io.BytesIO(payload), formats=["JPEG"]) as change:
        if x+change.width > w or y+change.height > h:
            raise ValueError("Invalid damage region")
        if scene is None or scene.size != (w, h):
            if change.size != (w, h):
                raise ValueError("Missing initial display frame")
            scene = Image.new("RGB", (w, h))
        scene.paste(change, (x, y))
    return scene, size


def next_batch(events, blocking):
    # Keep both axes together. Collapse motion only between input boundaries,
    # so a queued click still lands at the position at which it happened.
    batch = []
    moving = False
    while len(batch) < 200:
        try:
            event = events.get(block=blocking and not batch)
        except queue.Empty:
            break
        if blocking and not batch:
            time.sleep(.003)
        if isinstance(event, tuple):
            if moving:
                del batch[-2:]
            batch.extend(event)
            moving = True
        else:
            batch.append(event)
            moving = False
    return batch
