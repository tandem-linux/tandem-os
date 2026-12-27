"""Drive live notification actions in lab-lock.sh's disposable 1440x900 guest."""
import base64
from pathlib import Path
import re
import time


def exercise(vm, frame, save, click, chord):
    if vm.get("action") != "qa-lock-only" or not re.fullmatch(
            r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(vm.get("state"))):
        raise RuntimeError("Expected the private lab-lock overlay")
    client = Path(__file__).resolve().parents[2] / "tandem-os/apps/desktop/tests/notify-action.py"
    payload = base64.b64encode(client.read_bytes()).decode("ascii")

    def run(program, *args):
        rc, out, err = vm["execute"](["/bin/bash", "-euc", program, "--", *args])
        if rc:
            raise RuntimeError(f"Guest notification check failed ({rc}): {err.decode(errors='replace')[-400:]}")
        return out.decode().strip()

    directory = run(r"""
        test "$(id -un)" = tandem
        test "$(ls /sys/class/net)" = lo
        test "$XDG_RUNTIME_DIR" = "/run/user/$(id -u)"
        test -S "$XDG_RUNTIME_DIR/bus"
        mktemp -d "$XDG_RUNTIME_DIR/tandem-qa-notices-XXXXXXXX"
    """)
    if not re.fullmatch(r"/run/user/[1-9][0-9]*/tandem-qa-notices-[A-Za-z0-9]{8}", directory):
        raise RuntimeError("Unexpected test directory")

    def wait_for(log, prefix, timeout=5):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            lines = run('cat -- "$1"', log).splitlines()
            if any(line.startswith(prefix) for line in lines):
                return lines
            if "Done" in lines:
                break
            time.sleep(.08)
        raise RuntimeError(f"Missing {prefix} in notification client output: {lines[-5:]}")

    def trial(name, point, key, *options):
        unit = Path(directory).name + "-" + name + ".service"
        log = directory + "/events"
        before = frame()
        try:
            # A transient user unit owns just this sender. No polling by
            # process name and no credentials, session files or user logs.
            run(r"""
                cd "$1"
                : >events
                systemd-run --user --quiet --collect --unit="$2" --service-type=exec --expand-environment=no \
                    -p RuntimeMaxSec=35 --setenv="DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" \
                    /bin/bash -euc 'cd "$1"; shift
                        exec >events 2>&1
                        /usr/bin/python3 -IB notify-action.py --demo "$@"
                        echo Done' -- "$1" "${@:3}"
            """, directory, unit, *options)
            lines = wait_for(log, "Ready ")
            match = re.fullmatch(r"Ready ([1-9][0-9]*)", lines[0])
            if not match:
                raise RuntimeError("Invalid sender response")
            number = match[1]
            expected = ["Ready " + number]
            if "--replace" in options:
                expected.append("Replaced " + number)
                wait_for(log, "Replaced ")
            # Wait for the banner's scale animation and display transport.
            # Never click when the notification area did not visibly change.
            time.sleep(.36)
            deadline = time.monotonic() + 2
            while True:
                pixels = frame()
                if len(pixels) != 1440 * 900 * 3:
                    raise RuntimeError("Expected a 1440x900 RGB display")
                points = (3 * (1440*y + x) for y in range(57, 150, 3) for x in range(1100, 1410, 3))
                if sum(abs(pixels[i+1] - before[i+1]) > 18 for i in points) > 150:
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError("No visible notification banner")
                time.sleep(.08)
            save("notices-" + name, pixels)
            if point:
                click(*point)
                expected.append(f"ActionInvoked {number} {key}")
            expected.extend([f"NotificationClosed {number} {2 if point else 1}", "Done"])
            actual = wait_for(log, "Done")
            if actual != expected:
                raise RuntimeError(f"Unexpected notification events: {actual}")
            print("PASS", name, *actual[:-1], sep=" | ", flush=True)
        finally:
            run(r"""
                if systemctl --user is-active --quiet "$1"; then systemctl --user stop "$1"; fi
            """, unit)

    try:
        run('cd "$1"; printf %s "$2" | base64 -d >notify-action.py', directory, payload)
        trial("01-button", (1178, 135), "open")
        trial("02-default", (1230, 82), "default")
        # The old right-hand action was "later". Only the new key is valid.
        trial("03-replaced", (1335, 135), "detail", "--replace", "1100")
        trial("04-expiring", None, None, "--expire", "1800")
        time.sleep(.35)
        save("notices-05-expired", frame())
    finally:
        run('rm -f -- "$1/notify-action.py" "$1/events"; rmdir -- "$1"', directory)
