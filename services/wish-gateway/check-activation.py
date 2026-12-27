#!/usr/bin/env python3
"""Exercise the Linux activation ABI with a disposable AF_UNIX listener, never an installed service."""
import argparse
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

def request(path, payload=None):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(8)
        client.connect(path)
        http_client = None
        try:
            http_client = HTTPConnection("localhost", timeout=8)
            http_client.sock = client
            headers = {"Connection": "close"}
            if payload is None:
                http_client.request("GET", "/api/engine", headers=headers)
            else:
                headers["Content-Type"]="application/json"
                http_client.request("POST", "/api/wishes", json.dumps(payload), headers)
            with http_client.getresponse() as response:
                assert response.status == 200, response.status
                return [json.loads(line) for line in response.read().splitlines()]
        finally:
            if http_client:
                http_client.close()

def check(app, wait_idle):
    with tempfile.TemporaryDirectory(prefix="wish-check-") as directory:
        path = directory + "/private.sock"
        cmd = ["systemd-socket-activate", "--listen", path, str(app.resolve())]
        # Only the packaged local rules can run. No TANDEM_MODEL_* credentials.
        with subprocess.Popen(cmd, stdin=subprocess.DEVNULL, env={"PATH": os.environ["PATH"]}) as server:
            proc = Path("/proc", str(server.pid))
            def descriptors():
                return len(list((proc/"fd").iterdir()))
            def io():
                return dict((k,int(v)) for k,v in
                    (line.split(": ") for line in (proc/"io").read_text().splitlines()))
            def local():
                assert request(path) == [{"engine":"local","stream":True}]
            def wish():
                frames = request(path, {"surfaceId":"wish-test", "prompt":"做一个喝水打卡"})
                assert frames[-1] == {"done": True} and "surfaceUpdate" in frames[0]
            try:
                for _ in range(150):
                    if server.poll() is not None:
                        raise RuntimeError("socket activation unavailable")
                    if Path(path).is_socket():
                        break
                    time.sleep(.025)
                local()
                wish()
                time.sleep(.5)
                start = descriptors()
                for _ in range(500):
                    local()
                for _ in range(5):
                    wish()
                time.sleep(.5)
                end = descriptors()
                print(f"500 status checks and 6 wishes, FD {start} -> {end}", flush=True)
                assert end <= start+1
                before = io()
                time.sleep(3)
                after = io()
                print("Idle 3s", {k:after[k]-before[k] for k in ("write_bytes","wchar")}, flush=True)
                assert after["write_bytes"] == before["write_bytes"]
                if wait_idle:
                    assert server.wait(timeout=102) == 0
                    print("PASS idle exit")
            finally:
                if server.poll() is None:
                    server.terminate()
                    server.wait(timeout=6)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--wait-idle", action="store_true")
    args = parser.parse_args()
    check(args.app, args.wait_idle)
