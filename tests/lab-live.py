#!/usr/bin/env python3
"""Single-use, diskless CD test. Creates its own QEMU and never attaches to a VM."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import socket
import string
import struct
import subprocess
import tempfile
import time
import zlib


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def png(frame):
    w, h, pixels = frame
    def chunk(kind, value):
        return (struct.pack(">I", len(value)) + kind + value +
                struct.pack(">I", zlib.crc32(kind + value)))
    rows = b"".join(b"\0" + pixels[i:i + 3*w] for i in range(0, len(pixels), 3*w))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(rows, 3)) + chunk(b"IEND", b""))


def setup_text(frame):
    # TTY1 can use different fonts and resolutions on BIOS / OVMF. Only OCR
    # the header and password prompts. Never echo OCR data or save input.
    w, h, pixels = frame
    width, height = min(w, 680), min(h, 220)
    buf = bytearray()
    # The Linux 8x16 font needs a left margin and larger glyphs for OCR.
    for row in range(height):
        line = pixels[3*w*row:3*w*row + 3*width:3].translate(INVERT)
        padded = b"\xff"*36 + b"".join(GLYPH[b] for b in line) + b"\xff"*36
        buf.extend(padded*3)
    raw = f"P5\n{(width+24)*3} {height*3}\n255\n".encode() + buf
    text = subprocess.run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "6"],
                          input=raw, capture_output=True, check=True, timeout=8,
                          env={**os.environ, "OMP_THREAD_LIMIT": "1"}).stdout
    return re.sub(rb"[^a-z]+", b"", text.lower())


INVERT = bytes(reversed(range(256)))
GLYPH = tuple(bytes([value])*3 for value in range(256))


def matches(frame, state):
    w, h, pixels = frame
    if state in ("password", "confirm"):
        if not pixels or sum(pixels[::501]) > len(pixels[::501])*60:
            return False
        words = setup_text(frame)
        return (b"tandemlive" in words and re.search(rb"ne[wu]pass[wu]ord$", words) is not None and
                ((b"retype" in words) == (state == "confirm")))
    if (w, h) != (1440, 900):
        return False

    # Same independent anchors as the SDDM and lock suite. Do not send the
    # generated input until the intended empty field has actually appeared.
    def region(dx, dy, width, height):
        for y in range(786 + dy, 786 + dy + height):
            i = (w*y + 720 + dx)*3
            for j in range(i, i + width*3, 3):
                yield pixels[j], pixels[j+1], pixels[j+2]

    def white(*rect):
        return sum(min(rgb) > 210 for rgb in region(*rect))

    if state == "greeter":
        return (sum(min(c) > 180 for c in region(-94, -14, 93, 28)) > 85 and
                white(-78, -70, 156, 35) > 250 and white(-90, 32, 180, 29) > 120 and
                white(10, -14, 72, 28) < 35)
    if state == "lock":
        return (white(-94, -10, 4, 20) >= 14 and white(-87, -13, 78, 26) > 48 and
                white(0, -13, 90, 26) < 25 and white(-90, 32, 180, 29) > 70)
    require(state in ("desktop", "unlocked"), "Unknown visual check")
    return (sum(r > 185 and r-g > 45 and b < 155 for r, g, b in region(-336, 20, 48, 46)) > 200 and
            any(sum(b > 165 and b-r > 55 for r, g, b in region(x, 20, 48, 46)) > 200
                for x in (-253, -210)))


def exercise(proc, state, out, iso):
    started = time.monotonic()
    sock = state / "qmp"
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(10)
        while True:
            require(proc.poll() is None and time.monotonic() - started < 15, "No private QMP socket")
            try:
                client.connect(str(sock))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(.1)
        with client.makefile("rb") as peer:
            require("QMP" in json.loads(peer.readline()), "No QMP greeting")

            def call(command, **kw):
                client.sendall(json.dumps({"execute": command, "arguments": kw}).encode() + b"\n")
                while True:
                    line = peer.readline()
                    require(line, "Private QMP closed")
                    msg = json.loads(line)
                    if "event" not in msg:
                        require("return" in msg, "QMP failed: " + command)
                        return msg["return"]

            def chord(*keys):
                def event(code, down):
                    return {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": code}}}
                call("input-send-event", events=[event(k, True) for k in keys] +
                     [event(k, False) for k in reversed(keys)])

            def enter():
                for letter in fixture:
                    chord(letter)
                    time.sleep(.065)
                chord("ret")

            def wait(name, seconds):
                until = time.monotonic() + seconds
                path = state / "view.ppm"
                while time.monotonic() < until:
                    time.sleep(.45)
                    call("screendump", filename=str(path), format="ppm")
                    raw = path.read_bytes()
                    path.unlink()
                    header = re.match(rb"P6\s+(\d+)\s+(\d+)\s+255\s", raw)
                    require(header, "Expected a PPM frame")
                    w, h = map(int, header.groups())
                    frame = w, h, raw[header.end():]
                    require(len(frame[2]) == w*h*3, "Truncated frame")
                    if matches(frame, name):
                        if name != "confirm":
                            (out / (name + ".png")).write_bytes(png(frame))
                        print(f"{name} +{time.monotonic()-started:.1f}s", flush=True)
                        return
                if name == "password":
                    (out / "boot-failure.png").write_bytes(png(frame))
                raise TimeoutError("Did not reach " + name)

            call("qmp_capabilities")
            require(call("query-kvm")["enabled"], "Expected hardware acceleration")
            blocks = [d for d in call("query-block") if d.get("inserted")]
            require(sum(d["removable"] and d["inserted"]["ro"] and
                        d["inserted"]["file"] == str(iso) for d in blocks) == 1, "Missing read-only CD")
            wait("password", 125)
            fixture = "".join(secrets.choice(string.ascii_lowercase) for _ in range(16))
            enter()
            wait("confirm", 15)
            enter()
            wait("greeter", 60)
            enter()
            wait("desktop", 65)
            time.sleep(1)
            chord("ctrl", "alt", "l")
            wait("lock", 15)
            enter()
            wait("unlocked", 25)
            call("system_powerdown")
    require(proc.wait(timeout=50) == 0, "Abnormal shutdown")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("firmware", choices=("bios", "uefi"))
    parser.add_argument("iso", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("work", type=Path, help="private, existing writable Linux directory")
    parser.add_argument("out", type=Path, help="new directory for screenshots and QEMU diagnostics")
    parser.add_argument("--ovmf", type=Path, default=Path("/usr/share/OVMF"))
    args = parser.parse_args()
    require(os.geteuid() != 0, "Run QEMU as an unprivileged test user")
    iso = args.iso.resolve(strict=True)
    base = args.work.resolve(strict=True)
    require(base.is_dir() and base.stat().st_uid == os.geteuid() and not base.stat().st_mode & 0o077,
            "Use a private mode 0700 work directory")
    require(iso.is_file() and iso.suffix == ".iso" and args.sha256 == digest(iso), "Incorrect ISO or SHA256")
    require("," not in str(iso) + str(base), "Commas in QEMU paths are not supported")
    os.umask(0o077)
    out = args.out.resolve()
    out.mkdir()
    with tempfile.TemporaryDirectory(dir=base, prefix="live-") as folder:
        state = Path(folder)
        require(len(os.fsencode(state / "qmp")) < 107, "Use a shorter private path")
        cmd = ["qemu-system-x86_64", "-no-user-config", "-nodefaults", "-machine", "q35,accel=kvm",
               "-cpu", "host", "-m", "3072", "-smp", "2", "-no-reboot", "-nic", "none",
               "-display", "none", "-vga", "none", "-device", "virtio-vga,xres=1440,yres=900",
               "-device", "virtio-rng-pci", "-drive", f"file={iso},media=cdrom,readonly=on,format=raw",
               "-boot", "order=d", "-qmp", f"unix:{state}/qmp,server=on,wait=off"]
        if args.firmware == "uefi":
            firmware = args.ovmf.resolve(strict=True)
            require("," not in str(firmware), "Invalid OVMF directory")
            shutil.copyfile(firmware / "OVMF_VARS_4M.fd", state / "vars.fd")
            cmd += ["-drive", f"if=pflash,unit=0,readonly=on,format=raw,file={firmware}/OVMF_CODE_4M.fd",
                    "-drive", f"if=pflash,unit=1,format=raw,file={state}/vars.fd"]
        env = {"HOME": folder, "TMPDIR": folder, "XDG_RUNTIME_DIR": folder,
               "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
        with (out / "qemu.log").open("xb") as log:
            proc = subprocess.Popen(cmd, cwd=state, env=env, stdin=subprocess.DEVNULL,
                                    stdout=log, stderr=subprocess.STDOUT)
            try:
                exercise(proc, state, out, iso)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
    require(digest(iso) == args.sha256, "ISO changed")
    print("PASS", args.firmware, "read-only CD, one-boot password, SDDM, desktop, lock, unlock, shutdown")


if __name__ == "__main__":
    main()
