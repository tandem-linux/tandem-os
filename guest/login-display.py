"""Serve the dedicated local KVM console while its viewer is attached.

Only this broker owns the port. Start the existing screen copier as the
active greeter or desktop user. Its Wayland connection ends on logout.
Neither account needs to open the other account's display or virtio port.
"""
import os
from pathlib import Path
import pwd
import select
import struct
import subprocess
import time

PORT = "/dev/virtio-ports/org.tandem.login.0"
HEADER = struct.Struct("<5I")


def active_display():
    def query(*args):
        return subprocess.check_output(
            ["/usr/bin/loginctl", *args], text=True, timeout=3,
            stderr=subprocess.DEVNULL).strip()

    try:
        session = query("show-seat", "seat0", "-p", "ActiveSession", "--value")
        if not session or not session.isalnum():
            return
        props = dict(line.split("=", 1) for line in query(
            "show-session", session, "-p", "Name", "-p", "Class", "-p", "Active",
            "-p", "Type", "-p", "Seat", "-p", "Remote").splitlines())
        account = props["Name"]
        if ((account, props["Class"]) not in (("sddm", "greeter"), ("tandem", "user"))
                or props["Active"] != "yes" or props["Remote"] != "no"
                or props["Type"] != "wayland" or props["Seat"] != "seat0"):
            return
        user = pwd.getpwnam(account)
        runtime = Path("/run/user") / str(user.pw_uid)
        if user.pw_uid == 0 or runtime.stat().st_uid != user.pw_uid:
            return
        for path in sorted(runtime.glob("wayland-*")):
            if (path.name[8:].isdigit() and not path.is_symlink()
                    and path.is_socket() and path.stat().st_uid == user.pw_uid):
                return user, runtime, path
    except (KeyError, OSError, subprocess.SubprocessError):
        return


def read_exact(stream, size):
    # poll() sees the kernel pipe only. Buffered read-ahead could otherwise
    # hold the last small update until the next mouse or keyboard event.
    data = bytearray()
    while len(data) < size:
        block = stream.read(size - len(data))
        if not block:
            return None
        data.extend(block)
    return data


def wake_generation():
    try:
        return Path("/run/tandem-vm/awake").stat().st_mtime_ns
    except FileNotFoundError:
        return None


def forward(port, poller, user, runtime, path):
    generation = wake_generation()
    env = dict(XDG_RUNTIME_DIR=str(runtime), WAYLAND_DISPLAY=path.name,
               HOME=user.pw_dir, PATH="/usr/bin:/bin", LANG="C.UTF-8")
    with subprocess.Popen(["/usr/local/bin/tandem-display"], env=env, user=user.pw_uid,
                          group=user.pw_gid, extra_groups=[], stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, bufsize=0) as child:
        print("Attached", user.pw_name, path.name, flush=True)
        poller.register(child.stdout, select.POLLIN)
        try:
            while True:
                # Finish any in-flight JPEG before resetting the stream.
                # A new copier guarantees a complete locked frame on wake.
                if generation != wake_generation():
                    return True
                for fd, _ in poller.poll(350):
                    if fd == port.fileno():
                        return False
                    head = read_exact(child.stdout, HEADER.size)
                    if not head:
                        return True
                    size, width, height, x, y = HEADER.unpack(head)
                    if not (0 < size <= 32 << 20 and x < width <= 4096 and y < height <= 4096):
                        return True
                    patch = read_exact(child.stdout, size)
                    if not patch:
                        return True
                    port.write(head)
                    port.write(patch)
                    port.flush()
        finally:
            poller.unregister(child.stdout)
            if child.poll() is None:
                child.terminate()


def main():
    with os.fdopen(os.open(PORT, os.O_WRONLY | os.O_NOCTTY), "wb") as port:
        poller = select.poll()
        poller.register(port, 0)  # HUP and ERR even while the screen is idle.
        while not poller.poll(0):
            display = active_display()
            if display:
                if not forward(port, poller, *display):
                    break
                # Clear the previous user's last frame before the next login.
                port.write(HEADER.pack(0, 1440, 900, 0, 0))
                port.flush()
            time.sleep(.25)


if __name__ == "__main__":
    main()
