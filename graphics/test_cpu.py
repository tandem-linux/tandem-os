"""Exercise CPU streaming and viewer input without Tk windows, WSL or a VM."""
import io
import json
from pathlib import Path
import queue
import runpy
import statistics
import struct
import sys
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import zlib

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root))
viewer = runpy.run_path(str(root / "viewer.pyw"))
CpuDisplay = viewer["CpuDisplay"]
next_batch = viewer["next_batch"]


def packet(rgb):
    data = zlib.compress(b"P6\n1 1\n255\n" + bytes(rgb))
    return struct.pack("<I", len(data)) + data


class IdlePipe:
    """A guest returning 'unchanged' immediately for every request."""
    def __init__(self):
        self.stdin = self.stdout = self
        self.sent = queue.Queue()

    def write(self, data):
        self.sent.put((time.perf_counter(), json.loads(data)))

    def flush(self):
        pass

    def read(self, count):
        assert count == 4
        return bytes(4)


class ViewerTests(unittest.TestCase):
    def test_frames(self):
        first, last = (1, 2, 3), (4, 5, 6)
        for end in (b"", b"\x00\x01", struct.pack("<I", 8) + b"abc"):
            cpu = CpuDisplay()
            cpu.show(True)
            pipe = SimpleNamespace(stdin=io.BytesIO(), stdout=io.BytesIO(
                packet(first) + packet(last) + bytes(4) + end))
            with self.assertRaises(EOFError):
                cpu.run(pipe)
            cpu.finish()
            self.assertEqual(cpu.take().getpixel((0, 0)), last)
            self.assertIs(cpu.take(), False)

    def test_input_boundaries_and_shutdown(self):
        cpu = CpuDisplay()
        cpu.put((0, 1))
        cpu.button((2, 3), "left", True)
        cpu.button((4, 5), "right", True)
        cpu.put((6, 7))
        cpu.put((8, 9))
        cpu.button((10, 11), "left", False)
        cpu.release_buttons()
        cpu.button(None, "right", False)  # Tk release after focus was lost
        keys = [{"type": "key", "data": i} for i in range(512)]
        for event in keys:
            cpu.put(event)
        cpu.finish()
        batches = list(iter(cpu.request, None))
        self.assertTrue(all(len(b) <= 256 for b in batches))
        def button(name, down):
            return dict(type="btn", data=dict(button=name, down=down))
        self.assertEqual(sum(batches, []), [
            2, 3, button("left", True), 4, 5, button("right", True),
            10, 11, button("left", False), button("right", False), *keys])

    def test_drag_and_focus_loss(self):
        cpu = CpuDisplay()
        with patch.dict(viewer["key"].__globals__, edition="", accelerated=False,
                        viewport=(100, 50, 101, 51), events=cpu, held=set()):
            viewer["key"]("ctrl", True)
            viewer["button"](SimpleNamespace(x=100, y=50), "left", True)
            viewer["pointer"](SimpleNamespace(x=130, y=90))
            viewer["pointer"](SimpleNamespace(x=200, y=100))
            viewer["release"]()
        batch = cpu.request()
        self.assertEqual([e["type"] for e in batch],
                         ["key", "abs", "abs", "btn", "abs", "abs", "key", "btn"])
        self.assertEqual([e["data"]["value"] for e in batch if e["type"] == "abs"],
                         [0, 0, 32767, 32767])
        self.assertEqual([e["data"]["down"] for e in batch if e["type"] != "abs"],
                         [True, True, False, False])

    def test_gpu_drag_and_focus_loss(self):
        events = queue.SimpleQueue()
        point = SimpleNamespace(x=100, y=50)
        with patch.dict(viewer["button"].__globals__, edition="--gpu", accelerated=True,
                        viewport=(0, 0, 1440, 900), events=events, held=set(), gpu_buttons=set()):
            for name in ("left", "middle", "right"):
                viewer["button"](point, name, True)
            for down in (True, False):
                viewer["button"](point, "wheel-down", down)
            before = next_batch(events, False)
            viewer["release"]()
            viewer["release"]()
            viewer["button"](point, "left", False)
            after = next_batch(events, False)
        self.assertEqual([(e["data"]["button"], e["data"]["down"])
                          for e in before if e["type"] == "btn"],
                         [("left", True), ("middle", True), ("right", True),
                          ("wheel-down", True), ("wheel-down", False)])
        # Release at the last position. Neither FocusOut nor a late physical
        # release should move the cursor, scroll again or duplicate a button.
        self.assertCountEqual(after, [dict(type="btn", data=dict(button=name, down=False))
                                      for name in ("left", "middle", "right")])

    def test_gpu_stall_preserves_clicks_keys_and_final_releases(self):
        events = viewer["GpuInputQueue"]()
        child = SimpleNamespace(stdin=Mock())
        point = lambda n: SimpleNamespace(x=n, y=n+1)
        with patch.dict(viewer["inputs"].__globals__, events=events, edition="--gpu", accelerated=True,
                        viewport=(0, 0, 32768, 32768), held=set(), gpu_buttons=set()):
            for _ in range(10):
                viewer["key"]("ctrl", True)
            for i in range(5000):
                viewer["pointer"](point(i))
            self.assertEqual(len(events.pending), 2)
            viewer["button"](point(5000), "left", True)
            for i in range(5001, 6000):
                viewer["pointer"](point(i))
            viewer["key"]("a", True)
            viewer["key"]("a", False)
            viewer["button"](point(6001), "right", True)
            viewer["pointer"](point(6002))
            viewer["release"]()
            events.close()
            viewer["pointer"](point(6003))
            viewer["inputs"](child)
        child.stdin.close.assert_called_once()
        child.stdin.write.assert_called_once()
        batch = json.loads(child.stdin.write.call_args.args[0])
        self.assertEqual([e["data"]["value"] for e in batch if e["type"] == "abs"],
                         [5000, 5001, 5999, 6000, 6001, 6002, 6002, 6003])
        self.assertEqual([(e["data"]["key"]["data"], e["data"]["down"])
                          for e in batch if e["type"] == "key"],
                         [("ctrl", True), ("a", True), ("a", False), ("ctrl", False)])
        buttons = [(e["data"]["button"], e["data"]["down"]) for e in batch if e["type"] == "btn"]
        self.assertEqual(buttons[:2], [("left", True), ("right", True)])
        self.assertCountEqual(buttons[2:], [("left", False), ("right", False)])

    def test_gpu_pause_close_and_disconnect(self):
        events = viewer["GpuInputQueue"]()
        display = viewer["LoginFrames"]()
        pause = viewer["PauseView"](display, events)
        events.put((1, 2))
        events.put("pending")
        pause.watch(io.BytesIO(b"TANDEM_VM_PAUSED\n"))
        self.assertEqual(next_batch(events, False), [])
        self.assertEqual(pause.filter([dict(type="key")]), [])
        pause.wake()
        self.assertEqual(next_batch(events, False), [{"type":"tandem-wake"}])
        stream = Mock()
        screen = Mock()
        context = viewer["inputs"].__globals__
        with patch.dict(context, events=events, latest=display, edition="--gpu", accelerated=True,
                        pause=None, current=object(), rendered=object(), screen=screen, image_id=7,
                        message=8, viewport=(0, 0, 100, 100)):
            worker = threading.Thread(target=viewer["inputs"], args=(SimpleNamespace(stdin=stream),), daemon=True)
            worker.start()
            events.close(discard=True)
            worker.join(1)
            self.assertFalse(worker.is_alive())
            stream.write.assert_not_called()
            stream.close.assert_called_once()
            display.finish()
            viewer["draw"]()
            screen.itemconfig.assert_any_call(7, image="", state="hidden")
            self.assertIsNone(context["current"])
            self.assertIsNone(context["rendered"])
            self.assertEqual(context["viewport"], (0, 0, 0, 0))

    def test_viewport_and_pointer_edges(self):
        fit = viewer["viewport_rect"]
        for w in range(8, 4097, 8):
            h = w * 5 // 8
            self.assertEqual(fit(w, h, (1440, 900)), (0, 0, w, h))
        self.assertEqual(fit(1000, 800, (1440, 900)), (0, 87, 1000, 625))
        self.assertEqual(fit(1280, 719, (1440, 900)), (65, 0, 1150, 719))
        self.assertEqual(fit(1, 1, (1440, 900)), (0, 0, 1, 1))
        rect = fit(784, 490, (1440, 900))
        with patch.dict(viewer["position"].__globals__, viewport=rect):
            for x, y, expected in ((0, 0, 0), (783, 489, 32767)):
                pair = viewer["position"](SimpleNamespace(x=x, y=y))
                self.assertEqual([axis["data"]["value"] for axis in pair], [expected]*2)

    def test_rate(self):
        cpu = CpuDisplay()
        now = 100.
        def advance(delta):
            nonlocal now
            now += delta
        with patch.object(time, "monotonic", lambda: now), patch.object(cpu.ready, "wait", advance):
            cpu.show(True)
            self.assertEqual(cpu.request(), [])
            self.assertEqual(cpu.request(), [])
            self.assertAlmostEqual(now, 100.180)
            cpu.put("key")
            self.assertEqual(cpu.request(), ["key"])
            self.assertAlmostEqual(now, 100.200)
            self.assertEqual(cpu.request(), [])
            self.assertAlmostEqual(now, 100.243)

    def test_hidden_restore_and_close(self):
        cpu, pipe = CpuDisplay(), IdlePipe()
        thread = threading.Thread(target=cpu.run, args=(pipe,), daemon=True)
        thread.start()
        try:
            cpu.show(True)
            self.assertEqual(pipe.sent.get(timeout=1)[1], [])
            cpu.show(False)
            cpu.put("release")
            self.assertEqual(pipe.sent.get(timeout=1)[1], ["release"])
            with self.assertRaises(queue.Empty):
                pipe.sent.get(timeout=.22)
            cpu.show(True)
            self.assertEqual(pipe.sent.get(timeout=1)[1], [])
            cpu.show(False)
        finally:
            cpu.finish()
            thread.join(1)
        self.assertFalse(thread.is_alive())


def benchmark(old):
    # Reproduce the previous single-slot queue, with no decoding, guest
    # latency or Tk drawing. Only measure enqueue to write, not display FPS.
    pipe, cpu = IdlePipe(), CpuDisplay()
    cpu.show(True)
    frames, stop = queue.Queue(1), threading.Event()
    def previous():
        while not stop.is_set():
            pipe.write(json.dumps(next_batch(cpu.events, False)).encode()+b"\n")
            pipe.flush()
            assert pipe.read(4) == bytes(4)
            frames.put(None)
    def draw():
        while not stop.wait(.043):
            try:
                frames.get_nowait()
            except queue.Empty:
                pass
    threads = [threading.Thread(target=fn, daemon=True) for fn in (
        (previous, draw) if old else (lambda: cpu.run(pipe),))]
    for thread in threads:
        thread.start()
    samples, submitted = [], []
    try:
        pipe.sent.get(timeout=1)
        for i in range(120):
            time.sleep((.011, .016, .018, .009)[i % 4])
            submitted.append(time.perf_counter())
            cpu.put(i)
        while len(samples) < len(submitted):
            stamp, batch = pipe.sent.get(timeout=1)
            for i in batch:
                assert i == len(samples)
                samples.append((stamp-submitted[i])*1000)
    finally:
        stop.set()
        cpu.finish()
        try:
            frames.get_nowait()
        except queue.Empty:
            pass
        for thread in threads:
            thread.join(1)
    print("previous" if old else "current", "enqueue-to-write ms, median / p95",
          round(statistics.median(samples), 2), round(sorted(samples)[113], 2))


if __name__ == "__main__":
    if sys.argv[1:] == ["--benchmark"]:
        benchmark(True)
        benchmark(False)
    else:
        unittest.main()
