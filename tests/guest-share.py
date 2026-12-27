"""Run after login on lab-lock's private, disconnected Debian overlay only."""
import io
import os
from pathlib import Path
import time


ARCHIVE = Path(os.environ["TANDEM_QA_SHARE"])
SMB = ARCHIVE.parent.name.startswith("tandem-qa-smb-")
URL = "smb://127.0.0.1/tandem" if SMB else "sftp://tdshare@127.0.0.1:22222/"
QA = "/run/tandem-qa-share"
ROOT = QA + "/runtime/share"
MOUNT = "/run/user/1000/gvfs/" + ("smb-share:server=127.0.0.1,share=tandem" if SMB else
                                  "sftp:host=127.0.0.1,port=22222,user=tdshare")


def exercise(vm, frame, save, send, click, chord, type_keys):
    def run(program, *args, root=False, optional=False):
        rc, out, err = vm["execute"](["/bin/bash", "-euc", program, "--", *args], user=not root)
        if rc:
            if optional:
                return ""
            raise RuntimeError(f"Share check failed ({rc}): {err.decode(errors='replace')[-900:]}")
        return out.decode().strip()

    def capture(name):
        return save("share-" + name, frame())

    def wait(condition, message, seconds=10):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if condition():
                return
            time.sleep(.25)
        raise RuntimeError(message)

    def upload(src, command):
        path, checksum = vm["upload_package"](src)
        run(r"""
            trap 'unlink "$1"' EXIT
            printf '%s  %s\n' "$2" "$1" | sha256sum -c -
            cd /run/tandem-qa-share
        """ + command, path, checksum, root=True)

    def more():
        # Scroll to the last two permanent sidebar entries.
        send([{"type":"abs", "data":{"axis":"x", "value":round(250*32767/1439)}},
              {"type":"abs", "data":{"axis":"y", "value":round(490*32767/899)}}])
        time.sleep(.2)
        for _ in range(8):
            send([{"type":"btn", "data":{"button":"wheel-down", "down":down}}
                  for down in (True, False)])
            time.sleep(.05)
        time.sleep(.6)

    def connect(label, location=False):
        if location:
            chord("ctrl", "l")
            time.sleep(.5)
            chord("ctrl", "a")
        else:
            more()
            capture(label + "-sidebar")
            click(255, 659)
        run('printf %s "$1" | wl-copy >/dev/null 2>&1', URL)
        chord("ctrl", "v")
        time.sleep(.5)
        capture(label + "-address")
        if SMB:
            click(575, 513)  # Explicit guest access to the anonymous test share.
        else:
            chord("ret")
        wait(lambda: run('test -f "$1/README.TXT" && echo yes', MOUNT, optional=True),
             "Share did not appear in GVFS", 16)
        print("GVFS", run(r"""
            test "$(id -un)" = tandem
            findmnt -nro FSTYPE -T "$1" | grep '^fuse\.gvfs'
            basename "$1"
            cmp "$1/README.TXT" "$2/README.TXT"
        """, MOUNT, ROOT), flush=True)
        time.sleep(1)
        capture(label + "-opened")

    def downloads():
        # Leave the file clipboard intact while navigating.
        chord("ctrl", "l")
        time.sleep(.4)
        chord("ctrl", "a")
        for char in "/home/tandem/Downloads":
            if char == "/":
                chord("slash")
            elif char == "D":
                chord("shift", "d")
            else:
                type_keys(char)
            time.sleep(.03)
        chord("ret")
        time.sleep(.8)

    def disconnected():
        return run('test ! -e "$1" && echo gone', MOUNT, optional=True)

    def at_home():
        # Four blue folders in the first row of the clean home directory.
        pixels = frame()
        for x in (497, 663, 829, 995):
            area = ((1440*y+j)*3 for y in range(225, 251) for j in range(x-22, x+22))
            if sum(pixels[i+2]-pixels[i] > 75 for i in area) < 450:
                return False
        return True

    run(r"""
        test -f /etc/tandem-vm-login.conf
        test "$(ls /sys/class/net)" = lo
        test ! -e "$1"
        test ! -e /home/tandem/Downloads/README.TXT
        test ! -e /usr/sbin/sshd && test ! -e /usr/sbin/smbd
        mkdir -m755 "$1"
        install -m600 /proc/sys/kernel/random/boot_id "$1/isolated-boot"
    """, QA, root=True)
    with ARCHIVE.open("rb") as server:
        upload(server, 'tar -xf "$1"')
    helper = Path("tests/guest-smb.sh" if SMB else "tests/guest-share.sh")
    with io.BytesIO(helper.read_bytes()) as script:
        upload(script, 'install -m755 "$1" guest-share.sh')
    command = 'bash /run/tandem-qa-share/guest-share.sh "$1"'
    print(run(command, "setup", root=True), flush=True)
    try:
        print(run(command, "check"), flush=True)
        click(490, 828)
        time.sleep(.5)
        if not at_home():
            raise RuntimeError("Expected a fresh home listing")
        connect("01")
        click(663, 263)
        chord("spc")
        time.sleep(.75)
        capture("02-preview")
        chord("esc")
        time.sleep(.4)
        chord("ctrl", "c")
        time.sleep(.45)
        downloads()
        capture("03-downloads")
        chord("ctrl", "v")
        wait(lambda: run('cmp Downloads/README.TXT "$1/README.TXT" && echo ok', ROOT, optional=True),
             "Failed to download the selected file")
        capture("04-downloaded")
        click(497, 263)
        chord("ctrl", "c")
        time.sleep(.4)
        more()
        click(248, 622)
        time.sleep(.4)
        click(497, 263)
        chord("ret")
        time.sleep(.8)
        capture("05-upload")
        chord("ctrl", "v")
        time.sleep(.9)
        capture("05-upload-progress")
        wait(lambda: run('cmp "$1/README.TXT" "$1/Upload/README.TXT" && echo ok', ROOT,
                         root=True, optional=True), "Failed to upload to the remote directory")
        capture("06-uploaded")
        run('printf "Local edit\\n" >>Downloads/README.TXT')
        chord("ctrl", "v")
        time.sleep(1.5)
        capture("07-conflict")
        run(r"""
            cmp "$1/README.TXT" "$1/Upload/README.TXT"
            test "$(ls -A "$1/Upload")" = README.TXT
            grep -q "Local edit" /home/tandem/Downloads/README.TXT
        """, ROOT, root=True)
        print("PASS GUI download and upload, existing remote file preserved", flush=True)
        more()
        click(354, 622)
        capture("08-confirm")
        if disconnected():
            raise RuntimeError("Unmounted before confirmation")
        click(890, 513)
        wait(disconnected, "GUI failed to unmount the share")
        wait(at_home, "Unmounting did not restore home")
        capture("09-unmounted")
        connect("10", location=True)
        run('gio mount -u -- "$1"', URL)
        wait(disconnected, "External unmount failed")
        wait(at_home, "External disconnect did not refresh the file manager")
        capture("11-disconnected")
        print("PASS GUI unmount, reconnect, automatic return home on external unmount", flush=True)
        chord("ctrl", "w")
        time.sleep(1)
    except Exception:
        print(run('ls -1 "$XDG_RUNTIME_DIR/gvfs" 2>/dev/null || :'), flush=True)
        raise
    finally:
        run(command, "stop", root=True)
