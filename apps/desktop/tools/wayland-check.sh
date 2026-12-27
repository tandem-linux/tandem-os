#!/bin/sh
# Exercise the local binary in a fresh Weston compositor. Requires Python 3,
# Weston 14+ with headless/pixman and kiosk-shell, and the Wayland Qt plugin.
set -eu
app_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
exec python3 - "$app_dir" "$@" <<'PY'
import argparse
import json
import os
import pathlib
import platform
import selectors
import shutil
import subprocess
import sys
import tempfile
import time

root = pathlib.Path(sys.argv[1])
parser = argparse.ArgumentParser(description="Run tandem on an isolated, headless Weston display")
parser.add_argument("--output", type=pathlib.Path, help="Directory for protocol/compositor logs, screenshots and summary")
args = parser.parse_args(sys.argv[2:])
weston = os.environ.get("TANDEM_WESTON") or shutil.which("weston")
if not weston:
    parser.exit(2, "Weston is required for the compositor smoke test.\n")

def stop(process):
    if process and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()

with tempfile.TemporaryDirectory(prefix="tandem-wl-") as folder:
    private = pathlib.Path(folder)
    evidence = args.output.resolve() if args.output else private / "results"
    evidence.mkdir(parents=True, exist_ok=True)
    run = private / "session"
    run.mkdir(mode=0o700)
    env = os.environ.copy()
    env.pop("DISPLAY", None)
    env.pop("WAYLAND_SOCKET", None)
    env.update(XDG_RUNTIME_DIR=str(run), XDG_CONFIG_HOME=str(private/"config"),
               XDG_DATA_HOME=str(private/"data"), XDG_CACHE_HOME=str(private/"cache"),
               WAYLAND_DISPLAY="tandem-smoke", XDG_SESSION_TYPE="wayland")
    binary = compositor = None
    app_log = evidence/"client.log"
    compositor_log = evidence/"weston.log"
    try:
        with compositor_log.open("w") as log:
            compositor = subprocess.Popen([weston, "--no-config", "--backend=headless",
                "--renderer=pixman", "--shell=kiosk-shell.so", "--width=1440", "--height=810",
                "--idle-time=0", "--socket=tandem-smoke"], env=env, stdout=log, stderr=log)
        limit = time.monotonic() + 12
        while not (run/"tandem-smoke").is_socket():
            if compositor.poll() is not None or time.monotonic()>=limit:
                raise RuntimeError("Weston failed to start:\n"+compositor_log.read_text(errors="replace")[-2000:])
            time.sleep(0.04)
        client_env=dict(env, WAYLAND_DEBUG="client", QT_QUICK_BACKEND=env.get("QT_QUICK_BACKEND","software"))
        client_env.pop("QT_QPA_PLATFORM",None)  # Also exercise run.sh's compositor selection.
        with app_log.open("w") as log:
            binary = subprocess.Popen([str(root/"run.sh"), "--fresh", "--offline", "--inspect"],
                env=client_env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0)
        selector=selectors.DefaultSelector()
        selector.register(binary.stdout,selectors.EVENT_READ)
        def command(**data):
            binary.stdin.write(json.dumps(data).encode()+b"\n")
            if not selector.select(timeout=12):
                raise RuntimeError("desktop state request timed out")
            line=binary.stdout.readline()
            if not line:
                raise RuntimeError("desktop exited:\n"+app_log.read_text(errors="replace")[-3000:])
            return json.loads(line)
        initial=command()
        if not any(row[0]=="files" for row in initial["frames"]):
            raise RuntimeError("fresh desktop is missing its file window")
        time.sleep(.7)
        # Weston headless has no physical keyboard seat. Inject a real Qt
        # pointer press/release at the launcher in the 1440 x 810 test output.
        def click(x, y):
            command(action="move", x=x, y=y)
            command(action="press", x=x, y=y)
            command(action="release", x=x, y=y)
        click(405, 742)
        opened=command()
        if opened.get("panel")!="launcher":
            raise RuntimeError("launcher click did not reach the Wayland window: "+str(opened))
        time.sleep(.25)
        if args.output:command(action="capture",file=str(evidence/"launcher.png"))
        click(30, 325)
        closed=command()
        if closed.get("panel"):
            raise RuntimeError("outside click did not return to the desktop: "+str(closed))
        if args.output:command(action="capture",file=str(evidence/"desktop.png"))
        binary.stdin.write(b'{"action":"quit"}\n')
        binary.wait(timeout=8)
        protocol=app_log.read_text(errors="replace")
        if "get_xdg_surface" not in protocol or "attach(wl_buffer" not in protocol or ".commit()" not in protocol:
            raise RuntimeError("A native mapped Wayland surface was not observed.")
        report={"platform":"Wayland / xdg-shell","compositor":"Weston headless, pixman",
                "system":platform.freedesktop_os_release().get("PRETTY_NAME","Linux"),
                "startup":initial,"launcher":opened["panel"],"returned":closed["panel"]=="",
                "native_buffer_attached":True}
        if args.output:(evidence/"result.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
        print(json.dumps(report,ensure_ascii=False))
    finally:
        stop(binary)
        stop(compositor)
PY
