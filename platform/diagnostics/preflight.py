#!/usr/bin/python3 -IB
"""Read-only Debian 13 diagnostics. No titles, monitor identifiers or raw logs."""
import argparse
import json
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import time


def read(path):
    try:
        with path.open("r", encoding="ascii", errors="replace") as stream:
            return stream.read(32768)
    except OSError:
        return ""


def query(*command):
    # Commands are fixed in session(), never provided by the caller. No pager,
    # custom D-Bus address, user shell, systemctl mutations or device requests.
    try:
        result = subprocess.run(command, timeout=3, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"})
        if result.returncode == 0 and len(result.stdout) <= 2048:
            return result.stdout.decode("ascii", "replace").strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return ""


def power_stable(login):
    if login.get("preparing_for_sleep") is True or login.get("preparing_for_shutdown") is True:
        return False
    if login.get("preparing_for_sleep") is False and login.get("preparing_for_shutdown") is False:
        return True
    return None


def login_state():
    text = query("/usr/bin/loginctl", "--no-pager", "show-session", "self",
                 "-p", "Type", "-p", "Class", "-p", "Remote", "-p", "Active", "-p", "LockedHint")
    fields = dict(line.split("=", 1) for line in text.splitlines() if "=" in line)
    flag = {"yes": True, "no": False}
    # A local active Wayland session may belong to the display manager.
    # Only completed interactive user classes can contribute login evidence.
    kind = fields.get("Class")
    interactive = None
    if kind in ("user", "user-early", "user-light", "user-early-light"):
        interactive = True
    elif kind in ("greeter", "lock-screen", "user-incomplete", "background",
                  "background-light", "manager", "manager-early", "none"):
        interactive = False
    # busctl prints one typed value per requested property. Never coerce
    # strings ("false"), integers (0), or truncated pairs into a safe state.
    power = query("/usr/bin/busctl", "--system", "--auto-start=no", "--allow-interactive-authorization=no",
                  "--timeout=2s", "get-property", "org.freedesktop.login1", "/org/freedesktop/login1",
                  "org.freedesktop.login1.Manager", "PreparingForSleep", "PreparingForShutdown").splitlines()
    typed = {"b true": True, "b false": False}
    login = {
        "wayland_login": fields["Type"] == "wayland" if "Type" in fields else None,
        "interactive_user": interactive,
        "active": flag.get(fields.get("Active")),
        "remote": flag.get(fields.get("Remote")),
        "locked_hint": flag.get(fields.get("LockedHint")),
        "preparing_for_sleep": typed.get(power[0]) if len(power) == 2 else None,
        "preparing_for_shutdown": typed.get(power[1]) if len(power) == 2 else None,
    }
    login["power_stable"] = power_stable(login)
    return login


def session():
    login = login_state()
    sddm = query("/usr/bin/systemctl", "--system", "--no-pager", "show",
                 "--property=ActiveState", "--value", "sddm.service")
    can = query("/usr/bin/busctl", "--system", "--auto-start=no", "--allow-interactive-authorization=no",
                "--timeout=2s", "call", "org.freedesktop.login1", "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager", "CanSuspend")
    return {
        **login,
        "sddm_active": sddm == "active" if sddm else None,
        "tandem_entry_installed": any(
            Path(p).is_file() for p in (
                "/usr/local/share/wayland-sessions/tandem.desktop",
                "/usr/local/share/wayland-sessions/tandem-next.desktop",
                "/usr/share/wayland-sessions/tandem.desktop",
            )
        ),
        "theme_installed": any(
            Path(p).is_file() for p in (
                "/usr/share/sddm/themes/tandem-glass/Main.qml",
                "/usr/share/sddm/themes/tandem/Main.qml",
            )
        ),
        "locker_installed": os.access("/usr/bin/swaylock", os.X_OK),
        "idle_helper_installed": os.access("/usr/bin/swayidle", os.X_OK),
        "can_suspend": {f's "{v}"': v for v in ("yes", "no", "challenge", "na")}.get(can),
    }


def devices(sysfs=Path("/sys"), dev=Path("/dev")):
    drm = sysfs / "class/drm"
    cards = [p for p in drm.glob("card*") if re.fullmatch(r"card\d+", p.name)]
    nodes = list((dev / "dri").glob("renderD[0-9]*"))
    states = read(sysfs / "power/state").split()
    selected = re.search(r"\[(s2idle|shallow|deep)\]", read(sysfs / "power/mem_sleep"))
    return {
        "drm_cards": len(cards),
        "render_nodes_accessible": sum(os.access(n, os.R_OK | os.W_OK) for n in nodes),
        "kernel_suspend_mem": "mem" in states if states else None,
        "kernel_hibernate_disk": "disk" in states if states else None,
        "selected_memory_sleep": selected[1] if selected else None,
    }, [p / "device/gpu_busy_percent" for p in cards]


def counters(proc=Path("/proc")):
    ticks = re.match(r"cpu\s+((?:\d+[ \t]+){7}\d+)", read(proc / "stat"))
    memory = re.search(r"^MemAvailable:\s+(\d+) kB", read(proc / "meminfo"), re.M)
    if not ticks:
        return None, None, None
    values = list(map(int, ticks[1].split()))
    return sum(values), values[3] + values[4], int(memory[1]) // 1024 if memory else None


def sample(count, interval, busy_paths):
    # Whole-machine counters only. No process enumeration or power state change.
    prev, old_idle, _ = counters()
    start = time.monotonic()
    for _ in range(count):
        time.sleep(interval)
        total, idle, available = counters()
        load = None
        if prev is not None and total is not None and total > prev:
            pct = 100 * (1 - (idle - old_idle) / (total - prev))
            if 0 <= pct <= 100:
                load = round(pct, 1)
        levels = [read(path).strip() for path in busy_paths]
        valid = [int(v) for v in levels if re.fullmatch(r"\d{1,3}", v) and int(v) <= 100]
        yield {"seconds": round(time.monotonic() - start, 2), "cpu_percent": load,
               "available_mib": available, "max_reported_gpu_busy_percent": max(valid, default=None)}
        prev, old_idle = total, idle


# The only bound interface is wl_output v2. We never bind the seat, window
# list, clipboard or capture globals. Ignore all geometry/vendor strings.
PROTOCOLS = {
    b"xdg_wm_base": "xdg_shell",
    b"zxdg_decoration_manager_v1": "decoration",
    b"ext_session_lock_manager_v1": "session_lock",
    b"wp_fractional_scale_manager_v1": "fractional_scale",
    b"ext_background_effect_manager_v1": "background_effect",
}


def output_report(sock):
    def send(obj, opcode, body):
        sock.sendall(struct.pack("=IHH", obj, opcode, len(body) + 8) + body)

    deadline = time.monotonic() + 3
    with sock.makefile("rb") as reader:
        def events(callback):
            send(1, 0, struct.pack("=I", callback))  # wl_display.sync
            budget = 2 << 20
            while budget > 0:
                left = deadline - time.monotonic()
                if left <= 0:
                    raise TimeoutError
                sock.settimeout(left)
                obj, op, size = struct.unpack("=IHH", reader.read(8))
                if size < 8 or size % 4 or size > budget:
                    raise ValueError
                budget -= size
                body = reader.read(size - 8)
                if len(body) != size - 8 or (obj == 1 and op == 0):
                    raise ValueError
                if obj == callback and op == 0:
                    return
                yield obj, op, body
            raise ValueError

        send(1, 1, struct.pack("=I", 2))  # wl_display.get_registry
        protocols = dict.fromkeys(PROTOCOLS.values(), False)
        outputs = {}
        for obj, op, data in events(3):
            if obj != 2 or op != 0:
                continue
            name, length = struct.unpack_from("=II", data)
            if not 1 <= length <= 256 or 12 + (length + 3) // 4 * 4 != len(data):
                raise ValueError
            interface = data[8:7+length]
            if interface in PROTOCOLS:
                protocols[PROTOCOLS[interface]] = True
            if interface == b"wl_output":
                if len(outputs) >= 32:
                    raise ValueError
                version = min(2, struct.unpack_from("=I", data, len(data)-4)[0])
                obj_id = 4 + len(outputs)
                outputs[obj_id] = {"integer_scale": 1, "current_mode": None}
                send(2, 0, data[:-4] + struct.pack("=II", version, obj_id))  # registry.bind
        for obj, op, data in events(4 + len(outputs)):
            if obj not in outputs:
                continue
            if op == 1:  # current wl_output.mode
                flags, w, h, refresh = struct.unpack("=Iiii", data)
                if flags & 1 and w > 0 and h > 0:
                    outputs[obj]["current_mode"] = {
                        "width_px": w, "height_px": h,
                        "refresh_hz": refresh / 1000 if refresh > 0 else None}
            elif op == 3:
                outputs[obj]["integer_scale"] = struct.unpack("=i", data)[0]
    return {"protocols_advertised": protocols, "outputs": list(outputs.values())}


def wayland():
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    path = runtime / os.environ.get("WAYLAND_DISPLAY", "")
    try:
        if (not runtime.is_absolute() or runtime.stat().st_uid != os.getuid()
                or runtime.stat().st_mode & 0o077 or path.parent != runtime
                or path.is_symlink() or not path.is_socket() or path.stat().st_uid != os.getuid()):
            return None
        with socket.socket(socket.AF_UNIX) as sock:
            sock.settimeout(3)
            sock.connect(str(path))
            cred = sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
            if struct.unpack("=3i", cred)[1] != os.getuid():
                return None
            return output_report(sock)
    except (OSError, ValueError, struct.error):
        return None


def main():
    args = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = args.add_mutually_exclusive_group(required=True)
    mode.add_argument("--target", action="store_true", help="Local machine, read-only public state")
    mode.add_argument("--headless", action="store_true", help="Private test, skip services and GPU")
    args.add_argument("--samples", type=int, default=3)
    args.add_argument("--interval", type=float, default=1.0)
    opts = args.parse_args()
    if not 1 <= opts.samples <= 120 or not .1 <= opts.interval <= 30:
        args.error("Use 1–120 samples and 0.1–30 seconds between samples.")
    headless = "headless" in os.getenv("WLR_BACKENDS", "").split(",")
    if opts.headless != headless or os.geteuid() == 0:
        args.error("Run as a regular user and choose the matching output mode.")
    hardware, gpu = (None, []) if opts.headless else devices()
    report = {
        "run_kind": "isolated_headless" if opts.headless else "target_requested",
        "hardware_verified": False,
        "wayland": wayland(),
        "session": None if opts.headless else session(),
        "hardware": hardware,
        "system_wide_samples": list(sample(opts.samples, opts.interval, gpu)),
    }
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
