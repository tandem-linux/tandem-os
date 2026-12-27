"""Create or check two unmounted FAT16 test files using dosfstools and mtools."""
import argparse
import os
import re
import stat
import subprocess


SIZE = 32 * 1024 * 1024
LABEL = "TANDEM_USB"
DRIVES = (("A", "5441-0001", "train to the coast"), ("B", "5441-0002", "bus to the mountains"))


def drive(directory, letter, uuid, route, verify):
    name = letter.lower() + ".raw"
    files = {"README.TXT": f"Tandem USB fixture {letter}\r\n".encode("ascii"),
             "TRIP.TXT": f"Trip {letter} - {route}\r\n".encode("ascii")}
    # Inspect existing entries without opening devices. Format only newly
    # created regular files, using the pinned descriptor for every tool.
    flags = os.O_PATH if verify else os.O_CREAT | os.O_EXCL | os.O_RDWR
    fd = os.open(name, flags | os.O_NOFOLLOW, 0o600, dir_fd=directory)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1
                or (verify and info.st_size != SIZE)):
            raise ValueError(f"Unexpected test file {name}")
        image = f"/proc/self/fd/{fd}"

        def run(*args, data=b""):
            env = {"PATH": os.environ["PATH"], "LC_ALL": "C", "HOME": "/nonexistent", "MTOOLSRC": "/dev/null"}
            return subprocess.run(args, env=env, input=data, stdout=subprocess.PIPE,
                                  pass_fds=(fd,), check=True, timeout=15).stdout

        if not verify:
            os.ftruncate(fd, SIZE)
            run("mkfs.fat", "--invariant", "-F", "16", "-n", LABEL, "-i", uuid.replace("-", ""), image)
            for filename, content in files.items():
                run("mcopy", "-i", image, "-", "::" + filename, data=content)

        run("fsck.fat", "-n", image)
        listing = run("mdir", "-i", image, "::").decode("ascii").splitlines()
        if (f" Volume in drive : is {LABEL}" not in (line.rstrip() for line in listing)
                or f" Volume Serial Number is {uuid}" not in listing):
            raise ValueError(f"Wrong label or volume ID on {name}")
        for filename, content in files.items():
            if run("mtype", "-i", image, "::" + filename) != content:
                raise ValueError(f"Unexpected contents of {name}/{filename}")
        print(f"PASS {name} {LABEL} {uuid} README.TXT TRIP.TXT")
    finally:
        os.close(fd)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("directory", help="Private directory from mktemp -d /tmp/tandem-qa-usb-XXXXXXXX")
    cli.add_argument("mode", nargs="?", choices=["verify"], help="Check existing files without writing")
    args = cli.parse_args()
    if os.geteuid() == 0 or not re.fullmatch(r"/tmp/tandem-qa-usb-[A-Za-z0-9]{8}", args.directory):
        cli.error("Use an unprivileged account and a private /tmp/tandem-qa-usb-XXXXXXXX directory")
    try:
        directory = os.open(args.directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            info = os.fstat(directory)
            if info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
                cli.error("Expected a caller-owned directory with mode 0700")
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
