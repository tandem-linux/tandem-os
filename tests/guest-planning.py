"""Local assistant preference, saved work and a fresh SDDM session in lab-lock."""
import os
import re
import runpy
import time


def exercise(vm, frame, save, click, chord, login_again):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "planning"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")

    helpers = runpy.run_path("tests/guest-review.py")["desktop_checks"]
    run, capture, verify_text, button, _ = helpers(vm, frame, save, click, chord, "planning")
    images = runpy.run_path("tests/guest-layout.py")
    red, green = images["RED"], images["GREEN"]
    root = run(r"""
        test "$(id -un)" = tandem
        test "$HOME" = /home/tandem
        test "$(ls /sys/class/net)" = lo
        test "$XDG_RUNTIME_DIR" = /run/user/1000
        test -S "$XDG_RUNTIME_DIR/bus"
        test -x /opt/tandem/tandem-tasks
        mktemp -d "$HOME/TandemPlanning-XXXXXXXX"
    """)
    if not re.fullmatch(r"/home/tandem/TandemPlanning-[A-Za-z0-9]{8}", root):
        raise RuntimeError("Unexpected guest fixture path")

    def check(pref, status, opened=False):
        # Verify the same synthetic receipt throughout. Only a digest leaves the guest.
        return run(r"""
            python3 -IB - "$@" <<'PY'
import hashlib,json,re,sys
from pathlib import Path
pref,status,opened=sys.argv[1:]
lines=Path(".config/tandem/desktop.ini").read_text().splitlines()
assert [s.split("=",1)[1] for s in lines if s.startswith("tandem.localPlanning.v1=")]==([] if pref=="default" else [pref])
def read(key,default):
    rows=[s.partition("=")[2] for s in lines if s.startswith(key+"=")]
    if not rows:return default
    raw,=rows
    if raw.startswith('"'):
        raw=json.loads(re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})",lambda m:r"\u"+m[1].zfill(4),raw))
    return json.loads(raw)
assert not any(n.get("taskId") for n in read("tandem.files.v1",[]))
lists=[d for d in read("tandem.native.wishes.v1",{}).values() if d.get("taskId")]
if status=="empty":
    assert not lists
    raise SystemExit
doc,=lists
assert doc["taskStatus"]==status and doc["title"]=="Orbit"
boxes=[r["component"]["CheckBox"] for r in doc["components"] if "CheckBox" in r["component"]]
assert len(boxes)==2 and {b["label"]["literalString"].split()[-1] for b in boxes}=={"MAPLE.png","RIVER.png"}
if opened=="yes":
    assert [r["id"] for r in read("session",[]) if r.get("front") and not r["min"]]==[doc["id"]]
payload=json.dumps({k:v for k,v in doc.items() if k not in ("taskStatus","modified")},sort_keys=True)
print(hashlib.sha256(payload.encode()).hexdigest())
PY
        """, pref, status, "yes" if opened else "no")

    def shot(name):
        pixels = frame()
        assert len(pixels) == 1440*900*3, "Expected a 1440x900 fixture"
        save("planning-"+name, pixels)
        return pixels

    def select(name, enabled):
        # Wait for both thumbnails and the centered 1100px file window.
        for _ in range(36):
            pixels = frame()
            if all(images["matches"](pixels, 398, 150, 380, 165, c) > 190 for c in (red, green)):
                break
            time.sleep(.25)
        else:
            raise RuntimeError("Missing test images in Files")
        # Returning from Settings must restore keyboard focus without a click.
        chord("ctrl", "a")
        time.sleep(.6)
        pixels = shot(name)
        for x in (432, 599):
            offset = 3*(232*1440+x)
            r, g, b = pixels[offset:offset+3]
            assert b-r>17 and b>235 and g>210, "Both pictures must have an explicit selection"
        # Sample only the blue caption on the Files task button. Grim avoids
        # JPEG artifacts on the small glyphs. The adjacent icons are outside.
        amount = int(run(r"""
            set -o pipefail
            grim -g '1105,65 34x42' -t ppm - | python3 -IB -c '
import re,sys
data=sys.stdin.buffer.read()
p=data[re.match(rb"P6\s+34\s+42\s+255\s",data).end():]
assert len(p)==34*42*3
print(sum(b-r>75 and b-g>40 for r,g,b in zip(p[::3],p[1::3],p[2::3])))'
        """))
        assert (amount >= 22) == enabled, ("Files image task button", enabled, amount)
        return pixels

    def blocked(name):
        before = select(name+"-files", False)
        chord("ctrl", "shift", "k")
        time.sleep(.9)
        after = shot(name+"-blocked")
        # This area spans the assistant input and suggestions, not the clock.
        changed = sum(abs(before[i]-after[i]) > 36 for y in range(129, 300, 3)
                      for i in range((1440*y+463)*3, (1440*y+962)*3, 9))
        assert changed < 240, "Assistant appeared while disabled"
        chord("ctrl", "shift", "j")
        capture(name+"-records", 1)
        verify_text("394,336 320x41", "已关闭", "chi_sim", 7)
        verify_text("408,437 196x32", "Orbit", psm=7)
        assert check("off", "created") == saved

    def paste(text):
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', text)
        chord("ctrl", "a")
        chord("ctrl", "v")
        time.sleep(.3)

    def approval(name):
        chord("ctrl", "shift", "k")
        time.sleep(.8)
        paste("把选中的图片整理成核对清单")
        chord("ret")
        capture(name, 1)
        verify_text("393,316 295x34", "2张图片", "chi_sim", 7)
        return button((860, 505, 1060, 570))

    def account(name):
        click(739, 828)
        pixels = shot(name+"-settings")
        # Same anchor as guest-account, with Files as the only other window.
        # Exclude the red thumbnail behind Settings by its green channel.
        points = [(x,y) for y in range(161,205) for x in range(449,489)
                  for r,g,b in [pixels[3*(1440*y+x):3*(1440*y+x)+3]]
                  if r>220 and abs(g-100)<26 and abs(b-93)<26]
        assert len(points)>32, "Missing settings title bar"
        x, y = (round(sum(axis)/len(axis)) for axis in zip(*points))
        click(x+515, y+233)
        return x, y, shot(name+"-account")

    try:
        check("default", "empty")
        original = run(r"""
            cd "$1"
            printf %s "$2" | base64 -d >MAPLE.png
            printf %s "$3" | base64 -d >RIVER.png
            sha256sum *.png
        """, root, images["picture"](red), images["picture"](green))
        run(r"""
            gdbus call --session --timeout 4 --dest org.freedesktop.FileManager1 \
              --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowFolders \
              "['file://$1']" "''"
        """, root)
        time.sleep(.8)
        select("01-selected", True)
        click(*approval("02-allow"))
        for _ in range(32):
            pixels = frame()
            if all(images["matches"](pixels, 404, 358, 108, 242, c)>200 for c in (red, green)):
                break
            time.sleep(.25)
        else:
            raise RuntimeError("Missing selected thumbnails in the review")
        click(*button((870, 599, 1060, 669)))
        click(602, 322)
        paste("Orbit")
        check("default", "empty")
        click(*button((865, 660, 1060, 720)))
        capture("03-saved", 1.5)
        saved = check("default", "created")
        chord("ctrl", "w")
        time.sleep(.6)

        x, y, pixels = account("04")
        # Locate the filled switch below the idle buttons on this light desktop.
        points = [(i,j) for i in range(460,550) for j in range(355,437)
                  if all(abs(pixels[((y+j)*1440+x+i)*3+k]-c)<22 for k,c in enumerate((76,88,140)))]
        assert len(points)>550, "Missing enabled planning control"
        dx, dy = (round(sum(axis)/len(axis)) for axis in zip(*points))
        print("Account preference offset", dx, dy, flush=True)
        click(x+dx, y+dy)
        shot("05-off")
        assert check("off", "created") == saved
        chord("ctrl", "w")
        time.sleep(.7)
        blocked("06")
        print("PASS default on, saved checklist, preference off, no assistant or file task, receipt visible", flush=True)

        chord("ctrl", "w")
        time.sleep(.6)
        login_again()
        blocked("07")
        click(995, 464)  # Open the exact receipt's checklist.
        capture("08-original")
        assert check("off", "created", opened=True) == saved
        chord("ctrl", "w")
        time.sleep(.7)
        chord("ctrl", "shift", "j")
        capture("09-receipt")
        verify_text("408,437 196x32", "Orbit", psm=7)
        click(908, 464)
        capture("10-archived", 1.5)
        assert check("off", "undone") == saved
        print("PASS fresh login retains off, original checklist view and manual undo", flush=True)

        chord("ctrl", "w")
        time.sleep(.6)
        x, y, _ = account("11")
        click(x+dx, y+dy)
        shot("12-enabled")
        assert check("on", "undone") == saved
        chord("ctrl", "w")
        time.sleep(.7)
        select("13-files", True)
        approval("14-new-review")
        chord("ctrl", "w")
        time.sleep(.6)
        assert check("on", "undone") == saved
        assert run('cd "$1"; sha256sum *.png', root) == original
        print("PASS re-enabled, fresh approval required, cancellation leaves sources and archived receipt intact", flush=True)
    finally:
        run('cd "$1"; rm -f -- MAPLE.png RIVER.png; rmdir -- "$1"', root)
