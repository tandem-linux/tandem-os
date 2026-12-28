"""Run with python -B graphics/test_transport.py. No VM or GUI required."""
import io
import queue
import struct
import unittest
from unittest.mock import patch
from PIL import Image, ImageChops
from transport import MAX_REGIONS, LatestFrame, compose, next_batch, read_update


def jpeg(size, color, pos=(0, 0), surface=(10, 10)):
    out = io.BytesIO()
    Image.new("RGB", size, color).save(out, "JPEG")
    payload = out.getvalue()
    return struct.pack("<5I", len(payload), *surface, *pos) + payload


class Transport(unittest.TestCase):
    def test_logout_clears_the_whole_desktop(self):
        previous = Image.new("RGB", (1440, 900), "white")
        clear = struct.pack("<5I", 0, 1440, 900, 0, 0)
        scene, length = read_update(io.BytesIO(clear), previous)
        self.assertEqual(length, 0)
        self.assertEqual(scene.getcolors(), [(1440*900, (18, 36, 57))])
        with self.assertRaises(ValueError):
            read_update(io.BytesIO(struct.pack("<5I", 0, 1440, 900, 1, 0)), scene)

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

    def test_queued_keys_clicks_and_nonblocking_motion_do_not_wait(self):
        with patch("transport.time.sleep") as sleep:
            events = queue.SimpleQueue()
            events.put("key")
            self.assertEqual(next_batch(events, True), ["key"])
            for e in [(1, 2), (3, 4), "down", (5, 6)]:
                events.put(e)
            self.assertEqual(next_batch(events, True), [3, 4, "down", 5, 6])
            events.put((7, 8))
            self.assertEqual(next_batch(events, False), [7, 8])
            sleep.assert_not_called()

    def test_leading_motion_is_immediate_and_tail_keeps_latest_coordinates(self):
        events = queue.SimpleQueue()
        for p in [(1, 2), (3, 4)]:
            events.put(p)
        now = 0.
        def advance(delay):
            nonlocal now
            self.assertGreater(delay, 0)
            self.assertLessEqual(delay, .001)
            now += delay
            events.put((7, 8))
        with patch("transport.time.perf_counter", lambda: now), patch("transport.time.sleep", advance):
            self.assertEqual(next_batch(events, True), [3, 4])
            self.assertEqual(now, 0.)
            events.put((5, 6))
            self.assertEqual(next_batch(events, True, .003), [7, 8])
            self.assertAlmostEqual(now, .003)

    def test_key_or_click_interrupts_the_motion_limit(self):
        for boundary, expected in [("key", [1, 2, "key"]), ((3, 4, "down"), [3, 4, "down"])]:
            events = queue.SimpleQueue()
            events.put((1, 2))
            with patch("transport.time.perf_counter", return_value=1.), \
                 patch("transport.time.sleep", side_effect=lambda delay: events.put(boundary)) as sleep:
                self.assertEqual(next_batch(events, True, 1.003), expected)
                sleep.assert_called_once()

    def test_burst_matches_sequential_decode(self):
        size = (1440, 900)
        reader = LatestFrame()
        first = jpeg(size, "black", surface=size)
        reader.receive(io.BytesIO(first))
        scene, _ = read_update(io.BytesIO(first), None)
        canvas = compose(None, *reader.take())
        self.assertIsNone(reader.take())
        for i in range(600):
            block = jpeg((20, 20), (i % 255, 240, 80),
                         (i*17 % 1421, i*9 % 881), size)
            reader.receive(io.BytesIO(block))
            scene, _ = read_update(io.BytesIO(block), scene)
            if i % 10 == 9:
                frame = reader.take()
                patches = frame[2] if isinstance(frame[2], list) else [frame[2]]
                self.assertLess(sum(p.width*p.height for p in patches), size[0]*size[1])
                canvas = compose(canvas, *frame)
                self.assertIsNone(ImageChops.difference(canvas, scene).getbbox())
                self.assertIsNone(reader.take())

    def test_separate_regions_and_snapshot_ownership(self):
        size = (1440, 900)
        reader = LatestFrame()
        reader.receive(io.BytesIO(jpeg(size, "black", surface=size)))
        canvas = compose(None, *reader.take())
        for pos, color in [((32, 34), "red"), ((1376, 834), "white"), ((32, 34), "blue")]:
            reader.receive(io.BytesIO(jpeg((32, 32), color, pos, size)))
        snapshot = reader.take()
        self.assertCountEqual(snapshot[1], [(32, 34, 64, 66), (1376, 834, 1408, 866)])
        self.assertEqual(sum(p.width*p.height for p in snapshot[2]), 2048)
        # More input between take() and drawing cannot change the snapshot.
        reader.receive(io.BytesIO(jpeg((32, 32), "black", (32, 34), size)))
        canvas = compose(canvas, *snapshot)
        self.assertGreater(canvas.getpixel((32, 34))[2], 250)
        self.assertEqual(canvas.getpixel((1376, 834)), (255, 255, 255))
        canvas = compose(canvas, *reader.take())
        self.assertEqual(canvas.getpixel((32, 34)), (0, 0, 0))
        self.assertEqual(canvas.getpixel((1376, 834)), (255, 255, 255))

    def test_bounded_damage_and_reconnect(self):
        size = (1440, 900)
        full = (0, 0, *size)
        reader = LatestFrame()
        def send(dim, pos=(0, 0), color="white"):
            reader.receive(io.BytesIO(jpeg(dim, color, pos, size)))
        send(size, color="black")
        reader.take()
        for i in range(MAX_REGIONS+1):
            send((2, 2), (i*80, 0))
        send((2, 2), (0, 100))
        frame = reader.take()
        self.assertEqual(frame[1], full)
        self.assertEqual(frame[2].getpixel((0, 100)), (255, 255, 255))
        send((1440, 150))
        send((1440, 150), (0, 750))
        self.assertEqual(reader.take()[1], full)
        send((2, 2))
        send((2, 2), (500, 100))
        reader.receive(io.BytesIO(struct.pack("<5I", 0, *size, 0, 0)))
        send((2, 2), (7, 7))
        frame = reader.take()
        self.assertEqual(frame[1], full)
        self.assertEqual(frame[2].getpixel((0, 0)), (18, 36, 57))
        self.assertEqual(frame[2].getpixel((7, 7)), (255, 255, 255))
        reader.finish()
        with self.assertRaises(ValueError):
            send((2, 2))
        send(size, color="black")
        self.assertEqual(reader.take()[1], full)
        self.assertIsNone(reader.take())

    def test_resize_and_final_frame(self):
        reader = LatestFrame()
        reader.receive(io.BytesIO(jpeg((10, 10), "black")))
        first = reader.take()
        reader.receive(io.BytesIO(jpeg((2, 2), "red", (8, 8))))
        self.assertEqual(first[2].getpixel((9, 9)), (0, 0, 0))
        with self.assertRaises(ValueError):
            reader.receive(io.BytesIO(jpeg((1, 1), "red", surface=(4, 4))))
        reader.receive(io.BytesIO(jpeg((4, 4), "white", surface=(4, 4))))
        with self.assertRaises(EOFError):
            reader.receive(io.BytesIO(jpeg((1, 1), "blue", surface=(4, 4))[:-1]))
        reader.finish()
        size, box, patch = reader.take()
        self.assertEqual((size, box, patch.size), ((4, 4), (0, 0, 4, 4), (4, 4)))
        self.assertEqual(patch.getpixel((3, 3)), (255, 255, 255))
        self.assertIs(reader.take(), False)


if __name__ == "__main__":
    unittest.main()
