"""Unmounted USB tests with dosfstools and mtools. Multi also needs exfatprogs."""
import argparse
from contextlib import contextmanager
import os
import re
import stat
import struct
import subprocess


SIZE = 32 * 1024 * 1024
LABEL = "TANDEM_USB"
DRIVES = (("A", "5441-0001", "train to the coast"), ("B", "5441-0002", "bus to the mountains"))
README_A = b"Tandem USB fixture A\r\n"
START = 1024 * 1024
PARTITIONS = ((0x0E, START, SIZE), (0x07, START + SIZE, 2 * SIZE))


@contextmanager
def image_file(directory, name, size, verify):
    # Inspect existing entries without opening devices. Format only newly
    # created regular files, using the pinned descriptor for every tool.
    flags = os.O_PATH if verify else os.O_CREAT | os.O_EXCL | os.O_RDWR
    fd = os.open(name, flags | os.O_NOFOLLOW, 0o600, dir_fd=directory)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1
                or (verify and info.st_size != size)):
            raise ValueError(f"Unexpected test file {name}")
        if verify:
            with open(f"/proc/self/fd/{fd}", "rb", buffering=0) as src:
                yield src.fileno()
        else:
            os.ftruncate(fd, size)
            yield fd
    finally:
        os.close(fd)


def run(fd, *args, data=b""):
    env = {"PATH": os.environ["PATH"], "LC_ALL": "C", "HOME": "/nonexistent", "MTOOLSRC": "/dev/null"}
    return subprocess.run(args, env=env, input=data, stdout=subprocess.PIPE,
                          pass_fds=(fd,), check=True, timeout=15).stdout


def fat16(fd, label, uuid, files, verify, offset=0):
    image = f"/proc/self/fd/{fd}"
    if not verify:
        run(fd, "mkfs.fat", "--invariant", "-F", "16", "-n", label, "-h", str(offset // 512),
            "-i", uuid.replace("-", ""), image)
        for filename, content in files.items():
            run(fd, "mcopy", "-i", image, "-", "::" + filename, data=content)
    run(fd, "fsck.fat", "-n", image)
    listing = run(fd, "mdir", "-i", image, "::").decode("ascii", "replace").splitlines()
    if (f" Volume in drive : is {label}" not in (line.rstrip() for line in listing)
            or f" Volume Serial Number is {uuid}" not in listing):
        raise ValueError(f"Expected {label} {uuid}")
    for filename, content in files.items():
        if run(fd, "mtype", "-i", image, "::" + filename) != content:
            raise ValueError(f"Unexpected contents of {label}/{filename}")


def drive(directory, letter, uuid, route, verify):
    name = letter.lower() + ".raw"
    files = {"README.TXT": README_A if letter == "A" else b"Tandem USB fixture B\r\n",
             "TRIP.TXT": f"Trip {letter} - {route}\r\n".encode("ascii")}
    with image_file(directory, name, SIZE, verify) as fd:
        fat16(fd, LABEL, uuid, files, verify)
    print(f"PASS {name} {LABEL} {uuid} README.TXT TRIP.TXT")


def mbr():
    sector = bytearray(512)
    struct.pack_into("<I", sector, 440, 0x54444D31)
    chs = b"\xfe\xff\xff"  # Use LBA addresses.
    for i, (kind, start, size) in enumerate(PARTITIONS):
        struct.pack_into("<B3sB3sII", sector, 446 + 16 * i, 0, chs, kind, chs, start // 512, size // 512)
    sector[510:] = b"\x55\xaa"
    return sector


def transfer(src, dest, size):
    while size:
        sent = os.sendfile(dest, src, None, size)
        if not sent:
            raise ValueError("Incomplete partition")
        size -= sent


def multi(directory, verify):
    with image_file(directory, "multi.raw", START + 3 * SIZE, verify) as disk:
        if not verify:
            os.pwrite(disk, mbr(), 0)
        if os.pread(disk, 512, 0) != mbr():
            raise ValueError("Unexpected MBR partition table")
        # Tools see only one isolated partition at a time, never the disk.
        for kind, start, size in PARTITIONS:
            os.lseek(disk, start, os.SEEK_SET)
            with os.fdopen(os.memfd_create("usb-partition"), "w+b", buffering=0) as part:
                fd = part.fileno()
                if verify:
                    transfer(disk, fd, size)
                else:
                    part.truncate(size)
                if kind == 0x0E:
                    fat16(fd, "TD_FIRST", "5441-0011", {"README.TXT": README_A}, verify, start)
                else:
                    image = f"/proc/self/fd/{fd}"
                    if not verify:
                        run(fd, "mkfs.exfat", "-L", "TD_SECOND", image)
                    run(fd, "fsck.exfat", "-n", image)
                    if not run(fd, "exfatlabel", image).rstrip().endswith(b"label: TD_SECOND"):
                        raise ValueError("Expected exFAT TD_SECOND")
                if not verify:
                    part.seek(0)
                    transfer(fd, disk, size)
    print("PASS multi.raw MBR, TD_FIRST 5441-0011 README.TXT, TD_SECOND exFAT")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("directory", help="Private directory from mktemp -d /tmp/tandem-qa-usb-XXXXXXXX")
    cli.add_argument("mode", nargs="?", choices=["verify", "multi", "multi-verify"],
                     help="Use multi for one two-partition image. Verify modes never write the image.")
    args = cli.parse_args()
    if os.geteuid() == 0 or not re.fullmatch(r"/tmp/tandem-qa-usb-[A-Za-z0-9]{8}", args.directory):
        cli.error("Use an unprivileged account and a private /tmp/tandem-qa-usb-XXXXXXXX directory")
    try:
        directory = os.open(args.directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            info = os.fstat(directory)
            if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
                cli.error("Expected a caller-owned directory with mode 0700")
            if args.mode in ("multi", "multi-verify"):
                multi(directory, args.mode == "multi-verify")
                return
            if not args.mode and {"a.raw", "b.raw"}.intersection(os.listdir(directory)):
                cli.error("Test images already exist")
            for letter, uuid, route in DRIVES:
                drive(directory, letter, uuid, route, args.mode == "verify")
        finally:
            os.close(directory)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        cli.error(str(exc))


if __name__ == "__main__":
    main()
