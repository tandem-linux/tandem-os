"""Measure Qt render-loop work while dragging the B title over Files.

Uses only the test process's private stdin. No compositor input or screen capture.
"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import select
import subprocess
import tempfile
import time


# Qt 5.15 has separate formats for threaded and basic/software loops.
ROW = re.compile(rb"qt.scenegraph.time.renderloop: Frame rendered with '(basic|software|threaded)' "
                 rb"renderloop in (\d+)ms, (?:polish=\d+, )?sync=(\d+), render=(\d+), swap=(\d+)")
QT6 = re.compile(rb"qt\.scenegraph\.time\.renderloop: \[window ([^\]]+)\]\[render thread [^\]]+\] "
                 rb"syncAndRender: frame rendered in (\d+)ms, sync=(\d+), render=(\d+), swap=(\d+)")


def summarize(data):
    samples = ROW.findall(data)
    threaded = QT6.findall(data)
    if threaded:
        if samples or len({r[0] for r in threaded}) != 1:
            raise RuntimeError("Mixed Qt render loops or windows")
        samples = [(b"threaded", *row[1:]) for row in threaded]
    if len(samples) < 12 or len({r[0] for r in samples}) != 1:
        raise RuntimeError("Insufficient or mixed Qt render-loop samples")
    result = {"samples": len(samples), "loop": samples[0][0].decode()}
    for column, name in enumerate(("loop_ms", "sync_ms", "render_ms", "swap_ms"), 1):
        values = sorted(int(row[column]) for row in samples)
        result[name] = {f"p{p}": values[math.ceil(p*len(values)/100)-1] for p in (50, 95, 99)}
    return result


def exercise(proc, log, theme, duration):
    def cpu_seconds():
        # Thread-group totals from /proc, excluding Sway and the test driver.
        fields = Path(f"/proc/{proc.pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

    def ask(action="state", **fields):
        proc.stdin.write(json.dumps(dict(action=action, **fields)).encode()+b"\n")
        proc.stdin.flush()
        if not select.select([proc.stdout], [], [], 10)[0]:
            raise RuntimeError("Qt inspector timed out")
        line = proc.stdout.readline(1 << 20)
        if not line.endswith(b"\n"):
            raise RuntimeError("Missing inspector response")
        return json.loads(line)

    def point(name):
        return next(row[2:4] for row in ask("items") if row[0] == name)

    def left():
        return next(f[2] for f in ask()["frames"] if f[0] == "settings")

    state = ask()
    if state["dark"] != (theme == "dark"):
        raise RuntimeError("Unexpected theme")
    time.sleep(.6)
    for name in ("files", "settings"):
        x, y = point("dock-"+name)
        for action in ("move", "press", "release"):
            ask(action, x=x, y=y)
        time.sleep(.65)
        if ask()["active"] != name:
            raise RuntimeError("Dock activation failed")
    if not all(any(f[0] == name and not f[6] for f in ask()["frames"]) for name in ("files", "settings")):
        raise RuntimeError("Both windows must be visible")
    x, y = point("settings-title")
    initial = left()
    step = min(88, int(initial)-14)
    if step < 32:
        raise RuntimeError("Output too narrow for the drag")
    ask("move", x=x, y=y)
    ask("press", x=x, y=y)
    for dx in (8, 16, 8, 0):
        ask("move", x=x+dx, y=y, held=True)
        time.sleep(.045)
    time.sleep(.3)
    start_byte = log.tell()
    cpu_start = cpu_seconds()
    start = time.monotonic()
    positions = []
    while True:
        tick = time.monotonic()
        if tick-start >= duration:
            break
        dx = round(step*math.sin((tick-start)*2*math.pi))
        snapshot = ask("move", x=x+dx, y=y, held=True)
        positions.append(next(f[2] for f in snapshot["frames"] if f[0] == "settings"))
        time.sleep(max(0, tick+1/60-time.monotonic()))
    stop = time.monotonic()
    cpu = cpu_seconds() - cpu_start
    size = log.tell()-start_byte
    ask("move", x=x, y=y, held=True)
    ask("release", x=x, y=y)
    time.sleep(.35)
    if max(positions)-min(positions) < step*1.7 or abs(initial-left()) > 2:
        raise RuntimeError("Title did not travel and return to its starting position")
    if not 0 < size < 2**22:
        raise RuntimeError("Missing or excessive timing log")
    summary = summarize(os.pread(log.fileno(), size, start_byte))
    summary.update(theme=theme, seconds=round(stop-start, 3), inputs=len(positions),
                   cpu_ms_per_sample=round(1000*cpu/summary["samples"], 2),
                   samples_per_second=round(summary["samples"]/(stop-start), 2),
                   travel_px=round(max(positions)-min(positions)), returned=True)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("theme", choices=("light", "dark"))
    parser.add_argument("--seconds", type=int, choices=(6, 15, 30), default=6)
    parser.add_argument("--target", action="store_true", help="Open a disposable window on this Wayland login")
    args = parser.parse_args()
    if os.geteuid() == 0 or not os.environ.get("WAYLAND_DISPLAY") or not os.environ.get("XDG_RUNTIME_DIR"):
        raise SystemExit("Use an unprivileged Wayland session")
    if not args.target and not (os.environ.get("TANDEM_WINDOW_TEST") == "isolated"
                                and os.environ.get("WLR_BACKENDS") == "headless"
                                and os.environ.get("LIBGL_ALWAYS_SOFTWARE") == "1"):
        raise SystemExit("Use tests/window-actions.sh render-budget or explicitly select --target")
    app = Path(os.environ.get("TANDEM_DESKTOP_DIR", Path(__file__).resolve().parents[1]))
    cmd = [str((app/"run.sh").resolve(strict=True)), "--inspect", "--offline", "--fresh", "--"+args.theme]
    if args.target:
        cmd.append("--windowed")
    with tempfile.TemporaryDirectory(prefix="td-frametime-") as home, tempfile.TemporaryFile() as log:
        env = {k: os.environ[k] for k in ("PATH", "LANG", "XDG_RUNTIME_DIR", "WAYLAND_DISPLAY",
            "DBUS_SESSION_BUS_ADDRESS", "DBUS_SYSTEM_BUS_ADDRESS", "TANDEM_QT_RUNTIME", "LD_LIBRARY_PATH",
            "XDG_DATA_DIRS", "XKB_CONFIG_ROOT", "LIBGL_ALWAYS_SOFTWARE", "LP_NUM_THREADS") if k in os.environ}
        env.update(HOME=home, XDG_CONFIG_HOME=home+"/config", XDG_CACHE_HOME=home+"/cache",
                   XDG_DATA_HOME=home+"/data", XDG_STATE_HOME=home+"/state", QT_QPA_PLATFORM="wayland",
                   TANDEM_INDEX_MODE="embedded", GIO_USE_VFS="local", XDG_SESSION_TYPE="wayland",
                   QT_MESSAGE_PATTERN="%{category}: %{message}",
                   QT_LOGGING_RULES="qt.scenegraph.time.renderloop.debug=true")
        with subprocess.Popen(cmd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log) as proc:
            try:
                result = exercise(proc, log, args.theme, args.seconds)
                proc.stdin.write(b'{"action":"quit"}\n')
                proc.stdin.flush()
                if proc.wait(timeout=5):
                    raise RuntimeError("Qt process exited abnormally")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()
        result.update(target_requested=args.target, hardware_verified=False,
                      software_forced=env.get("LIBGL_ALWAYS_SOFTWARE") == "1")
        print(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    main()
