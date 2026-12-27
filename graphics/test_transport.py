"""Run with python -B graphics/test_transport.py. No VM or GUI required."""
import io
import queue
import struct
import unittest
from PIL import Image
from transport import next_batch, read_update


def jpeg(size, color, pos=(0, 0), surface=(10, 10)):
    out = io.BytesIO()
    Image.new("RGB", size, color).save(out, "JPEG")
    payload = out.getvalue()
    return struct.pack("<5I", len(payload), *surface, *pos) + payload


class Transport(unittest.TestCase):
    def test_compose(self):
        pipe = io.BytesIO(jpeg((10, 10), "black") + jpeg((2, 3), "white", (2, 4))
                          + jpeg((2, 3), "white", (8, 7)))
        scene, _ = read_update(pipe, None)
        first = scene.copy()
        scene, _ = read_update(pipe, scene)
        scene, _ = read_update(pipe, scene)
        self.assertEqual(first.getpixel((2, 4)), (0, 0, 0))
        for pos in [(2, 4), (9, 9)]:
            self.assertEqual(scene.getpixel(pos), (255, 255, 255))
        self.assertEqual(scene.getpixel((3, 7)), (0, 0, 0))

    def test_invalid(self):
        scene = Image.new("RGB", (10, 10))
        with self.assertRaises(ValueError):
            read_update(io.BytesIO(jpeg((2, 3), "white")), None)
        with self.assertRaises(ValueError):
            read_update(io.BytesIO(jpeg((2, 3), "white", (9, 8))), scene)
        with self.assertRaises(EOFError):
            read_update(io.BytesIO(jpeg((10, 10), "black")[:-1]), None)

    def test_motion_does_not_cross_a_click(self):
        events = queue.SimpleQueue()
        for event in [(1, 2), (3, 4), "down", (5, 6), (7, 8), "up", (9, 10), "ctrl"]:
            events.put(event)
        self.assertEqual(next_batch(events, True), [3, 4, "down", 7, 8, "up", 9, 10, "ctrl"])
        self.assertEqual(next_batch(events, False), [])


if __name__ == "__main__":
    unittest.main()
