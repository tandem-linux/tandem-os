"""Offline Windows viewer checks. Hidden Tk canvas, synthetic packets, no WSL."""
from contextlib import contextmanager
import io
import json
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tkinter as tk
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import zlib

from PIL import Image, ImageTk


folder = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(folder))
viewer = runpy.run_path(str(folder / "viewer.pyw"))["draw"].__globals__
PAUSED, RUNNING, FAILED = (b"TANDEM_VM_"+name+b"\n" for name in (b"PAUSED", b"RUNNING", b"WAKE_FAILED"))
WAKE = {"type": "tandem-wake"}


class Activation(unittest.TestCase):
    def test_missing_or_open(self):
        api=Mock()
        api.FindWindowW.return_value=0
        activate=viewer["activate_viewer"]
        self.assertFalse(activate("exact title", api))
        api.FindWindowW.assert_called_once_with("TkTopLevel","exact title")
        api.SetForegroundWindow.assert_not_called()
        handle=2**34+7
        api.FindWindowW.return_value=handle
        api.IsIconic.return_value=False
        self.assertTrue(activate("exact title", api))
        api.ShowWindowAsync.assert_not_called()
        api.SetForegroundWindow.assert_called_once_with(handle)
        api.FlashWindow.assert_not_called()
        api.IsIconic.return_value=True
        api.SetForegroundWindow.return_value=False
        self.assertTrue(activate("exact title", api))
        api.ShowWindowAsync.assert_called_once_with(handle,9)
        api.FlashWindow.assert_called_once_with(handle,True)


class HiddenCanvas(tk.Canvas):
    # A withdrawn root has a 1x1 native surface. Exercise normal Tk image and
    # layout calls with the requested size without ever mapping the window.
    def winfo_width(self):
        return int(self.cget("width"))

    def winfo_height(self):
        return int(self.cget("height"))


class PauseTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.windows_flag = patch.object(subprocess, "CREATE_NO_WINDOW", 0, create=True)
        cls.windows_flag.start()
        cls.tk = tk.Tk()
        cls.tk.withdraw()

    @classmethod
    def tearDownClass(cls):
        cls.tk.destroy()
        cls.windows_flag.stop()

    @contextmanager
    def viewer(self, gpu):
        screen = self.screen = HiddenCanvas(self.tk, width=600, height=375)
        self.image = screen.create_image(0, 0, anchor="nw")
        self.message = screen.create_text(30, 30, text="connecting")
        display = self.display = viewer["LoginFrames" if gpu else "CpuDisplay"]()
        if not gpu:
            display.show(True)
        events = viewer["GpuInputQueue"]() if gpu else display
        self.pending = events if gpu else display.events
        self.pause = viewer["PauseView"](display, events)
        self.gpu = gpu
        edition = "--login-gpu" if gpu else "--login"
        with patch.dict(viewer, root=SimpleNamespace(after=lambda *_: None),
                        edition=edition, option=edition, suffix=viewer["displays"][edition][0],
                        latest=display, events=events, accelerated=gpu, pause=self.pause,
                        current=None, rendered=None, viewport=(0, 0, 0, 0),
                        held=set(), gpu_buttons=set(), screen=screen,
                        image_id=self.image, message=self.message):
            try:
                yield
            finally:
                screen.destroy()

    def state(self, line):
        self.pause.watch(io.BytesIO(line))
        viewer["draw"]()

    def batch(self):
        return viewer["next_batch"](self.pending, False)

    def scene(self, color, size=(600, 375)):
        image = Image.new("RGB", size, color)
        if self.gpu:
            jpeg = io.BytesIO()
            image.save(jpeg, "JPEG")
            self.display.receive(io.BytesIO(struct.pack("<5I", len(jpeg.getvalue()), 600, 375, 0, 0)
                                            + jpeg.getvalue()))
        else:
            self.display.frame = image

    def masked(self):
        self.assertEqual(self.screen.itemcget(self.image, "state"), "hidden")
        self.assertEqual(self.screen.itemcget(self.image, "image"), "")
        self.assertIsNone(viewer["rendered"])

    def test_state_before_image_and_disconnect(self):
        for gpu in (False, True):
            with self.subTest(gpu=gpu), self.viewer(gpu):
                self.scene("white")
                self.state(b"WSL warning\n\xffbad\nprefix "+PAUSED+b"TANDEM_VM_PAUSED extra\n"+PAUSED[:-1])
                self.assertEqual(self.pause.mode, "live")
                self.scene("red")  # Still queued when the pause notification arrives.
                self.state("wsl: warning\r\n".encode("utf-16le")+PAUSED.replace(b"\n", b"\r\n"))
                self.masked()
                self.screen.configure(width=1024, height=640)
                self.state(PAUSED)
                self.assertEqual(self.pause.hit, (512, 405))
                self.state(RUNNING)
                self.masked()
                self.assertIn("正在连接", self.screen.itemcget(self.message, "text"))
                if gpu:
                    self.display.receive(io.BytesIO(struct.pack("<5I", 0, 1440, 900, 0, 0)))
                    self.scene("red", (590, 370))  # Large damage is not a full JPEG.
                    viewer["draw"]()
                    self.masked()
                self.scene("black")
                viewer["draw"]()
                self.assertEqual(self.pause.mode, "live")
                self.assertEqual(ImageTk.getimage(viewer["rendered"]).getpixel((40, 40))[:3], (0, 0, 0))
                self.state(PAUSED)
                self.display.finish()
                viewer["draw"]()
                self.masked()
                self.assertIn("连接已结束", self.screen.itemcget(self.message, "text"))
                self.assertFalse(self.screen.find_withtag("pause-ui"))

    def test_early_lock_frame_and_input_isolation(self):
        key, button = viewer["key"], viewer["button"]
        point = SimpleNamespace(x=90, y=90)
        for gpu in (False, True):
            with self.subTest(gpu=gpu), self.viewer(gpu), patch.object(viewer["subprocess"], "Popen") as child:
                self.scene("black")
                viewer["draw"]()
                key("ctrl", True)
                button(point, "left", True)
                self.state(PAUSED)
                self.assertEqual(self.batch(), [])
                self.assertEqual(self.pause.filter([{"type": "key"}]), [])
                key("f1", True)
                key("f1", False)
                child.assert_not_called()
                viewer["pointer"](point)
                button(point, "wheel-up", True)
                button(point, "left", False)
                button(point, "left", True)
                key("a", True)
                key("f2", True)
                key("f2", True)
                self.assertEqual(self.batch(), [WAKE])
                self.assertEqual(self.pause.filter([{"type": "key"}, WAKE]), [WAKE])
                self.state(FAILED)
                key("f2", False)
                self.assertEqual(self.pause.mode, "failed")
                resume = SimpleNamespace(x=self.pause.hit[0], y=self.pause.hit[1])
                button(resume, "left", True)
                button(resume, "left", True)
                self.assertEqual(self.batch(), [WAKE])
                self.scene("white")  # Only one lock frame, before RUNNING.
                self.state(PAUSED)
                self.masked()
                self.state(RUNNING)
                self.assertEqual(ImageTk.getimage(viewer["rendered"]).getpixel((70, 80))[:3], (255, 255, 255))
                button(resume, "left", False)
                key("ctrl", False)
                key("a", True)
                key("a", False)
                viewer["release"]()
                self.assertEqual(self.batch(), [])
                self.state(PAUSED)
                key("f2", True)
                self.assertEqual(self.batch(), [WAKE])
                self.scene("black")
                self.state(RUNNING)
                key("f2", True)  # auto-repeat before the physical key-up
                key("f2", False)
                self.assertEqual(self.batch(), [])
                key("f2", True)
                key("f2", False)
                self.assertEqual([(e["data"]["key"]["data"], e["data"]["down"]) for e in self.batch()],
                                 [("f2", True), ("f2", False)])
                key("f1", True)
                key("f1", False)
                child.assert_called_once()
                self.assertEqual(self.batch(), [])

    def test_wake_only_on_original_json_channel(self):
        for gpu in (False, True):
            with self.subTest(gpu=gpu), self.viewer(gpu):
                self.state(PAUSED)
                viewer["key"]("f2", True)
                sent = []

                def capture(data):
                    sent.append(json.loads(data))
                    raise BrokenPipeError  # End the synthetic stream after the first batch.

                child = SimpleNamespace(stdin=SimpleNamespace(write=capture, close=Mock()))
                if gpu:
                    viewer["inputs"](child)
                    child.stdin.close.assert_called_once()
                    self.assertTrue(self.pending.closed)
                else:
                    with self.assertRaises(BrokenPipeError):
                        self.display.run(child)
                self.assertEqual(sent, [[WAKE]])

    def test_pause_during_cpu_packet(self):
        with self.viewer(False):
            packet = zlib.compress(b"P6\n1 1\n255\n\xff\xff\xff")
            stream = io.BytesIO(struct.pack("<I", len(packet))+packet)

            def read(size):
                if size == len(packet):
                    self.pause.watch(io.BytesIO(PAUSED))
                return stream.read(size)

            with self.assertRaises(EOFError):
                self.display.run(SimpleNamespace(stdin=io.BytesIO(), stdout=SimpleNamespace(read=read)))
            self.state(RUNNING)
            self.masked()
            self.assertIsNone(self.display.frame)

    def test_launch_flags(self):
        for edition in ("--login", "--login-gpu", "--demo", "--preview", ""):
            with self.subTest(edition=edition), self.viewer(edition not in ("", "--login")), \
                    patch.object(viewer["subprocess"], "Popen") as start, \
                    patch.dict(viewer, edition=edition, suffix=viewer["displays"][edition][0]):
                login = edition.startswith("--login")
                if not login:
                    viewer["pause"] = None
                child = start.return_value.__enter__.return_value
                child.stderr = io.BytesIO(b"unrelated\n")
                with patch.dict(viewer, receive=lambda *_: None), patch.object(self.display, "run", create=True):
                    viewer["stream"]()
                cmd = start.call_args.args[0][-1]
                self.assertEqual("export TANDEM_VIEWER_STATE=1;" in cmd, login)
                self.assertEqual(start.call_args.kwargs["stderr"], subprocess.PIPE if login else subprocess.DEVNULL)
                if edition == "--login":
                    self.assertIn("flock -n", cmd)
                if edition == "--login-gpu":
                    self.assertIn("TANDEM_VM_LOGIN=sddm TANDEM_VM_GPU=1", cmd)


if __name__ == "__main__":
    unittest.main()
