"""Recorder for private headless Sway tests and nested niri."""
import os
from pathlib import Path
import subprocess as sp
import threading
import time


class Recorder:
    def __init__(self, output, *, outer=None, tiled=False):
        env = outer if outer is not None else os.environ
        runtime = Path(env["XDG_RUNTIME_DIR"])
        display = runtime / env["WAYLAND_DISPLAY"]
        if (env.get("WLR_BACKENDS") != "headless" or display.parent != runtime
                or not display.is_socket() or display.is_symlink()):
            raise RuntimeError("Recording requires an isolated review session")
        if tiled:
            if not (outer and runtime == Path("/tmp/run") and Path.cwd() == Path("/lab")
                    and Path("/lab/tiled.py").is_file() and Path(output).parent == Path("/shots")
                    and not Path("/run/user").exists() and env.get("TANDEM_PRIVATE_LAB") == "1"
                    and env.get("WLR_LIBINPUT_NO_DEVICES") == "1"
                    and env.get("WLR_HEADLESS_OUTPUTS") == "2"):
                raise RuntimeError("Expected the private two-output test")
            height = 600
        elif outer and Path("/lab/niri-reorder.py").is_file():
            if not (runtime == Path("/tmp/run") and Path.cwd() == Path("/lab")
                    and Path(output).parent == Path("/shots") and not Path("/run/user").exists()
                    and env.get("TANDEM_PRIVATE_LAB") == "1" and env.get("WLR_HEADLESS_OUTPUTS") == "1"
                    and env.get("WLR_LIBINPUT_NO_DEVICES") == "1"):
                raise RuntimeError("Expected the private single-output drag test")
            height = 800
        elif outer is None:
            if runtime.parent.parent != Path("/tmp") or not runtime.parent.name.startswith(("td-review.", "td-win.", "td-devices.")):
                raise RuntimeError("Expected a private review directory")
            height = 810
        else:
            if not (runtime == Path("/tmp/run") and Path.cwd() == Path("/lab")
                    and Path("/lab/niri-pair.py").is_file() and Path(output).parent == Path("/shots")
                    and not Path("/run/user").exists() and env.get("TANDEM_PRIVATE_LAB") == "1"
                    and env.get("WLR_LIBINPUT_NO_DEVICES") == "1"):
                raise RuntimeError("Expected the private nested Wayland test")
            height = 540 if Path("/lab/compact-menu.py").is_file() else 900
        self.done = threading.Event()
        self.errors = []
        self.thread = threading.Thread(target=_record, args=(self.done, self.errors, output, height, outer, tiled))

    def start(self):
        self.thread.start()

    def finish(self):
        self.done.set()
        if self.thread.ident is not None:
            self.thread.join()
        if self.errors:
            raise self.errors[0]


def _record(done, failures, movie, height, outer, tiled):
    # Timestamp the live pipe with the host clock. No tweened frames or
    # prerecorded screens. A slow renderer can repeat frames at 24 fps.
    args = ["ffmpeg", "-nostdin", "-v", "error", "-n", "-use_wallclock_as_timestamps", "1",
            "-f", "image2pipe", "-vcodec", "ppm", "-i", "-", "-vf", "fps=24,format=yuv420p",
            "-c:v", "libx264", "-threads", "2", "-preset", "veryfast", "-crf", "16",
            "-movflags", "+faststart", "-an", movie]
    try:
        samples = 0
        grab = ["grim", "-c", "-t", "ppm"]
        if tiled:
            grab += ["-s", "1"]
        width = 1850 if tiled else 1280 if height == 800 else 1024 if height == 540 else 1440
        # The compact-menu test runs two software compositors. Leave enough
        # time for input and focus checks between captures. The encoded stream
        # still uses timestamps and repeats frames to reach 24 fps.
        capture_hz = 12 if height == 540 else 24
        with sp.Popen(args, stdin=sp.PIPE) as encoder:
            start = time.monotonic()
            while not done.is_set():
                before = time.monotonic()
                frame = sp.check_output([*grab, "-"], timeout=5, env=outer)
                assert frame.startswith(f"P6\n{width} {height}\n".encode())
                encoder.stdin.write(frame)
                samples += 1
                done.wait(max(0, before + 1/capture_hz - time.monotonic()))
            encoder.stdin.close()
            assert encoder.wait(timeout=30) == 0
        print("Captured", samples, "samples during", round(time.monotonic()-start, 2), "s")
    except Exception as exc:
        failures.append(exc)
