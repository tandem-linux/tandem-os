"""WSL offline test. Supply both ends of a private socketpair, never a VM."""
import json
from pathlib import Path
import runpy
import socket
import statistics
import sys
import time
from types import SimpleNamespace
from unittest.mock import patch

with patch.object(sys, "argv", ["vm.py", "-", "test"]):
    Channel = runpy.run_path(str(Path(__file__).resolve().parents[1]/"vm.py"))["Channel"]


class Client(socket.socket):
    reads = 0

    def connect(self, address):
        assert address in ("-/qmp.sock", "-/qga.sock")

    def recv_into(self, *args):
        self.reads += 1
        return super().recv_into(*args)


def pair():
    a, b = socket.socketpair()
    b.settimeout(2)
    return Client(fileno=a.detach()), b


def line(value):
    return json.dumps(value).encode() + b"\r\n"


def exercise(kind):
    client, peer = pair()
    with client, peer, peer.makefile("rb") as requests:
        if kind == "qmp":
            peer.sendall(line({"QMP": {}}) + line({"return": {}, "id": "setup"}))
        value = "x"*18000
        reply = line({"event": "TEST"}) + line({"id": "skip", "return": None})
        peer.sendall(reply + line({"return": value, "id": "request"}))
        peer.shutdown(socket.SHUT_WR)
        ids = [SimpleNamespace(hex=i) for i in (["setup", "request"] if kind == "qmp" else ["request"])]
        with patch.object(socket, "socket", return_value=client), patch("uuid.uuid4", side_effect=ids):
            channel = Channel(kind, 1)
            with channel.f:
                assert channel.call("echo", key="value") == value
                assert client.reads < 10
                if kind == "qmp":
                    assert json.loads(requests.readline()) == {"execute": "qmp_capabilities", "id": "setup"}
                assert json.loads(requests.readline()) == {
                    "execute": "echo", "id": "request", "arguments": {"key": "value"}}
                try:
                    channel.read()
                except ConnectionError:
                    pass
                else:
                    raise AssertionError("EOF not detected")


def benchmark(previous):
    # Greeting, capability acknowledgement and one input acknowledgement.
    greeting = {"QMP": {"version": {"qemu": {"major": 10, "minor": 0, "micro": 5},
                                    "package": "Debian"}, "capabilities": ["oob"]}}
    reply = {"return": {}, "id": "0"*32}
    parts = [line(row) for row in (greeting, reply, reply)]
    samples = []
    client, peer = pair()
    with client, peer, patch.object(socket, "socket", return_value=client):
        channel = Channel("qga", 1)
        if previous:
            channel.f.close()
            channel.f = client.makefile("rwb", buffering=0)
        with channel.f:
            for _ in range(600):
                start = time.perf_counter()
                for part in parts:
                    peer.sendall(part)
                    channel.read()
                samples.append(1000*(time.perf_counter()-start))
        print("previous" if previous else "current", "bytes", sum(map(len, parts)),
              "recv calls per batch", client.reads/len(samples),
              "ms median / p95", round(statistics.median(samples), 4), round(sorted(samples)[569], 4))


if __name__ == "__main__":
    exercise("qmp")
    exercise("qga")
    print("PASS QMP and QGA socketpair replies, events, ID matching, sendall, long lines and EOF")
    benchmark(True)
    benchmark(False)
