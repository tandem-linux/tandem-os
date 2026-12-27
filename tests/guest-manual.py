"""Two of three hand-picked images, no index grant, in lab-lock's disposable SDDM guest."""
import os
import re
import runpy
import time


def exercise(vm, frame, save, click, chord, login_again, send):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "manual"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, button, _ = helpers(vm, frame, save, click, chord, "manual")
    images = runpy.run_path("tests/guest-layout.py")
    picture, matches = images["picture"], images["matches"]
    red, green, excluded = images["RED"], images["GREEN"], (183, 12, 225)

    def check(phase):
        # Read-only protocol hello, on-disk grant, application stores. Return
        # only a digest so the same receipt can be checked across the login.
        return run(r"""
            python3 -IB - "$1" <<'PY'
import hashlib,json,os,re,socket,sys
from pathlib import Path
phase=sys.argv[1]
config=Path(".config/tandem/file-index.ini")
fields={s.partition("=")[0] for s in config.read_text().splitlines()} if config.exists() else set()
assert not fields.intersection(("root","selectedRoot","rootIdentity","grantId","ocr","purgePending"))
assert not any(Path(".cache/tandem/file-index").glob("local-v1.sqlite*")), "Index database created"
with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(4)
    client.connect(os.environ["XDG_RUNTIME_DIR"]+"/tandem/index.sock")
    hello=dict(op="hello",version=2,store=str(Path.home()/".cache"),config=str(Path.home()/".config"))
    client.sendall(json.dumps(hello).encode()+b"\n")
    with client.makefile("rb") as stream:
        live=json.loads(stream.readline(65536))
    assert live["op"]=="state" and not live["busy"] and live["count"]==0
    assert not live["root"] and not live["grantId"] and not live["ocr"], "Unexpected live grant"
settings=Path(".config/tandem/desktop.ini")
lines=settings.read_text().splitlines() if settings.is_file() else []
def read(key,default):
    values=[s.partition("=")[2] for s in lines if s.startswith(key+"=")]
    if not values: return default
    value,=values
    if value.startswith('"'):
        value=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})",lambda m:r"\u"+m[1].zfill(4),value))
    return json.loads(value)
assert not any(d.get("taskId") for d in read("tandem.files.v1",[])), "Unexpected task note"
docs=[d for d in read("tandem.native.wishes.v1",{}).values() if d.get("taskId")]
if phase=="empty":
    assert not docs, "A checklist was saved before confirmation"
else:
    doc,=docs
    assert doc["taskStatus"]==phase and doc["title"]=="Orbit"
    assert "taskInboxRequested" not in doc and "taskChecklistTarget" not in doc
    boxes=[r["component"]["CheckBox"] for r in doc["components"] if "CheckBox" in r["component"]]
    assert len(boxes)==2 and all(doc["data"][b["value"]["path"]] is False for b in boxes)
    names={b["label"]["literalString"].split()[-1] for b in boxes}
    assert names=={"MAPLE.png","RIVER.png"}, "Unexpected selection"
    payload=json.dumps({k:v for k,v in doc.items() if k not in ("taskStatus","modified")},sort_keys=True)
    assert "ORANGE.png" not in payload and "/home/" not in payload
    print(hashlib.sha256(payload.encode()).hexdigest())
PY
        """, phase)

    def wait(name, condition, timeout=8):
        deadline = time.monotonic()+timeout
        while time.monotonic() < deadline:
            pixels = frame()
            if len(pixels) != 1440*900*3:
                raise RuntimeError("Expected a 1440x900 RGB desktop")
            if condition(pixels):
                save("manual-"+name, pixels)
                return pixels
            time.sleep(.25)
        raise RuntimeError("Missing manual selection state "+name)

    def thumbnail(pixels, color):
        # Locate the actual file tile, regardless of the default sort order.
        points = [(x, y) for x in range(390, 990, 5) for y in range(145, 309, 5)
                  if all(abs(pixels[(y*1440+x)*3+i]-v) < 30 for i, v in enumerate(color))]
        if len(points) < 70:
            return None
        return tuple(sorted(axis)[len(points)//2] for axis in zip(*points))

    def paste(text):
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', text)
        chord("ctrl", "a")
        chord("ctrl", "v")
        time.sleep(.3)

    def review(round_no):
        chord("ctrl", "shift", "k")
        time.sleep(.8)
        paste("把选中的图片整理成核对清单")
        chord("ret")
        capture(round_no+"-read", 1)
        approve = button((860, 505, 1060, 570))
        verify_text("393,316 295x34", "2张图片", "chi_sim", 7)
        check("empty")
        click(*approve)
        # Both real thumbnails must be present inside the review sheet, and
        # its bottom action must be at the height for exactly two rows.
        wait(round_no+"-picked", lambda p:
             all(matches(p, 404, 358, 108, 242, c)>200 for c in (red, green))
             and matches(p, 404, 358, 108, 242, excluded)<10)
        click(*button((870, 599, 1060, 669)))
        click(602, 322)
        paste("Orbit")
        capture(round_no+"-draft")
        confirm = button((865, 660, 1060, 720))
        check("empty")
        return confirm

    root = run(r"""
        test "$(id -un)" = tandem
        test "$HOME" = /home/tandem
        test "$(ls /sys/class/net)" = lo
        test "$XDG_RUNTIME_DIR" = /run/user/1000
        test -S "$XDG_RUNTIME_DIR/bus"
        test -x /opt/tandem/tandem-tasks
        mktemp -d "$HOME/TandemManual-XXXXXXXX"
    """)
    if not re.fullmatch(r"/home/tandem/TandemManual-[A-Za-z0-9]{8}", root):
        raise RuntimeError("Unexpected guest scratch directory")
    try:
        check("empty")
        original = run(r"""
            cd "$1"
            printf %s "$2" | base64 -d >MAPLE.png
            printf %s "$3" | base64 -d >ORANGE.png
            printf %s "$4" | base64 -d >RIVER.png
            sha256sum *.png
        """, root, picture(red), picture(excluded), picture(green))
        run(r"""
            gdbus call --session --timeout 4 --dest org.freedesktop.FileManager1 \
              --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowFolders \
              "['file://$1']" "''"
        """, root)
        time.sleep(.7)  # Do not aim at moving tiles during the window entrance animation.
        pixels = wait("01-files", lambda p: all(thumbnail(p, c) for c in (red, green, excluded)))
        click(*thumbnail(pixels, red))
        try:
            send([{"type":"key","data":{"down":True,"key":{"type":"qcode","data":"ctrl"}}}])
            click(*thumbnail(pixels, green))
        finally:
            send([{"type":"key","data":{"down":False,"key":{"type":"qcode","data":"ctrl"}}}])
        capture("02-selected")
        if os.environ.get("TANDEM_QA_PICK_BOTH") == "1":
            # Check the actual suggestion in both the compact assistant and
            # the version with the extra window-management row.
            chord("ctrl", "shift", "k")
            capture("02-assistant", 1)
            click(508, 244 if os.environ.get("TANDEM_QA_NO_MODELS") == "1" else 282)
            time.sleep(.4)
            chord("ctrl", "a")
            chord("ctrl", "c")
            capture("02-prompt")
            run('test "$(timeout 3 wl-paste --no-newline)" = "把选中的图片整理成手记和核对清单"')
            chord("ret")
            capture("02-review", 1)
            verify_text("393,316 295x34", "2张图片", "chi_sim", 7)
            check("empty")
            click(*button((860, 505, 1060, 570)))
            wait("02-verified", lambda p:
                 all(matches(p, 404, 358, 108, 242, c)>200 for c in (red, green))
                 and matches(p, 404, 358, 108, 242, excluded)<10)
            chord("ctrl", "w")
            time.sleep(.8)
            check("empty")
            print("PASS paired suggestion only read the two selected photos without an index", flush=True)
        review("03")
        chord("ctrl", "w")
        capture("04-cancelled")
        check("empty")
        print("PASS explicit selection, read approval and draft cancellation without saving or indexing", flush=True)
        click(*review("05"))
        capture("06-saved", 1.5)
        saved = check("created")
        chord("ctrl", "w")
        time.sleep(.8)
        login_again()
        chord("ctrl", "shift", "j")
        capture("07-receipt", 1)
        if check("created") != saved:
            raise RuntimeError("Checklist changed on login")
        # The unconfigured index button anchors the receipt strip immediately
        # above it. Check its title before clicking the non-primary Undo.
        _, y = button((385, 550, 552, 620))
        verify_text(f"408,{y-93} 196x32", "Orbit", psm=7)
        click(908, y-66)
        capture("08-archived", 1.5)
        if check("undone") != saved or run('cd "$1"; sha256sum *.png', root) != original:
            raise RuntimeError("Rollback changed the source images or checklist contents")
        print("PASS only MAPLE and RIVER saved, receipt survived login, archived, no index or source changes",
              flush=True)
    finally:
        run('cd "$1"; rm -f -- MAPLE.png ORANGE.png RIVER.png; rmdir -- "$1"', root)
