"""Drive the Wayland assistant in lab-lock's SDDM guest.

Set TANDEM_QA_OPEN_PAIR=1 to start from the untouched login desktop instead
of opening Files and Notes manually for the default split-and-album test.
"""
import base64
import json
import os
import re
import runpy
import struct
import time
import zlib


RED = (227, 29, 63)
GREEN = (12, 195, 101)
OPEN_PAIR = "打开文件和手记，左右分屏"
PROMPT = "把文件和手记左右分屏，用选中的照片做一个临时相册"


def picture(color):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind+data))

    header = struct.pack(">IIBBBBB", 320, 240, 8, 2, 0, 0, 0)
    rows = (b"\0" + bytes(color)*320)*240
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
    return base64.b64encode(png).decode("ascii")


def matches(pixels, x, y, width, height, color):
    # CPU scanout is RGB, GPU updates may be JPEG. Allow small channel
    # differences, but not the disabled button's 42% opacity.
    count = 0
    for row in range(y, y+height, 3):
        offset = (1440*row+x)*3
        for i in range(offset, offset+width*3, 9):
            if (abs(pixels[i]-color[0]) < 30 and abs(pixels[i+1]-color[1]) < 30
                    and abs(pixels[i+2]-color[2]) < 30):
                count += 1
    return count


def exercise(vm, frame, save, click, chord, updates=None):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "layout"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    open_pair = os.environ.get("TANDEM_QA_OPEN_PAIR") == "1"
    run, capture, verify_text, button, _ = helpers(vm, frame, save, click, chord, "layout")
    root = run(r"""
        test "$(id -un)" = tandem
        test "$HOME" = /home/tandem
        test "$(ls /sys/class/net)" = lo
        test -S "$XDG_RUNTIME_DIR/bus"
        cd /opt/tandem
        for program in aci-manager aci-cli aci-mcp tandem-windows tools/tandem-agent \
                       /usr/bin/bwrap /usr/bin/prlimit /opt/tandem-ai/{node/bin/node,agent/bin/python}; do
            test -x "$program" || { echo "Missing local assistant component: $program" >&2; exit 1; }
        done
        test -s /opt/tandem-ai/tandem-qwen3/Qwen3-0.6B-Q4_K_M.gguf || { echo 'Missing Qwen3' >&2; exit 1; }
        mktemp -d "$HOME/TandemLayout-XXXXXXXX"
    """)
    if not re.fullmatch(r"/home/tandem/TandemLayout-[A-Za-z0-9]{8}", root):
        raise RuntimeError("Unexpected test directory")

    def layout(split=False, *, initial=False):
        # Verify the two real application windows and the local rollback point.
        # Keep all other settings, paths and session data inside the guest.
        report = run(r"""
            python3 -IB - "$1" "$2" <<'PY'
import json,re,sys
from pathlib import Path
lines = Path(".config/tandem/desktop.ini").read_text().splitlines()
def read(key, default):
    raw = next((s.partition("=")[2] for s in lines if s.startswith(key+"=")), "")
    if not raw:
        return default
    value = json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m:r"\u"+m[1].zfill(4), raw))
    return json.loads(value) if isinstance(value, str) else value
session = read("session", None)
if sys.argv[2] == "initial":
    # On the first login, absence of a saved session means the preloaded,
    # minimized Files window. A return from the proposal must not open Notes.
    if session is not None:
        row, = session
        assert row["id"] == "files" and row["min"] and not row["front"] and row["space"] == 0
    assert not read("agentLayoutRecoveryV1", {}).get("changes")
    print("initial")
    raise SystemExit
if sys.argv[2] == "pair":
    assert len(session) == 2
rows = {row["id"]:row for row in session if row["id"] in ("files","notes")}
assert rows["files"]["arg"] == sys.argv[1] and rows["files"]["front"] and not rows["notes"]["front"]
assert all(not row["min"] and row["space"] == 0 for row in rows.values())
print(json.dumps([{name:row["mode"] for name,row in rows.items()},
                  read("agentLayoutRecoveryV1", {}).get("changes", []),
                  {name:[row[k] for k in ("x","y","w","h","order")] for name,row in rows.items()}]))
PY
        """, "/home/tandem" if open_pair else root, "initial" if initial else "pair" if open_pair else "album")
        if initial:
            assert report == "initial"
            return
        modes, changes, geometry = json.loads(report)
        expected = {"files": "left", "notes": "right"} if split else {"files": "free", "notes": "free"}
        assert modes == expected, modes
        assert changes == ([{"app": k, "from": "free", "to": v} for k, v in expected.items()] if split else [])
        return geometry

    def wait_for(name, condition, timeout=6, timer=None):
        deadline = time.monotonic()+timeout
        while True:
            pixels = frame()
            if len(pixels) != 1440*900*3:
                raise RuntimeError("Expected a 1440x900 RGB desktop")
            if condition(pixels):
                if timer is not None:
                    print(f"Observed {name} after {time.monotonic()-timer:.2f}s", flush=True)
                save("layout-"+name, pixels)
                return
            if time.monotonic() >= deadline:
                raise RuntimeError("Missing "+name+" on the live desktop")
            time.sleep(.25)

    def files(p, left):
        return all(matches(p, left, 158, 370, 146, c) > 185 for c in (RED, GREEN))

    def album(p, color):
        return matches(p, 1230, 653, 132, 76, color) > 750

    def lights(p, left):
        # Three real Files title-bar controls. Check the free window or the
        # narrow left half independently of persisted state and JPEG quality.
        return all(matches(p, left+x-9, 65, 18, 42, color) >= 5 for x, color in
                   ((28, (255,100,93)), (50, (255,190,64)), (71, (79,202,134))))

    def library_digest():
        # Only the checksum of the seeded guest notebook crosses the boundary.
        return run(r"""
            set -o pipefail
            grep -m1 '^tandem\.files\.v1=' .config/tandem/desktop.ini | sha256sum
        """)

    def opening(p):
        return matches(p, 480, 280, 86, 38, (50,108,181)) > 100

    def prepare(name):
        chord("ret")
        wait_for(name, opening)
        layout(initial=True)
        return button((462, 260, 590, 360))

    try:
        original = run(r"""
            cd "$1"
            printf %s "$2" | base64 -d >01.png
            printf %s "$3" | base64 -d >02.png
            sha256sum 01.png 02.png
        """, root, picture(RED), picture(GREEN))
        if open_pair:
            layout(initial=True)
            notebook = library_digest()
            capture("01-start")
        else:
            click(574, 837)  # Notes first. ShowFolders restores Files in front, with nothing selected.
            run(r"""
                gdbus call --session --timeout 4 --dest org.freedesktop.FileManager1 \
                  --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowFolders \
                  "['file://$1']" "''"
            """, root)
            wait_for("01-files", lambda p: files(p, 398))
            chord("ctrl", "a")
            capture("02-selected")
            before = layout()
        chord("ctrl", "shift", "k")
        time.sleep(.65)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', OPEN_PAIR if open_pair else PROMPT)
        chord("ctrl", "v")
        wait_for("03-command", lambda p: matches(p, 889, 174, 63, 30, (53,110,182)) > 110)
        if open_pair:
            prepare("03-first-open")
            click(942, 245)  # Return without opening either window.
            wait_for("03-back", lambda p: matches(p, 889, 174, 63, 30, (53,110,182)) > 110
                     and not opening(p) and not lights(p, 170) and not lights(p, 10))
            time.sleep(.45)  # Let the desktop's 135 ms save timer settle.
            layout(initial=True)
            assert library_digest() == notebook
            assert run('cd "$1"; sha256sum 01.png 02.png', root) == original
            launch = prepare("03-confirm-open")
        measure = os.environ.get("TANDEM_QA_LAYOUT_TIMES") == "1"
        if measure:
            ticks = int(run(r"""
                python3 -IB - "$(pgrep -xu tandem tandem-os)" <<'PY'
from pathlib import Path
import sys
stats=(Path("/proc")/sys.argv[1]/"stat").read_bytes().rsplit(b")",1)[1].split()
print(int(stats[11])+int(stats[12]))
PY
            """))
            if updates:
                initial = updates()
        submitted = time.monotonic()
        if open_pair:
            click(*launch)
        else:
            chord("ret")
        wait_for("04-allow", lambda p: matches(p, 876, 262, 92, 28, (53,110,182)) > 160, 37, submitted)
        if measure:
            if updates:
                print("GPU updates to pairing:", updates()-initial,flush=True)
            # Only the synthetic request's launcher and its two known
            # descendants. Return bare boot-relative start deltas only.
            timing = run(r"""
                python3 -IB - "$(pgrep -xu tandem tandem-os)" "$1" "$2" <<'PY'
import os, sys, time
from pathlib import Path
def children(p):
    return [Path("/proc")/pid for thread in (p/"task").iterdir()
            for pid in (thread/"children").read_text().split()]
def launched(p, tool, mode):
    with (p/"cmdline").open("rb") as f:
        parts=f.read(256).split(b"\0")[:5]
    return b"/opt/tandem/tools/"+tool in parts and mode in parts
def start(p):
    return int((p/"stat").read_bytes().rsplit(b")",1)[1].split()[19])/os.sysconf("SC_CLK_TCK")
desktop=Path("/proc")/sys.argv[1]
stats=(desktop/"stat").read_bytes().rsplit(b")",1)[1].split()
delta=int(stats[11])+int(stats[12])-int(sys.argv[2])
print("Desktop CPU ms to pairing sample: %.0f" % (1000*delta/os.sysconf("SC_CLK_TCK")))
direct=children(desktop)
host,=[p for p in direct if launched(p,b"tandem_host.py",b"ask")]
arguments=(host/"cmdline").read_bytes().split(b"\0")
if sys.argv[3]=="prepared":
    assert arguments[arguments.index(b"ask")+1:]==[b"--prepared",b"split",b""]
else:
    assert b"--prepared" not in arguments and b"--runtime" in arguments
print("PASS desktop request path",sys.argv[3])
broker,=[p for p in direct if launched(p,b"tandem-agent",b"--desktop-broker")]
client,=[p for p in children(host) if launched(p,b"tandem-agent",b"--current")]
h,b,c=map(start,(host,broker,client))
assert h<=b<=c
print("Startup ms: host to broker %.0f, broker to MCP client %.0f, client to sample %.0f" %
      (1000*(b-h),1000*(c-b),1000*(time.clock_gettime(time.CLOCK_BOOTTIME)-c)))
PY
            """, str(ticks), "prepared" if open_pair else "classifier")
            print(timing,flush=True)
        if open_pair:
            verify_text("459,161 477x36", "文件在左", "chi_sim", 7)
            wait_for("04-opened", lambda p: lights(p, 170))
            before = layout()
        else:
            verify_text("459,161 477x36", "临时相册", "chi_sim", 7)
            assert layout() == before
        allowed = time.monotonic()
        click(922, 276)
        wait_for("05-preview", lambda p: matches(p, 810, 138, 102, 26, (53,107,180)) > 170
                 and (open_pair or (matches(p, 535, 104, 38, 32, RED) > 100
                                    and matches(p, 600, 104, 38, 32, GREEN) > 100)), 10, allowed)
        verify_text("670,92 254x32", "文件在左" if open_pair else "分屏", "chi_sim", 7)
        assert layout() == before
        approved = time.monotonic()
        click(862, 151)
        if open_pair:
            wait_for("06-applied", lambda p: lights(p, 10) and not lights(p, 170), 5, approved)
        else:
            wait_for("06-applied", lambda p: files(p, 180) and album(p, RED), 5, approved)
        start = "Open approval" if open_pair else "Command"
        print(f"{start} to visible layout including both reviews: {time.monotonic()-submitted:.2f}s", flush=True)
        assert layout(True) == before
        if open_pair:
            undo = time.monotonic()
            click(778, 755)
            wait_for("08-restored", lambda p: lights(p, 170) and not lights(p, 10), 6, undo)
            assert layout() == before
            assert library_digest() == notebook
            assert run('cd "$1"; sha256sum 01.png 02.png', root) == original
            print("PASS opening cancelled, pair opened, both approvals, split and undo, "
                  "both windows retained with original geometry, files and notes unchanged", flush=True)
            return
        click(1297, 701)
        wait_for("07-next-photo", lambda p: album(p, GREEN), 3)
        assert layout(True) == before
        undo = time.monotonic()
        click(778, 755)
        wait_for("08-restored", lambda p: files(p, 398) and not any(album(p, c) for c in (RED, GREEN)), 6, undo)
        assert layout() == before
        assert run('cd "$1"; sha256sum 01.png 02.png', root) == original
        print("PASS local Qwen3, two approvals, Files left, Notes right, both photos, undo and unchanged files",
              flush=True)
    finally:
        run('rm -f -- "$1/01.png" "$1/02.png"; rmdir -- "$1"', root)
