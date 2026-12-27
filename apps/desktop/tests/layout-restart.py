"""Crash a disposable Qt desktop after approving an actual MCP layout change."""
from contextlib import contextmanager, ExitStack, nullcontext
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import select
import shutil
import signal
import subprocess as sp
import tempfile
from time import monotonic, sleep, time
from unittest.mock import patch

from headless_pointer import connect_pointer
from private_record import Recorder


runtime = Path(os.environ["XDG_RUNTIME_DIR"])
root = runtime.parent
app = Path(os.environ["TANDEM_DESKTOP_DIR"]).resolve()
theme = os.environ.get("TANDEM_TEST_THEME", "light")
choice = os.environ.get("TANDEM_RESTART_CHOICE", "restore" if theme == "light" else "keep")
settings = root / "config/tandem/desktop.ini"
key = "agentLayoutRecoveryV1"
original = {"files": "free", "notes": "free"}
split = {"files": "left", "notes": "right"}
entry = [app / "tools/tandem-agent", "--current"]
destination = os.environ.get("TANDEM_RESTART_MOVIE")
current_review = os.environ.get("TANDEM_CURRENT_REVIEW") == "1"
lock_intent = os.environ.get("TANDEM_RESTART_INTENT") == "1"
recording_start = None

if (not __debug__ or os.environ.get("TANDEM_WINDOW_TEST") != "isolated"
        or not os.environ.get("DBUS_SESSION_BUS_ADDRESS")
        or os.environ["DBUS_SESSION_BUS_ADDRESS"] != os.environ.get("DBUS_SYSTEM_BUS_ADDRESS")
        or root.parent != Path("/tmp") or not root.name.startswith("td-win.")
        or runtime != root / "run" or Path.home() != root / "home"
        or Path(os.environ["XDG_CONFIG_HOME"]) != root / "config"
        or any(p.is_symlink() or p.stat().st_uid != os.getuid() or p.stat().st_mode & 0o077
               for p in (root, runtime, Path.home(), settings.parent.parent))
        or not (os.environ.get("QT_QUICK_BACKEND") == "software" or (
            os.environ.get("TANDEM_RESTART_GL") == "1" and "QT_QUICK_BACKEND" not in os.environ
            and os.environ.get("LIBGL_ALWAYS_SOFTWARE") == "1"))
        or theme not in ("light", "dark") or choice not in ("restore", "keep", "edit", "roundtrip")
        or (choice == "roundtrip" and (lock_intent or destination or os.environ.get("TANDEM_RESTART_REPEAT") == "1"))
        or (current_review and (choice == "roundtrip" or os.environ.get("TANDEM_RESTART_REPEAT") == "1"))
        or settings.exists()):
    raise SystemExit("Expected a fresh private window-actions.sh test")

movie = None
if destination:
    output = Path(destination)
    if (not output.is_absolute() or output.suffix != ".mp4" or not output.parent.is_dir()
            or os.path.lexists(output) or root in output.resolve().parents):
        raise SystemExit("Expected a new absolute .mp4 path outside the disposable desktop")
    movie = Recorder(output)

pointer = connect_pointer()
ipc, = runtime.glob("sway-ipc.*.sock")


def finish_movie():
    global movie
    current, movie = movie, None
    if current:
        current.finish()


def wait(predicate, label, seconds=6):
    deadline = monotonic() + seconds
    while monotonic() < deadline:
        if predicate():
            return
        sleep(.06)
    raise AssertionError("Timeout waiting for " + label)


def session(state):
    sp.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.login1",
            "/session", "org.tandem.Test.SetState", "string:" + state],
           stdout=sp.DEVNULL, check=True, timeout=4)
    sleep(.6)


def click(x, y):
    pointer.click(x, y)
    sleep(.7 if movie else .45)


def capture(name):
    if movie and recording_start is not None:
        print("FRAME", name, round(monotonic() - recording_start, 3), flush=True)
    if os.environ.get("CAPTURE_DIR"):
        dest = Path(os.environ["CAPTURE_DIR"]) / f"layout-{theme}-{choice}-{name}.png"
        dest.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        sp.run(["grim", dest], check=True, timeout=5)


def pixels(geometry):
    raw = sp.check_output(["grim", "-g", geometry, "-t", "ppm", "-"], timeout=5)
    header, dimensions, depth, data = raw.split(b"\n", 3)
    width, height = map(int, geometry.split()[1].split("x"))
    assert (header, dimensions, depth) == (b"P6", f"{width} {height}".encode(), b"255")
    assert len(data) == width * height * 3
    return zip(data[::3], data[1::3], data[2::3])


def album_colors():
    # The middle of the temporary album covers a blank part of the Notes canvas.
    return len(set(pixels("1206,560 164x80")))


def prompt_visible():
    # Accent fill around the local restore label, excluding the rounded corners.
    colors = pixels("854,145 80x24")
    return sum(b > 130 and b-r > 65 and b-g > 30 for r, g, b in colors) > 960


def isolated():
    wait(lambda: not list(runtime.glob("ta-*")), "temporary grant cleanup")
    assert sp.run(entry, stdin=sp.DEVNULL, capture_output=True, timeout=4).returncode == 1


def saved_fields():
    if not settings.exists():
        return {}
    assert not settings.is_symlink() and settings.stat().st_uid == os.getuid()
    assert not settings.stat().st_mode & 0o077
    fields = {}
    section = None
    for line in settings.read_text().splitlines():
        if line.startswith("["):
            section = line
        field, _, value = line.partition("=")
        if section == "[General]" and field in (key, "session"):
            assert field not in fields
            data = json.loads(value)
            fields[field] = json.loads(data) if isinstance(data, str) else data
    return fields


def read_config(*, check_focus=False):
    fields = saved_fields()
    rows = fields.get("session", [])
    if check_focus:
        front = [row["id"] for row in rows if row["front"]]
        stack = [row["id"] for row in sorted(rows, key=lambda row: row["order"]) if row["id"] in split]
        assert front == ["files"] and stack == ["notes", "files"], ("unexpected focus or stacking", front, stack)
    return {row["id"]: row["mode"] for row in rows if row["id"] in split}, fields.get(key)


def check_record(record):
    assert set(record) == {"v", "time", "space", "changes", "fingerprint"}
    assert record["v"] == 1 and 0 <= time() - record["time"] < 120 and record["space"] == 0
    assert re.fullmatch("[0-9a-f]{64}", record["fingerprint"])
    assert sorted(record["changes"], key=lambda row: row["app"]) == [
        {"app": name, "from": original[name], "to": mode} for name, mode in split.items()]


def modes(state):
    return {row["app"]: row["layout"] for row in state["windows"] if row["app"] in split}


@contextmanager
def desktop(first=False):
    global recording_start
    env = dict(os.environ, TANDEM_INDEX_MODE="embedded", TANDEM_MCP_SANDBOX="1",
               XDG_STATE_HOME=str(root / "state"), XDG_DATA_HOME=str(root / "data"))
    for name in ("TANDEM_WISH_URL", "TANDEM_SEMANTIC_DIR", "ACI_TOKEN", "DISPLAY"):
        env.pop(name, None)
    if lock_intent:
        # Only the private Qt child gets this PATH. Keep run.sh's dirname
        # available without letting the shortcut start an installed locker.
        assert env["TANDEM_LOCKER"] == "swaylock" and env["WAYLAND_DISPLAY"]
        env["PATH"] = str(root / "no-locker")
        assert shutil.which("swaylock", path=env["PATH"]) is None
    args = [app / "run.sh", "--offline", "--" + theme]
    if not destination:
        args.append("--reduced-motion")
    with tempfile.TemporaryFile(dir=root) as errors, sp.Popen(
            args, env=env,
            stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=errors) as proc:
        def mapped():
            assert proc.poll() is None, "Qt exited"
            tree = json.loads(sp.check_output(["swaymsg", "-s", ipc, "-rt", "get_tree"], timeout=4))

            def contains(node):
                return node.get("pid") == proc.pid or any(
                    contains(child) for child in node["nodes"] + node["floating_nodes"])
            return contains(tree)

        try:
            wait(mapped, "new desktop surface", 15)
            assert (app / "tandem-os").samefile(f"/proc/{proc.pid}/exe")
            sleep(1.2)
            isolated()
            if first and movie:
                recording_start = monotonic()
                movie.start()
                sleep(.8)
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except sp.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)
                    raise
            errors.seek(0)
            for line in errors.read().decode(errors="replace").splitlines():
                if re.search(r"\.qml\b|QQml|QML |ReferenceError|TypeError|SyntaxError|binding loop", line, re.I):
                    raise AssertionError("Qt diagnostic: " + line[:300])


def crash(proc):
    assert proc.poll() is None and (app / "tandem-os").samefile(f"/proc/{proc.pid}/exe")
    proc.kill()
    assert proc.wait(timeout=5) == -signal.SIGKILL


def rpc(client, serial, method, **params):
    msg = dict(jsonrpc="2.0", method=method, params=params)
    if serial is not None:
        msg["id"] = serial
    client.stdin.write(json.dumps(msg).encode() + b"\n")


def check_notification(reply):
    # aci-mcp subscribes to access changes during initialization. Removing
    # a provider can enqueue this empty notification just before shutdown.
    assert isinstance(reply, dict) and reply.get("jsonrpc") == "2.0"
    assert set(reply) <= {"jsonrpc", "method", "params"}
    assert reply.get("method") == "notifications/tools/list_changed"
    assert reply.get("params") in (None, {})


def response(client, serial):
    while True:
        assert select.select([client.stdout], [], [], 8)[0], "MCP stalled"
        reply = json.loads(client.stdout.readline())
        if reply.get("id") == serial:
            assert "result" in reply and not reply["result"].get("isError"), "MCP request failed"
            return reply["result"]
        check_notification(reply)


def action(client, serial, name="get_context", **args):
    rpc(client, serial, "tools/call", name="call_action",
        arguments=dict(app_id="org.tandem.Windows", action_id=name, args=args))


def context(client, serial):
    action(client, serial)
    return response(client, serial)["structuredContent"]


@contextmanager
def connect(*, photos=True):
    click(740, 743)  # Settings
    click(750 if photos else 618, 390)  # Local grant on this private desktop only
    sleep(1.1)
    with sp.Popen(entry, stdin=sp.PIPE, stdout=sp.PIPE, bufsize=0) as client:
        try:
            rpc(client, 1, "initialize", protocolVersion="2025-06-18", capabilities={},
                clientInfo=dict(name="layout-restart", version="1"))
            assert not select.select([client.stdout], [], [], 1.55)[0]
            click(612, 390)
            assert response(client, 1)["serverInfo"]["name"] == "aci-mcp"
            rpc(client, None, "notifications/initialized")
            state = context(client, 2)
            assert state["active"] == "settings" and not state["undo_available"]
            if photos:
                assert not state["album_visible"] and state["photo_count"] == 0
            else:
                assert "photo_count" not in state and "album_visible" not in state
            yield client, state
        finally:
            if client.poll() is None:
                client.stdin.close()
                client.wait(timeout=5)
    isolated()


def manual_roundtrip(chord, client, state):
    def order():
        return max(row["order"] for row in saved_fields()["session"])

    layout, record = read_config(check_focus=True)
    assert layout == split and record and state["active"] == "files"
    check_record(record)
    before = order()
    # Reuse the private seat and real key events from local-stale.py, skipping
    # only its slow-motion demo pauses. Both must fit one 135 ms save interval.
    with patch.dict(chord.__globals__, sleep=lambda _: None):
        start = monotonic()
        chord(8, 106)  # Alt+Right
        chord(8, 105)  # Alt+Left
        assert monotonic() - start < .135, "keyboard dispatch exceeded the save debounce"
    # Each manual tile increments the focused window's order once. Merely
    # observing the original split would also pass if neither key arrived.
    wait(lambda: order() >= before + 2, "both manual tile shortcuts to reach disk")
    assert order() == before + 2
    after = context(client, 6)
    assert after["active"] == "files" and modes(after) == split and not after["undo_available"]
    assert read_config(check_focus=True) == (split, None), "manual round trip revived recovery"
    print("PASS Alt+Right, Alt+Left revoked immediate undo and persistent recovery", flush=True)


def apply_and_crash(previous=None, chord=None):
    with desktop(first=previous is None) as proc, connect(photos=not chord) as (client, _):
        click(574, 743)  # Notes
        click(490, 743)  # Files
        if not chord:
            click(306, 18)
            click(341, 65)  # Select both synthetic fixture photos
        before = context(client, 3)
        assert before["active"] == "files" and modes(before) == (split if previous else original)
        if chord:
            action(client, 4, "request_layout", revision=before["revision"], app="files", layout="left", pair="notes")
        else:
            assert before["photo_count"] == 2
            action(client, 4, "request_album", revision=before["revision"], split_notes=True)
        assert not select.select([client.stdout], [], [], 1.65 if movie else .8)[0]
        click(862, 145)
        result = response(client, 4)["structuredContent"]
        assert result["status"] == "applied" and result["receipt"]
        state = context(client, 5)
        assert state["undo_available"] and modes(state) == split
        wait(lambda: read_config()[0] == split, "committed session")
        if chord:
            manual_roundtrip(chord, client, state)
        else:
            assert state["album_visible"] and album_colors() > 500, "expected a rendered album photo"
        if previous:
            assert read_config() == (split, previous)
            click(829, 661)  # Dismiss this album's undo chip, without undoing the previous split.
            assert not context(client, 6)["undo_available"]
            assert read_config() == (split, previous), "dismissal discarded another layout change"
            print("PASS dismissing a second album kept the original recovery record", flush=True)
        if os.environ.get("TANDEM_RESTART_DEBUG") or current_review:
            capture("applied")
        if movie:
            sleep(1.6)
        if current_review:
            record = read_config(check_focus=True)[1]
            check_record(record)
            click(956, 18)  # Stop access in the menu bar, leaving MCP stdin open.
            client.wait(timeout=6)
            for row in client.stdout.read().splitlines():
                check_notification(json.loads(row))
            isolated()
            assert proc.poll() is None and read_config() == (split, record)
            assert not prompt_visible() and album_colors() < 100
            capture("revoked")
            print("PASS stopped, broker closed, album gone, no automatic rollback", flush=True)
            if movie:
                sleep(1)
            click(468, 18)  # Files → Window
            capture("menu")
            if movie:
                sleep(1.1)
            click(564, 64)
            capture("review")
            assert prompt_visible() and proc.poll() is None
            print("PASS current desktop menu opened a local review without reconnecting", flush=True)
            return restart(record, proc)
        crash(proc)
        client.wait(timeout=6)
        trailing = client.stdout.read()
        for line in trailing.splitlines():
            check_notification(json.loads(line))
        if trailing:
            print("PASS only empty tools/list_changed notifications before MCP EOF",
                  len(trailing.splitlines()), flush=True)
    layout, record = read_config()
    assert layout == split
    if chord:
        assert record is None
        print("PASS layout-only pair, split, manual round trip, SIGKILL, old MCP closed", flush=True)
        return None
    print("PASS real pair, two selected images, combined album and split, SIGKILL, old MCP closed", flush=True)
    assert record, "no persistent layout recovery"
    check_record(record)
    return record


@contextmanager
def held_review(record):
    def checks(method):
        return sp.check_output(["dbus-send", "--session", "--print-reply",
            "--dest=org.freedesktop.login1", "/session", "org.tandem.Test." + method],
            timeout=3, text=True)

    checks("HoldChecks")
    try:
        pointer.click(893, 157)
        sleep(.12)
        assert read_config() == (split, record)
        yield
    finally:
        released = checks("ReleaseChecks")
    assert re.search(r"int32 [1-8]\b", released), "no login1 reply held"
    sleep(.4)


def restart(record, current=None):
    with (nullcontext(current) if current is not None else desktop()) as proc:
        assert read_config() == (split, record), "layout changed before local decision"
        assert album_colors() < 100, "album photo persisted after restart"
        pointer.move(1100, 695)
        sleep(.4)
        if choice == "roundtrip":
            assert record is None and not prompt_visible(), "manual edits revived a stale restore prompt"
            assert read_config(check_focus=True) == (split, None)
            print("PASS restart kept manual split, no stale restore prompt", flush=True)
            return
        assert prompt_visible(), "missing recovery prompt"
        capture("prompt")
        if movie:
            sleep(2)
        if os.environ.get("TANDEM_RESTART_POWER") == "1":
            def power(state):
                sp.run(["dbus-send", "--session", "--print-reply",
                        "--dest=org.freedesktop.login1", "/session",
                        "org.tandem.Test.SetPower", "string:" + state],
                       check=True, stdout=sp.DEVNULL, timeout=3)

            # Keep the Qt process focused. Hold the server's old, positive
            # Session reply until both power transitions have ended.
            with held_review(record):
                power("sleep-on")
                wait(lambda:not prompt_visible(), "withdrawn recovery prompt")
                power("shutdown-on")
                power("sleep-off")
                sleep(.3)
                assert not prompt_visible(), "waking revived recovery during shutdown"
                power("shutdown-off")
                sleep(.28)
            wait(prompt_visible, "fresh local choice after the late approval")
            assert read_config(check_focus=True) == (split, record)
            assert proc.poll() is None and not list(runtime.glob("ta-*"))
            # The screen may have missed a signal. Even then a stale click
            # cannot write the saved layout after the manager starts sleep.
            power("silent-sleep-on")
            click(893, 157)
            assert read_config(check_focus=True) == (split, record)
            wait(lambda:not prompt_visible(), "unsignalled sleep detected at review")
            power("sleep-off")
            wait(prompt_visible, "new local choice after sleep")
            print("PASS power interrupted a pending local recovery, silent sleep refused, split and record retained",
                  "same session" if current else "restart", flush=True)
        if os.environ.get("TANDEM_RESTART_CLASS") == "1":
            with held_review(record):
                session("class-lock-screen")
                assert not prompt_visible(), "lock screen retained recovery prompt"
            assert read_config(check_focus=True) == (split, record)
            session("active")
            wait(prompt_visible, "user returned to the original recovery prompt")
            # Suppress the signal so the desktop still shows a stale card.
            # The fresh local GetAll at click time must reject the action.
            sp.run(["dbus-send", "--session", "--print-reply",
                    "--dest=org.freedesktop.login1", "/session", "org.tandem.Test.SetSilentGreeter"],
                   stdout=sp.DEVNULL, check=True, timeout=3)
            assert prompt_visible()
            click(893, 157)
            assert read_config(check_focus=True) == (split, record), "greeter wrote a layout"
            session("active")
            wait(prompt_visible, "re-enabled user choice after denied recovery")
            print("PASS delayed recovery on lock-screen and unsignalled greeter both rejected", flush=True)
        if os.environ.get("TANDEM_RESTART_LOCK") == "1":
            session("locked")
            assert not prompt_visible()
            click(893, 157)
            assert read_config() == (split, record)
            session("active")
            wait(prompt_visible, "prompt after unlocking")
            print("PASS locked session ignored a delayed restore click", flush=True)
        if os.environ.get("TANDEM_RESTART_DISPLAY") == "1":
            # The second screen mode has the same logical 1440x810 bounds.
            # A press on the old prompt must not survive the round trip.
            sock, = runtime.glob("sway-ipc.*.sock")
            pointer.move(893,157)
            sleep(.12)
            pointer.press()
            try:
                sleep(.15)
                for mode,scale in (("2160x1215","1.5"),("1440x810","1")):
                    reply = sp.check_output(["swaymsg","-s",sock,"-rt","command",
                                             f"output HEADLESS-1 mode {mode} scale {scale}"],timeout=4)
                    assert all(r["success"] for r in json.loads(reply))
                    sleep(.45)
            finally:
                pointer.release()
            sleep(.45)
            assert read_config() == (split, record), "old display press applied to the new prompt"
            wait(prompt_visible, "can still choose after reconfiguration")
            print("PASS output round trip cancelled the held restore button, new choice available", flush=True)
        if lock_intent:
            # The private login stays active throughout. Check that Qt
            # received the shortcut by observing its missing-locker toast.
            toast = "674,656 92x18" if theme == "light" else "674,650 92x18"
            before = list(pixels(toast))
            with held_review(record):
                shortcut(4 | 8, 38)  # Ctrl+Alt+L
                assert list(pixels(toast)) != before, "no lock-intent feedback"
            assert read_config(check_focus=True) == (split, record), "late restore applied after lock intent"
            wait(prompt_visible, "re-enabled recovery after lock intent")
            assert proc.poll() is None and not list(runtime.glob("ta-*"))
            print("PASS no-locker shortcut invalidated delayed recovery, split and local choice retained",
                  "same session" if current else "restart", flush=True)
        if os.environ.get("TANDEM_RESTART_REVIEW") == "1":
            sock, = runtime.glob("sway-ipc.*.sock")
            with held_review(record):
                reply=sp.check_output(["swaymsg","-s",sock,"-rt","command",
                    "output HEADLESS-1 mode 2160x1215 scale 1.5"], timeout=4)
                assert all(r["success"] for r in json.loads(reply))
                sleep(.25)
            assert read_config() == (split, record), "late login response applied across output change"
            sp.run(["swaymsg","-s",sock,"output","HEADLESS-1","mode","1440x810","scale","1"],
                   check=True,stdout=sp.DEVNULL,timeout=4)
            sleep(.45)
            wait(prompt_visible, "re-enabled local decision after a late login response")
            print("PASS delayed login1 approval ignored across mode change, current choice enabled", flush=True)
        expected = original if choice == "restore" else split
        if choice == "edit":
            click(82, 81)  # Manually maximize Files
            expected = dict(split, files="max")
            wait(lambda: read_config() == (expected, None), "manual edit to revoke recovery")
            click(893, 157)  # A late click must not restore earlier geometry.
        else:
            read_config(check_focus=True)
            click(893 if choice == "restore" else 786, 157)
        wait(lambda: read_config() == (expected, None), "local " + choice)
        if choice != "edit":
            read_config(check_focus=True)
            print("PASS decision kept Files in front, no focus through the prompt", flush=True)
        assert not prompt_visible()
        if current is not None:
            assert current.poll() is None and not list(runtime.glob("ta-*"))
            capture("resolved")
        if movie:
            sleep(1.8)
            finish_movie()
        crash(proc)
        print("PASS", "same session" if current else "restart", "kept split until local choice, persisted", theme, choice, flush=True)
    with desktop():
        assert read_config(check_focus=choice != "edit") == (expected, None)
        assert not prompt_visible(), "recovery prompt repeated"
        with connect() as (_, state):
            assert modes(state) == expected
        assert read_config() == (expected, None)
        print("PASS second restart, no repeat, new grant verified layout, no album or old undo", flush=True)


try:
    for role in ("tandem-os", "tandem-windows", "tools/tandem-agent"):
        with (app / role).open("rb") as binary:
            print(role, hashlib.file_digest(binary, "sha256").hexdigest(), flush=True)
    session("active")
    if choice != "roundtrip":
        for palette, name in (("light", "白崖海岸.jpg"), ("dark", "蓝调时刻.jpg")):
            shutil.copyfile(app / ("assets/wallpaper-" + palette + ".jpg"), Path.home() / name)
    with ExitStack() as seat:
        shortcut = None
        if choice == "roundtrip" or lock_intent:
            private = runpy.run_path(str(Path(__file__).with_name("local-stale.py")))
            shortcut = private["keyboard"](seat, pointer)
        if lock_intent:
            tools = root / "no-locker"
            tools.mkdir(mode=0o700)
            (tools / "dirname").symlink_to("/usr/bin/dirname")
        record = apply_and_crash(chord=shortcut if choice == "roundtrip" else None)
        if os.environ.get("TANDEM_RESTART_REPEAT") == "1":
            assert not movie and apply_and_crash(record) == record
        if not current_review:
            restart(record)
finally:
    try:
        finish_movie()
    finally:
        pointer.close()
