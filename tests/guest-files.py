"""Exercise FileManager1 over the real user bus in lab-lock's offline SDDM guest."""
import json
import os
from pathlib import PurePosixPath
import re
import runpy
import time


def exercise(vm, frame, save, click, chord, while_locked):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "files"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state / "path").read_text() == str(state / "run") + "\n"):
        raise RuntimeError("Expected lab-lock's disposable SDDM fixture")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, _, _ = helpers(vm, frame, save, click, chord, "files")
    root = run(r"""
        test "$(id -un)" = tandem && test "$HOME" = /home/tandem || exit 1
        test "$(ls /sys/class/net)" = lo
        test -S "$XDG_RUNTIME_DIR/bus"
        test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$XDG_RUNTIME_DIR/bus"
        mktemp -d "$HOME/TandemFiles-XXXXXXXX"
    """)
    if not re.fullmatch(r"/home/tandem/TandemFiles-[A-Za-z0-9]{8}", root):
        raise RuntimeError("Unexpected guest scratch directory")
    base = PurePosixPath(root)
    item = base / "Maple" / "ORANGE 票据.txt"
    folder = base / "Garden"
    service = "org.freedesktop.FileManager1"

    def request(method, *locations, error=None):
        uris = [p.as_uri() if isinstance(p, PurePosixPath) else p for p in locations]
        rc, out, err = vm["execute"]([
            "/usr/bin/gdbus", "call", "--session", "--timeout", "4", "--dest", service,
            "--object-path", "/org/freedesktop/FileManager1", "--method", service + "." + method,
            json.dumps(uris), "''"])
        if error:
            if rc and ("GDBus.Error:org.freedesktop.DBus.Error." + error + ":").encode() in err:
                return
        elif rc == 0 and out.strip() == b"()":
            return
        raise RuntimeError(f"{method} {uris}: expected {error or 'success'}, "
                           f"got exit {rc}, {err.decode(errors='replace')[-240:]}")

    def visible(directory, token):
        # Restored, centered Files window, 1440x900. Check both the window
        # title and its first grid entry, not a transient desktop message.
        verify_text("465,64 180x44", directory, psm=7)
        verify_text("408,278 183x64", token)

    def intact():
        run('test ! -L "$1"; test "$(cat -- "$1")" = "sample only"', str(item))

    def blocked():
        request("ShowItems", item, error="AccessDenied")
        request("ShowFolders", item.parent, error="AccessDenied")

    try:
        run(r"""
            cd "$1"
            mkdir Maple Garden
            printf 'sample only\n' > "$2"
            printf 'second folder\n' > Garden/FOREST.txt
            touch .hidden
            ln -s Maple Shortcut
            ln -s "$2" Alias
        """, root, str(item))
        request("ShowItems", item)
        capture("01-item", 1.2)
        visible("Maple", "ORANGE")
        # Let the temporary location outline expire before testing Delete.
        # Even opening a confirmation sheet would block the next request.
        capture("02-resting", 6.6)
        chord("delete")
        capture("03-delete")
        intact()
        request("ShowFolders", folder)
        capture("04-folder")
        visible("Garden", "FOREST")
        print("PASS UTF-8 ShowItems, no selection or Delete prompt, ShowFolders", flush=True)

        for method, locations in [
            ("ShowFolders", ["smb://127.0.0.1/fixture"]),
            ("ShowItems", [item.as_uri().replace("file://", "file://127.0.0.1", 1)]),
            ("ShowItems", [base / ".hidden"]),
            ("ShowItems", [base / "Alias"]),
            ("ShowItems", [base / "Shortcut" / item.name]),
            ("ShowFolders", ["file:///tmp"]),
            ("ShowItems", [base / "Missing.txt"]),
            ("ShowFolders", [item]),
            ("ShowItems", [item, folder / "FOREST.txt"]),
        ]:
            request(method, *locations, error="InvalidArgs")
        visible("Garden", "FOREST")
        print("PASS remote, hidden, linked, outside HOME, missing, wrong kind and multiple rejected", flush=True)

        # A real user selection must block navigation. The same requests
        # must also leave open sheets, the welcome page and the lock alone.
        for name, keys in [("05-selected", ("ctrl", "a")), ("06-location", ("ctrl", "l")),
                           ("07-task", ("ctrl", "shift", "j")), ("08-welcome", ("ctrl", "alt", "w"))]:
            chord(*keys)
            capture(name)
            blocked()
            chord("ret" if name.endswith("welcome") else "esc")
            time.sleep(.7)
            request("ShowFolders", folder)
            time.sleep(.5)
        visible("Garden", "FOREST")

        lock_checked = False

        def probe():
            nonlocal lock_checked
            run("pgrep -xu tandem tandem-lock >/dev/null")
            blocked()
            lock_checked = True

        while_locked(probe)
        if not lock_checked:
            raise RuntimeError("Missing FileManager1 probe while locked")
        capture("09-unlocked")
        visible("Garden", "FOREST")
        request("ShowItems", item)
        capture("10-restored")
        visible("Maple", "ORANGE")
        intact()
        print("PASS selection, dialogs, welcome and lock refused, no queued navigation, service restored", flush=True)
    finally:
        run(r"""
            cd "$1"
            rm -f -- Alias Shortcut .hidden "$2" Garden/FOREST.txt
            rmdir Maple Garden
            rmdir -- "$1"
        """, root, str(item))
