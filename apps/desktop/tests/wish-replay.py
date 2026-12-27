#!/usr/bin/env python3
"""Exercise the installed Go gateway and QML client on synthetic checklist data.

Defaults to offline rules and an SSE loopback fixture. --model explicitly
requires a configured local model and never substitutes the fixture.
"""
import argparse
import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import select
import subprocess as sp
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit

SOURCE = Path(__file__).resolve().parents[1]
ROOT = Path(os.environ.get("TANDEM_DESKTOP_DIR", SOURCE)).resolve()
CREATE = "做一个「落日之旅」清单，包括车票、相机、薄外套"
EDIT = "改成两列，再加一个 6 秒倒计时"
ITEMS = {"ticket": "车票", "camera": "相机", "coat": "薄外套"}
FAULTS = ("cut-stream", "wrong-window", "cancel")
PIN_CASES = ("pin-cancel", "pin-commit")


class Fixture(BaseHTTPRequestHandler):
    """Hold each fault until Qt actually displays the provisional layout."""
    def log_message(self, *args):
        pass

    def do_POST(self):
        try:
            self.respond()
        except (BrokenPipeError, ConnectionResetError):
            # Intentionally deliver a late result after the user cancels.
            pass
        finally:
            self.server.drained.set()

    def respond(self):
        packet = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert packet["model"] == "fixture" and packet["stream"] and "Authorization" not in self.headers
        request = json.loads(packet["messages"][-1]["content"])
        assert set(request) == {"surfaceId", "prompt", "data", "components"}
        surface, prompt = request["surfaceId"], request["prompt"]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def send(op, **fields):
            data = json.dumps({op: dict(surfaceId=surface, **fields)}, ensure_ascii=False) + "\n"
            for n in range(0, len(data), 23):
                event = {"choices": [{"delta": {"content": data[n:n+23]}}]}
                self.wfile.write(b"data: " + json.dumps(event).encode() + b"\n\n")
            self.wfile.flush()

        def part(key, kind, **props):
            return {"id": key, "component": {kind: props}}

        def column(*rows, layout="list"):
            return part("root", "Column", children={"explicitList": ["heading", *rows]}, tandemLayout=layout)

        def heading(label):
            return part("heading", "Text", text={"literalString": label}, usageHint="h2")

        if prompt == CREATE:
            send("surfaceUpdate", components=[column(), heading("落日之旅")])
            send("beginRendering", root="root")
            assert self.server.release.wait(8)
            checks = [part(k, "CheckBox", label={"literalString": v}, value={"path": "/" + k})
                      for k, v in ITEMS.items()]
            send("surfaceUpdate", components=[column(*ITEMS), *checks])
        elif prompt == EDIT:
            assert request["data"]["/ticket"] is True
            send("surfaceUpdate", components=[column(*ITEMS, "timer", layout="grid"),
                                              part("timer", "TandemTimer", seconds=6)])
        elif prompt in PIN_CASES:
            assert request["data"]["/ticket"] is True
            assert "/timer/timer" not in request["data"], "provisional timer state leaked into the next edit"
            send("surfaceUpdate", components=[column(*ITEMS, "timer", layout="grid"),
                                              heading("旅途倒计时"),
                                              part("timer", "TandemTimer", seconds=13)])
            assert self.server.release.wait(8)
        else:
            assert prompt in FAULTS and request["data"]["/ticket"] is True
            send("surfaceUpdate", components=[column(*ITEMS), heading("未提交的单列")])
            assert self.server.release.wait(8)
            if prompt == "wrong-window":
                surface = "wish-other"
                send("beginRendering", root="root")
            return
        self.wfile.write(b"data: [DONE]\n\n")


def wait(check, label, timeout=7):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        result = check()
        if result:
            return result
        time.sleep(.035)
    raise AssertionError("timeout: " + label)


@contextlib.contextmanager
def launch(args, env):
    with sp.Popen(args, env=env, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0, umask=0o077) as proc:
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=4)
                except sp.TimeoutExpired:
                    proc.kill()


def exercise(proc, mode, fixture, movie=None):
    def qt(action="state", **args):
        proc.stdin.write(json.dumps(dict(action=action, **args)).encode() + b"\n")
        assert select.select([proc.stdout], [], [], 5)[0], "Qt did not respond"
        value = proc.stdout.readline()
        assert value, "Qt exited"
        return json.loads(value)

    def item(name):
        return next((row for row in reversed(qt("items")) if name in row[:2]), None)

    def tap_position(x, y, pause=.14):
        for op in ["move", "press", "release"]:
            qt(op, x=x, y=y)
            time.sleep(.018)
        time.sleep(pause)

    def tap(name, pause=.14):
        tap_position(*wait(lambda: item(name), "control " + name)[2:4], pause=pause)

    def release_response():
        fixture.release.set()
        assert fixture.drained.wait(3), "test response did not drain"

    def first_frame():
        return next((r for r in qt()["frames"] if r[0].startswith("generated:")), None)

    def submit(prompt, pin=False):
        if fixture:
            fixture.release.clear()
            fixture.drained.clear()
        if prompt != CREATE:
            tap("wishEdit")
        if pin:
            tap("studioAsWidget")
            assert item("studioSubmit")[1] == "更新小组件"
        tap("studioPrompt")
        qt("text", text=prompt)
        if movie:
            time.sleep(1.05)
        start = time.monotonic()
        tap("studioSubmit", pause=0)
        return start

    def checks():
        return {row[1]: row for row in qt("items") if row[0].startswith("wishCheck_")}

    def verify_grid():
        wait(lambda: item("1 / 3 项已完成"), "checked state after update")
        rows = checks()
        timer = item("wishTimerDigits")
        assert timer and timer[1] == "00:06", "missing 6-second timer"
        assert {name: row[0] for name, row in rows.items()} == original, "changed checkbox IDs"
        assert timer[2] > max(row[2] for row in rows.values()), "timer should be in right column"
        assert first_frame()[0] == surface and qt()["active"] == surface

    begin = time.monotonic()
    wait(lambda: item("dock-studio"), "desktop startup")
    if movie:
        movie.start()
        time.sleep(.85)
    tap("dock-studio", .35)
    assert item("本机 Qwen3" if mode=="studio" else "许愿网关"), "unexpected generation mode"
    start = submit(CREATE)
    timeout = 50 if mode in ("model","studio") else 8
    cancelled = mode in ("model","studio") and not movie and os.environ.get("TANDEM_TEST_CANCEL_FIRST")=="1"
    if cancelled or fixture:
        provisional = wait(first_frame, "preview to cancel", timeout)[0]
        assert item("停止生成") and not checks()
        tap(provisional + "-close" if fixture else "wishEdit")
        wait(lambda: not first_frame() and not item("停止生成"), "discard incomplete window")
        if fixture:
            # The close button must cancel before the server is allowed to
            # finish. A late success must neither resurrect nor pin the window.
            release_response()
            assert provisional not in qt()["cards"]
            fixture.release.clear()
            fixture.drained.clear()
        # Give cancellation time to reach the inference context. The draft
        # remains in the editor. A new local click starts a new surface.
        time.sleep(.7)
        assert not first_frame()
        start = time.monotonic()
        tap("studioSubmit",pause=0)
    surface = wait(first_frame, "first frame", timeout)[0]
    if cancelled or fixture:
        assert surface!=provisional
    first_ms = round((time.monotonic() - start) * 1000)
    streaming = bool(item("停止生成") and not checks())
    if fixture:
        assert item("停止生成") and not checks(), "initial stream materialized all at once"
        release_response()
    wait(lambda: item("0 / 3 项已完成"), "checklist ready", timeout)
    create_ms = round((time.monotonic() - start) * 1000)
    original = {name: row[0] for name, row in checks().items()}
    assert set(original) == set(ITEMS.values())
    if movie:
        time.sleep(.85)
    tap(original["车票"])
    wait(lambda: item("1 / 3 项已完成"), "initial selection")
    if movie:
        time.sleep(.85)
    start = submit(EDIT)
    wait(lambda: item("wishTimerDigits") and item("1 / 3 项已完成"), "timer update", timeout)
    verify_grid()
    edit_ms = round((time.monotonic() - start) * 1000)
    if movie:
        time.sleep(1)
    # Toggle the same ticket again. A count of one alone could hide a binding swap.
    tap(original["车票"])
    assert item("0 / 3 项已完成")
    if movie:
        time.sleep(.65)
    tap(original["车票"])
    verify_grid()
    if movie:
        tap("wishTimerToggle")
        wait(lambda: item("00:04"), "timer running")
        time.sleep(5.5)
    if fixture:
        for fault in FAULTS:
            submit(fault)
            wait(lambda: first_frame()[1] == "未提交的单列" and not item("wishTimerDigits"),
                 "observable provisional layout")
            if fault == "cancel":
                tap("wishEdit")
            release_response()
            wait(lambda: first_frame()[1] == "落日之旅", "rollback after " + fault)
            verify_grid()
            assert len([r for r in qt()["frames"] if r[0].startswith("generated:")]) == 1
        before = first_frame()
        old_toggle = item("wishTimerToggle")[2:4]
        for case in PIN_CASES:
            submit(case, pin=True)
            wait(lambda: first_frame() and first_frame()[1] == "旅途倒计时" and item("停止生成"),
                 "pending edit must keep the original window until commit")
            current = first_frame()
            assert current[0] == surface and current[2:] == before[2:], "window moved during preview"
            assert surface not in qt()["cards"] and not item("wishTile-" + surface), "premature pin"
            # The inspector omits disabled controls. Try the timer's actual
            # location anyway, then check the next request for leaked state.
            assert not item("wishTimerToggle"), "provisional timer is interactive"
            if case == "pin-cancel":
                tap_position(*old_toggle)
                tap("wishEdit")
                wait(lambda: first_frame() == before and not item("停止生成"), "cancel pending pin")
                release_response()
                verify_grid()
                assert surface not in qt()["cards"] and first_frame() == before
            else:
                release_response()
                wait(lambda: not first_frame() and surface in qt()["cards"] and item("wishTile-" + surface),
                     "commit must pin the updated checklist and close its frame")
                assert item("旅途倒计时") and item("wishTimerDigits")[1] == "00:13"
                assert not item("停止生成") and qt()["cards"].count(surface) == 1
    if cancelled:
        assert [r[0] for r in qt()["frames"] if r[0].startswith("generated:")]==[surface]
    if mode=="studio" and not movie:
        submit("改成三列")
        wait(lambda: not item("停止生成"), "unsupported layout rejected", timeout)
        assert any("未能完成本机生成" in r[1] for r in qt("items")), "missing rejection notice"
        assert first_frame()[0]==surface and item("wishTimerDigits")[1]=="00:06"
        assert item("1 / 3 项已完成")
    rollback=[*FAULTS, "close-preview", "pin-cancel"] if fixture else ["cancel-and-recreate"] if cancelled else []
    if mode=="studio" and not movie:
        rollback.append("unsupported-layout")
    return dict(mode=mode, status="pass", streaming=streaming, recorded=bool(movie),
                first_ui_ms=first_ms, create_ms=create_ms, edit_ms=edit_ms,
                duration_ms=round((time.monotonic()-begin)*1000),
                rollback=rollback, **({"pin_after_commit": True} if fixture else {}))


def run(mode, theme, movie_path=None):
    with tempfile.TemporaryDirectory(prefix="tw-") as tmp, contextlib.ExitStack() as stack:
        home = Path(tmp)
        env = {k: os.environ[k] for k in ("PATH", "LANG", "TANDEM_QT_RUNTIME", "LD_LIBRARY_PATH",
               "XKB_CONFIG_ROOT", "QT_QUICK_BACKEND", "LIBGL_ALWAYS_SOFTWARE", "DBUS_SESSION_BUS_ADDRESS",
               "DBUS_SYSTEM_BUS_ADDRESS", "XDG_DATA_DIRS") if k in os.environ}
        wayland = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
        runtime = home / "run"
        folder = runtime / "tandem"
        folder.mkdir(parents=True, mode=0o700)
        runtime.chmod(0o700)
        env.update(HOME=tmp, XDG_CONFIG_HOME=tmp+"/config", XDG_CACHE_HOME=tmp+"/cache",
                   XDG_RUNTIME_DIR=str(runtime), WAYLAND_DISPLAY=str(wayland), QT_QPA_PLATFORM="wayland",
                   TANDEM_WISH_URL="unix", TANDEM_INDEX_MODE="embedded", GIO_USE_VFS="local")
        # Only the gateway inherits selected model variables. A key never goes
        # in argv, a Qt environment, a request fixture, or the result report.
        service_env = {key: env[key] for key in ("HOME", "PATH", "XDG_RUNTIME_DIR")}
        fixture = None
        if mode == "fixture":
            fixture = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Fixture))
            fixture.release = threading.Event()
            fixture.drained = threading.Event()
            threading.Thread(target=fixture.serve_forever, daemon=True).start()
            stack.callback(fixture.shutdown)
            stack.callback(fixture.release.set)
            service_env.update(TANDEM_MODEL_NAME="fixture",
                               TANDEM_MODEL_URL=f"http://127.0.0.1:{fixture.server_port}/chat/completions")
        elif mode == "model":
            for name in ("TANDEM_MODEL_URL", "TANDEM_MODEL_NAME", "TANDEM_MODEL_API_KEY"):
                if os.environ.get(name):
                    service_env[name] = os.environ[name]
        if mode=="studio":
            del env["TANDEM_WISH_URL"]
            for name in ("TANDEM_AGENT_PYTHON","TANDEM_AGENT_MODEL_DIR","TANDEM_AGENT_NODE"):
                env[name]=os.environ[name]
            launcher = [ROOT / "tools/local-assistant", "--studio"]
        else:
            sock = folder / "wishes.sock"
            args = ["systemd-socket-activate", "-l", str(sock),
                    *["-E"+name for name in service_env], ROOT / "tandem-wish-gateway"]
            stack.enter_context(launch(args, service_env))
            wait(sock.is_socket, "socket activation")
            sock.chmod(0o600)
            launcher = [ROOT / "run.sh"]
        proc = stack.enter_context(launch([*launcher, "--inspect", "--no-weather",
                                         "--reduced-motion", "--"+theme], env))
        movie = None
        if movie_path:
            sys.path.insert(0, str(SOURCE / "tests"))
            from private_record import Recorder
            movie = Recorder(movie_path)
            stack.callback(movie.finish)
        return exercise(proc, mode, fixture, movie)


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Python assertions required")
    parser = argparse.ArgumentParser(description=__doc__)
    selected=parser.add_mutually_exclusive_group()
    selected.add_argument("--model", action="store_true", help="Use the configured loopback model only")
    selected.add_argument("--studio", action="store_true", help="Use the isolated local-assistant launcher")
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    parser.add_argument("--repeat", type=int, choices=range(1, 11), default=1)
    parser.add_argument("--movie", type=Path, help="Only in the isolated 1440x810 model review session")
    args = parser.parse_args()
    if args.movie and (not (args.model or args.studio) or args.repeat!=1 or args.movie.exists()):
        sys.exit("Choose a new recording path for a single model trial")
    if args.model:
        if not all(os.environ.get(k) for k in ["TANDEM_MODEL_URL", "TANDEM_MODEL_NAME"]):
            print('{"mode":"model","status":"unconfigured"}')
            sys.exit(77)
        url = urlsplit(os.environ["TANDEM_MODEL_URL"])
        if url.scheme not in {"http", "https"} or url.hostname not in {"127.0.0.1", "::1"} or url.username:
            sys.exit("Expected an explicit loopback model endpoint without URL credentials")
    failures = 0
    modes = ["studio"] if args.studio else ["model"] if args.model else ["rules", "fixture"]
    for mode in modes:
        for sample in range(args.repeat):
            try:
                result = run(mode, args.theme, args.movie)
            except (AssertionError, OSError, ValueError) as error:
                result = dict(mode=mode, status="fail", reason=str(error))
                failures += 1
            print(json.dumps(dict(result, sample=sample+1, theme=args.theme), ensure_ascii=False), flush=True)
    total = len(modes) * args.repeat
    print(json.dumps(dict(samples=total, failures=failures, failure_rate=failures/total)))
    sys.exit(1 if failures else 0)
