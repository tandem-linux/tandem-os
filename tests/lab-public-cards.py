"""Optional Qt checks on a disposable guest. Run with sudo and --live.

The ordinary network lab keeps its loopback-only namespace. Two private
socket pairs each permit one TLS connection to a fixed public origin.
No forwarded host port, user configuration, or TLS interception.
"""
import base64
from concurrent.futures import ThreadPoolExecutor
import io
import ipaddress
import os
from pathlib import Path
import pwd
import re
import runpy
import select
import signal
import socket
import subprocess
import sys
import tarfile
import time

SOURCES = (("api.open-meteo.com", "weather.sh", "--live"),
           ("www.debian.org", "public-feeds.sh", "--debian"))


def relay(left, right):
    deadline = time.monotonic() + 20
    remaining = 2 * 1024 * 1024
    while remaining and time.monotonic() < deadline:
        ready, _, _ = select.select([left, right], [], [], 8)
        if not ready:
            return
        for source in ready:
            data = source.recv(min(65536, remaining))
            if not data:
                return
            remaining -= len(data)
            (right if source == left else left).sendall(data)


def fixed_origin(pipe, domain):
    with pipe:
        # Waiting includes both checks and the VM's own startup time.
        pipe.settimeout(600)
        if pipe.recv(1) != b"1":
            return
        pipe.settimeout(8)
        addresses = socket.getaddrinfo(domain, 443, socket.AF_INET, socket.SOCK_STREAM)
        ip = next((entry[4][0] for entry in addresses if ipaddress.ip_address(entry[4][0]).is_global), None)
        if not ip:
            raise OSError("No public IPv4 address")
        with socket.create_connection((ip, 443), timeout=6) as upstream:
            pipe.sendall(b"1")
            relay(pipe, upstream)


def launch(disk, digest):
    if os.geteuid() != 0:
        raise SystemExit("Use sudo for the network namespace")
    uid = int(os.environ.get("TANDEM_DEV_UID", "1000"))
    gid = pwd.getpwuid(uid).pw_gid
    if uid <= 0 or gid <= 0:
        raise SystemExit("Expected a non-root laboratory user")
    outer, inner = zip(*(socket.socketpair() for _ in SOURCES))
    fds = [s.fileno() for s in inner]
    env = dict(PATH="/usr/sbin:/usr/bin:/sbin:/bin", TANDEM_DEV_UID=str(uid),
               TANDEM_CARD_CHANNELS=",".join(map(str, fds)))
    # lab-network validates image paths, drops privileges inside a fresh
    # namespace, and performs the normal shutdown and offline reboot checks.
    lab = subprocess.Popen(["bash", "tests/lab-network.sh", disk, digest], env=env, pass_fds=fds)
    for s in inner:
        s.close()
    os.setgroups([])
    os.setgid(gid)
    os.setuid(uid)
    def stop_lab(sig, frame):
        if lab.poll() is None:
            lab.terminate()
        for pipe in outer:
            try:
                pipe.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, stop_lab)
    with ThreadPoolExecutor(max_workers=len(SOURCES)) as pool:
        try:
            jobs = [pool.submit(fixed_origin, pipe, host) for pipe, (host, _, _) in zip(outer, SOURCES)]
            status = lab.wait()
        finally:
            stop_lab(None, None)
            lab.wait()
        for job, (host, _, _) in zip(jobs, SOURCES):
            try:
                job.result()
            except OSError as exc:
                print("Origin unavailable:", host, type(exc).__name__, flush=True)
                status = status or 1
    return status


def accept_one(server, pipe, host):
    with server, pipe:
        server.settimeout(125)
        client, _ = server.accept()
        with client:
            client.settimeout(8)
            header = b""
            while b"\r\n\r\n" not in header and len(header) < 4096:
                data = client.recv(1024)
                if not data:
                    return False
                header += data
            line = header.split(b"\r\n", 1)[0]
            if not header.endswith(b"\r\n\r\n") or line not in (
                    f"CONNECT {host}:443 HTTP/1.1".encode(), f"CONNECT {host}:443 HTTP/1.0".encode()):
                return False
            pipe.settimeout(8)
            pipe.sendall(b"1")
            if pipe.recv(1) != b"1":
                return False
            client.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
            relay(client, pipe)
            return True


def fixture():
    # Use the installed weather QML. Only the two network implementations
    # and their small, fixed Qt test programs are needed from the OS checkout.
    base = Path("../tandem-os/apps/desktop")
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as package:
        for name in ("WeatherNetwork.h", "WidgetsBackend.h", "tests/weather.sh",
                     "tests/weather-test.cpp", "tests/weather-test.qml",
                     "tests/public-feeds.sh", "tests/public-feeds.cpp"):
            file = base / name
            if file.is_symlink() or not file.is_file() or file.stat().st_size > 262144:
                raise ValueError("Unexpected source file")
            package.add(file, arcname=name, recursive=False)
    return base64.b64encode(buf.getvalue()).decode("ascii")


def run_guest(state):
    home = os.environ["HOME"]
    if (os.geteuid() == 0 or not re.fullmatch(r"/tmp/td-nic-[A-Za-z0-9]{8}", home) or
            state != os.environ["TANDEM_VM_STATE_DIR"] or not state.startswith(home + "/.local/state/") or
            socket.if_nameindex() != [(1, "lo")]):
        raise SystemExit("Expected isolated network laboratory")
    channels = [socket.socket(fileno=int(fd)) for fd in os.environ["TANDEM_CARD_CHANNELS"].split(",")]
    if len(channels) != 2 or any(s.family != socket.AF_UNIX for s in channels):
        raise SystemExit("Missing private channels")
    os.environ["TANDEM_EXEC_TIMEOUT"] = "120"
    sys.argv[1:] = [state, "qa-private-network"]
    execute = runpy.run_path("vm.py")["execute"]
    bundle = fixture()
    passed = True
    for (host, script, mode), channel in zip(SOURCES, channels):
        # Only reachable from this network namespace, including its QEMU.
        server = socket.create_server(("127.0.0.1", 0), backlog=1)
        proxy = "http://10.0.2.2:" + str(server.getsockname()[1])
        with ThreadPoolExecutor(max_workers=1) as pool:
            job = pool.submit(accept_one, server, channel, host)
            try:
                # No interactive login or stored password. Compile as an
                # ordinary account with clean test settings and no user bus.
                code, out, err = execute(["/usr/sbin/runuser","-u","tandem","--",
                    "/usr/bin/env","-i","LANG=C.UTF-8","PATH=/usr/bin:/bin",
                    "https_proxy="+proxy,"/bin/bash","-euc",r"""
                    umask 077
                    test "$(id -u)" != 0
                    HOME=$(mktemp -d /tmp/tandem-cards-XXXXXXXX)
                    export HOME
                    cd "$HOME"
                    printf '%s' "$1" | base64 -d | tar -xzf -
                    ln -s /opt/tandem/qml qml
                    timeout 95 bash "tests/$2" "$3"
                    ""","cards",bundle,script,mode], user=False)
                sys.stdout.buffer.write((out+err)[-1200:])
                sys.stdout.flush()
                if code:
                    passed = False
                    print("FAIL", host, "guest status", code, flush=True)
                else:
                    try:
                        if not job.result(timeout=12):
                            raise OSError("Missing origin connection")
                    except OSError as exc:
                        passed = False
                        print("FAIL", host, "origin connection", type(exc).__name__, flush=True)
            finally:
                if not job.done():
                    try:
                        server.shutdown(socket.SHUT_RDWR)
                    except OSError:
                        pass
    return int(not passed)


if __name__ == "__main__":
    os.chdir(Path(__file__).resolve().parent.parent)
    if len(sys.argv) == 4 and sys.argv[1] == "--live":
        sys.exit(launch(*sys.argv[2:]))
    if len(sys.argv) == 3 and sys.argv[1] == "--guest":
        sys.exit(run_guest(sys.argv[2]))
    raise SystemExit("Usage: sudo python3 -IB tests/lab-public-cards.py --live DISK SHA256")
