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
    details = os.environ.get("TANDEM_QA_FILE_DETAILS") == "1"
    second = item.with_name("RIVER.txt")
    extras = [item.with_name(f"ZZ-{i:02d}.txt") for i in range(15)]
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
        if details:
            request("ShowItems", item, second, error="AccessDenied")
            request("ShowItemProperties", item, error="AccessDenied")

    def outlines(expected):
        # Uncompressed Sway pixels avoid a dependency on JPEG edge quality.
        # At 1440x900 the restored grid starts at x=414, with 166px cells.
        # Count only the two vertical sides of each tile, away from the icon.
        counts = json.loads(run(r"""
            python3 -IB - <<'PY'
import json,re,subprocess
raw=subprocess.check_output(["grim","-g","414,160 498x190","-t","ppm","-"])
pixels=raw[re.match(rb"P6\s+498\s+190\s+255\s",raw).end():]
accents=((75,118,168),(102,140,195))
def blue(x,y):
    i=(y*498+x)*3
    return any(all(abs(pixels[i+j]-v)<9 for j,v in enumerate(rgb)) for rgb in accents)
def side(left):
    return sum(any(blue(x,y) for x in range(left,left+10)) for y in range(190))
print(json.dumps([[side(x),side(x+156)] for x in (0,166,332)]))
PY
        """))
        if any(min(edges)<100 if i<expected else max(edges)>10 for i, edges in enumerate(counts)):
            raise RuntimeError(f"Expected {expected} temporary location outlines, got edge counts {counts}")

    def check_trash():
        # These actions operate only on the new fixture in this offline guest.
        document = str(folder / "FOREST.txt")
        click(496, 238, "right")
        capture("17-file-menu")
        chord("end")
        time.sleep(.25)
        chord("ret")
        capture("18-trash-confirm")
        run('test "$(cat -- "$1")" = "second folder"', document)
        click(882, 512)
        run(r"""
            test ! -e "$1"
            cd "$HOME/.local/share/Trash"
            test "$(stat -c %a info/FOREST.txt.trashinfo)" = 600
            grep -Fxq "Path=$1" info/FOREST.txt.trashinfo
        """, document)
        click(1036, 829)
        capture("19-trash")
        verify_text("404,225 197x60", "FOREST")
        # Neither a menu nor the restore prompt may be replaced by a bus request.
        click(496, 199, "right")
        capture("20-trash-menu")
        blocked()
        chord("home")
        time.sleep(.25)
        chord("ret")
        capture("21-restore")
        blocked()
        run('test ! -e "$1"', document)
        click(886, 512)
        run('test "$(cat -- "$1")" = "second folder"', document)
        click(421, 86)
        capture("22-trash-back")
        visible("Garden", "FOREST")
        click(245, 431)
        capture("23-trash-empty")
        chord("backspace")
        capture("24-sidebar-back")
        visible("Garden", "FOREST")
        print("PASS Files right-click Delete, Dock Trash, restore, sidebar and Back to Garden", flush=True)

    def inspect_details():
        paths = [item, second, *extras]

        def grants():
            # Compare only the grant fields in this disposable account.
            return run(r"""
                config=$HOME/.config/tandem/file-index.ini
                if test -f "$config"; then
                    sed -nE '/^(grantId|rootIdentity|selectedRoot|root|ocr)=/p' "$config"
                fi | sha256sum
            """)

        before = grants()
        run(r"""
            printf 'second file\n' > "$1"
            chmod 0640 "$1"
            touch -t 202405181624.36 "$1"
            touch "${1%/*}/.hidden"
            ln -s "$1" "${1%/*}/ZZ-Link"
            shift
            touch -- "$@"
        """, str(second), *map(str, extras))
        for locations in ([item, item], [item, item.as_uri().replace("/ORANGE", "/%4FRANGE")],
                          [item, folder/"FOREST.txt"], [item, item.with_name(".hidden")],
                          [item, item.with_name("ZZ-Link")],
                          [item, item.with_name("Absent.txt")], [item, "smb://127.0.0.1/fixture"], paths):
            request("ShowItems", *locations, error="InvalidArgs")
        for locations in ([item, second], [base/"Alias"], [base/".hidden"], ["file:///tmp"],
                          [item.with_name("Absent.txt")], ["smb://127.0.0.1/fixture"]):
            request("ShowItemProperties", *locations, error="InvalidArgs")
        visible("Garden", "FOREST")

        request("ShowItems", *paths[:16])
        capture("11-sixteen", .8)
        outlines(3)
        verify_text("465,64 180x44", "Maple", psm=7)
        request("ShowItems", item, second)
        capture("12-two", .8)
        outlines(2)
        chord("delete")
        capture("13-faded", 6.6)
        outlines(0)
        visible("Maple", "ORANGE")
        verify_text("578,278 170x64", "RIVER")
        intact()
        print("PASS two temporary outlines without selection, 16 accepted, 17 and mixed inputs rejected", flush=True)

        request("ShowItemProperties", second)
        capture("14-properties", .8)
        blocked()
        # The 470x314 panel is centered in the Files content area. Keep
        # full screenshots for the exact path, timestamp and localized labels.
        verify_text("497,294 220x43", "只读", "chi_sim", 7)
        body = "498,337 444x199"
        verify_text(body, "RIVERtxt")
        verify_text(body, "Maple")
        verify_text(body, "2024-05-18")
        verify_text(body, "0640")
        verify_text(body, "1000")
        chord("esc")
        time.sleep(.5)
        request("ShowItemProperties", folder)
        capture("15-directory", .8)
        verify_text(body, "Garden")
        # Include the following line for Chinese layout recognition. A
        # three-glyph line alone is frequently misread at some DPI settings.
        try:
            verify_text("497,400 210x66", "文件夹", "chi_sim")
        except RuntimeError:
            verify_text(body, "文件夹", "chi_sim")
        chord("esc")
        time.sleep(.5)
        request("ShowFolders", folder)
        capture("16-closed")
        visible("Garden", "FOREST")
        run(r"""
            test ! -L "$1"
            test "$(cat -- "$1")" = 'second file'
            test "$(stat -c %a:%u:%s -- "$1")" = "640:$(id -u):12"
            test "$(date -r "$1" +%Y%m%d%H%M%S)" = 20240518162436
        """, str(second))
        if grants() != before:
            raise RuntimeError("FileManager1 unexpectedly changed image indexing permissions")
        print("PASS read-only file and directory properties, request exclusion, Esc and intact metadata", flush=True)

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

        if details:
            inspect_details()
        if os.environ.get("TANDEM_QA_TRASH") == "1":
            check_trash()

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
        if details:
            run('rm -f -- "$@"', str(second), str(item.with_name(".hidden")),
                str(item.with_name("ZZ-Link")), *map(str, extras))
        run(r"""
            cd "$1"
            rm -f -- Alias Shortcut .hidden "$2" Garden/FOREST.txt
            rmdir Maple Garden
            rmdir -- "$1"
        """, root, str(item))
