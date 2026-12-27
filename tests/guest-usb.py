"""Exercise the File Manager against generated USB disks in lab-lock."""
import os
from pathlib import Path
import re
import subprocess
import sys
import time


def exercise(control, guest, frame, save, click, chord, type_keys):
    def check(condition, message):
        if not condition:
            raise RuntimeError(message)

    def wait(condition, message, timeout=10):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            value = condition()
            if value:
                return value
            time.sleep(.25)
        raise RuntimeError(message)

    def capture(name):
        return save("usb-" + name, frame())

    def sidebar_changed(before):
        now = frame()
        # Ignore the clock, mouse position, toasts and main file listing.
        box = (slice((1440*y+195)*3, (1440*y+370)*3, 3) for y in range(314, 455))
        return sum(abs(a-b) > 36 for row in box for a,b in zip(before[row], now[row])) > 350

    def enabled(pixels):
        # Solid blue confirmation button. The replacement warning disables it.
        return sum(pixels[i+2]-pixels[i]>90 for y in range(504,529)
                   for i in range((1440*y+868)*3, (1440*y+911)*3, 3))>320

    def mountpoint(device=None):
        return guest('findmnt -nr -S "$1" -o TARGET', device or dev, optional=True)

    def plug(letter, mib):
        image = directory / (letter + ".raw")
        check(image.is_file() and image.resolve() == image and image.stat().st_size == mib*1024**2,
              "Expected a temporary USB test image")
        control("blockdev-add", **{"node-name":"test-"+letter, "driver":"raw",
                "file":{"driver":"file", "filename":str(image)}})
        control("device_add", driver="usb-storage", id="stick-"+letter, drive="test-"+letter,
                removable=True, serial="TANDEM-LAB")

    def attach(letter):
        check(not guest("ls -d /dev/disk/by-uuid/5441-000? 2>/dev/null", optional=True),
              "A test UUID already exists")
        plug(letter, 32)
        uuid = "5441-0001" if letter == "a" else "5441-0002"
        found = wait(lambda: guest('readlink -e "/dev/disk/by-uuid/$1"', uuid, optional=True),
                     "No USB partition in guest")
        check(re.fullmatch("/dev/sd[a-z]", found), "Unexpected test device name")
        guest(r"""
            test "$(lsblk -dnro TRAN "$1")" = usb
            test "$(lsblk -dnro LABEL "$1")" = TANDEM_USB
            test "$(lsblk -dnro FSTYPE "$1")" = vfat
            test "$(lsblk -dnro UUID "$1")" = "$2"
            test -z "$(lsblk -dnro MOUNTPOINT "$1")"
            udisksctl info -b "$1" | grep -q org.freedesktop.UDisks2.Filesystem
        """, found, uuid)
        print("USB attached", found, uuid, flush=True)
        return found

    def detach(letter, disk):
        check(guest('lsblk -nr -o MOUNTPOINT "$1"', disk) == "",
              "Will not unplug a mounted test volume")
        control("device_del", id="stick-"+letter)
        wait(lambda: not guest('test -b "$1" && echo present', disk, optional=True),
             "USB device remained present after unplug")
        control("blockdev-del", **{"node-name":"test-"+letter})

    def attach_multi():
        def by_label(label):
            return guest('readlink -e "/dev/disk/by-label/$1"', label, optional=True)
        check(not by_label("TD_FIRST") and not by_label("TD_SECOND"), "Label already in use")
        plug("multi", 97)
        first = wait(lambda: by_label("TD_FIRST"), "Missing FAT partition")
        second = wait(lambda: by_label("TD_SECOND"), "Missing exFAT partition")
        disk = first[:-1]
        check(re.fullmatch("/dev/sd[a-z]1", first) and second == disk+"2",
              "Expected two partitions on the same USB disk")
        guest(r"""
            test "$(lsblk -dnro TRAN "$1")" = usb
            test "$(lsblk -dnro FSTYPE "$2")" = vfat
            test "$(lsblk -dnro UUID "$2")" = 5441-0011
            test "$(lsblk -dnro FSTYPE "$3")" = exfat
            for part in "$2" "$3"; do
                test -z "$(lsblk -dnro MOUNTPOINT "$part")"
                udisksctl info -b "$part" | grep -q org.freedesktop.UDisks2.Filesystem
            done
        """, disk, first, second)
        time.sleep(1)
        return disk, first, second

    def confirm_partition(device, row, name, unmount=False):
        before = mountpoint(device)
        check(bool(before) == unmount, "Unexpected initial mount state for " + name)
        click(354 if unmount else 250, row)
        check(enabled(capture(name)), "No confirmation for " + name)
        check(before == mountpoint(device), "Mount changed before confirmation")
        click(890, 513)
        if unmount:
            wait(lambda: not mountpoint(device), "Partition did not unmount for " + name)
        else:
            target = wait(lambda: mountpoint(device), "Partition did not mount for " + name)
            check(target.startswith(("/media/", "/run/media/")), "Unexpected mount point")
            guest('runuser -u tandem -- test -w "$1"', target)
            return target

    def multi_partition():
        subprocess.run([*fixture, "multi"], check=True)
        disk, first, second = attach_multi()
        capture("10-partitions")
        source = confirm_partition(first, 354, "11-fat")
        check(not mountpoint(second), "Second partition mounted implicitly")
        guest('runuser -u tandem -- grep -q "Tandem USB fixture A" "$1/README.TXT"', source)
        click(497, 263)
        chord("ctrl", "c")
        time.sleep(.4)
        dest = confirm_partition(second, 390, "12-exfat")
        check(source == mountpoint(first) and source != dest, "FAT partition changed")
        guest(r"""
            test "$(findmnt -nr -T "$1" -o FSTYPE)" = exfat
            test ! -e "$1/README.TXT"
        """, dest)
        time.sleep(.5)
        chord("ctrl", "v")
        wait(lambda: guest('runuser -u tandem -- cmp "$1/README.TXT" "$2/README.TXT" && echo ok',
                           source, dest, optional=True), "Cross-partition copy failed")
        capture("13-copied")
        confirm_partition(first, 354, "14-release-fat", unmount=True)
        check(mountpoint(second) == dest, "Unmounting FAT also removed exFAT")
        chord("ctrl", "shift", "n")
        time.sleep(.45)
        type_keys("exfattest")
        chord("ret")
        wait(lambda: guest('test -d "$1/exfattest" && echo ok', dest, optional=True),
             "exFAT was not writable after releasing FAT")
        capture("15-independent")
        confirm_partition(second, 390, "16-release-exfat", unmount=True)
        detach("multi", disk)
        print("PASS copied FAT16 to exFAT, released FAT16 and wrote to exFAT", flush=True)
        time.sleep(1)
        disk, first, second = attach_multi()
        dest = confirm_partition(second, 390, "17-remount")
        check(not mountpoint(first), "FAT mounted when opening exFAT alone")
        guest(r"""
            printf 'Tandem USB fixture A\r\n' | runuser -u tandem -- cmp - "$1/README.TXT"
            runuser -u tandem -- test -d "$1/exfattest"
        """, dest)
        capture("18-persisted")
        confirm_partition(second, 390, "19-release", unmount=True)
        detach("multi", disk)
        subprocess.run([*fixture, "multi-verify"], check=True)
        print("PASS exFAT file and folder survived unplug and reinsert", flush=True)

    guest("systemctl is-active --quiet udisks2.service; test -x /usr/bin/udisksctl")
    directory = Path(subprocess.check_output(
        ["mktemp", "-d", "/tmp/tandem-qa-usb-XXXXXXXX"], text=True).strip())
    fixture = [sys.executable, "-IB", "tests/usb-fixture.py", str(directory)]
    try:
        subprocess.run(fixture, check=True)
        click(490, 828)
        time.sleep(.5)
        empty = capture("00-files")
        dev = attach("a")
        wait(lambda: sidebar_changed(empty), "USB hotplug did not refresh the sidebar")
        capture("01-inserted")
        click(250, 354)
        check(enabled(capture("02-confirm")), "No active mount prompt")
        check(not mountpoint(), "A mounted before confirmation")
        detach("a", dev)
        first = dev
        dev = attach("b")
        check(first == dev, "Test needs a reused device path")
        time.sleep(1.5)
        check(not enabled(capture("03-replaced")), "Replacement prompt still active")
        click(890, 513)
        check(not mountpoint(), "The old confirmation mounted a replacement device")
        chord("esc")
        time.sleep(.5)
        print("PASS same device path and label with different UUID rejected", flush=True)
        click(250, 354)
        check(enabled(capture("04-confirm-new")), "No prompt for replacement device")
        click(890, 513)
        path = wait(mountpoint, "File Manager did not mount the replacement volume")
        check(path.startswith(("/media/", "/run/media/")), "Unexpected UDisks mount point")
        guest(r"""
            test "$(findmnt -nr -T "$1" -o FSTYPE)" = vfat
            runuser -u tandem -- grep -q "Tandem USB fixture B" "$1/README.TXT"
            runuser -u tandem -- test -w "$1"
        """, path)
        time.sleep(.5)
        capture("05-mounted")
        chord("ctrl", "shift", "n")
        time.sleep(.45)
        type_keys("usbtest")
        chord("ret")
        wait(lambda: guest('test -d "$1/usbtest" && echo present', path, optional=True),
             "The new folder did not reach the FAT volume")
        capture("06-written")
        # Keep the directory open in another unprivileged guest process.
        guest(r"""
            systemd-run --quiet --collect --unit=tandem-qa-hold-usb --uid=tandem \
                --working-directory="$1/usbtest" --property=Type=exec /usr/bin/sleep 40
            pid=$(systemctl show -p MainPID --value tandem-qa-hold-usb.service)
            test "$(readlink "/proc/$pid/cwd")" = "$1/usbtest"
        """, path)
        click(354, 354)
        check(enabled(capture("07-eject")), "No unmount prompt")
        check(mountpoint()==path, "Unmount occurred before confirmation")
        click(890, 513)
        time.sleep(.35)
        capture("07-busy")
        check(mountpoint()==path, "Busy filesystem was unexpectedly unmounted")
        guest("systemctl stop tandem-qa-hold-usb.service")
        print("PASS busy filesystem remained mounted", flush=True)
        click(354, 354)
        check(enabled(capture("07-retry")), "Cannot retry after busy volume")
        click(890, 513)
        wait(lambda: not mountpoint(), "Volume did not unmount")
        time.sleep(.6)
        capture("08-unmounted")
        detach("b", dev)
        time.sleep(1)
        capture("09-removed")
        subprocess.run([*fixture, "verify"], check=True)
        subprocess.run(["mdir", "-i", str(directory/"b.raw"), "::/usbtest/"],
                       stdout=subprocess.DEVNULL, check=True)
        print("PASS mounted, browsed, wrote and unmounted the FAT volume through the UI", flush=True)
        if os.environ.get("TANDEM_QA_USB") == "multi":
            multi_partition()
        chord("ctrl", "w")
        time.sleep(1)
    finally:
        for name in ("a.raw", "b.raw", "multi.raw"):
            (directory/name).unlink(missing_ok=True)
        directory.rmdir()
