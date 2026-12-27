"""Offline GPU input replay. python3 -IB tests/test-gpu-input.py [--benchmark]"""
import io
import json
import os
from pathlib import Path
import runpy
import statistics
import sys
import time
from unittest.mock import patch

with patch.object(sys, "argv", ["vm.py", "-", "test"]):
    batches = runpy.run_path(str(Path(__file__).resolve().parents[1]/"vm.py"))["gpu_batches"]


def position(n):
    return [{"type":"abs", "data":{"axis":"x", "value":n}},
            {"type":"abs", "data":{"axis":"y", "value":32767-n}}]


def click(down, button="left"):
    return [{"type":"btn", "data":{"button":button, "down":down}}]


def encode(*rows):
    return b"".join(json.dumps(row).encode()+b"\n" for row in rows)


def replay(*chunks):
    # Only complete lines in the same read may share a trip to the monitor.
    it = iter(chunks)
    with patch.object(os, "read", lambda fd, n: next(it, b"")):
        yield from batches(-1)


def check():
    a, b, c, d = (position(x) for x in (0, 1, 31, 32767))
    assert list(replay(encode(a, b), encode(c, d))) == [b, d]
    raw = encode(a, b)
    assert list(replay(raw[:1], raw[1:-2], raw[-2:])) == [a, b]
    assert list(replay(encode(a)+b"[", encode(b, c)[1:])) == [a, c]
    assert list(replay(encode(a)+b"[")) == [a]  # never send an unfinished line at EOF
    def one_read():
        yield encode(a)
        raise AssertionError("waited for input that has not arrived")
    chunks = one_read()
    with patch.object(os, "read", lambda fd, n: next(chunks)):
        stream = batches(-1)
        assert next(stream) == a
        stream.close()

    # Preserve coordinates attached to a press or release, both buttons,
    # keyboard transitions and wheel boundaries throughout a drag.
    down = [{"type":"key", "data":{"down":True, "key":{"type":"qcode", "data":"ctrl"}}}]
    up = [{"type":"key", "data":{"down":False, "key":{"type":"qcode", "data":"ctrl"}}}]
    boundaries = [a+click(True), down, click(True, "right"), click(False, "right"), up,
                  c+click(False), click(True, "wheel-up")+click(False, "wheel-up"),
                  [{"type":"tandem-wake"}], [], None, {}, a+b, a[::-1], a[:1], position(-1),
                  position(32768), position(True), position(2.5), [a[0], a[0]],
                  [dict(a[0], extra=1), a[1]], [a[0], {"type":"abs", "data":None}]]
    for edge in boundaries:
        assert list(replay(encode(a, b, edge, c, d))) == [b, edge, d], edge
    drag = [a, b, a+click(True), c, d, down, b, a, up, d, c, b+click(False)]
    assert list(replay(encode(*drag))) == [b, a+click(True), d, down, a, up, c, b+click(False)]

    head = encode(a, b)
    for bad in ((head+b"{\n",), (head+b"\xff", b"\n"), (head, b" "*65536, b"[]\n"),
                (head, b" "*65536, b" ")):
        stream = replay(*bad)
        assert next(stream) == b
        try:
            next(stream)
        except ValueError:
            pass
        else:
            raise AssertionError("invalid line accepted")
    print("PASS GPU input boundaries, incomplete reads, drag, key, wheel, wake and malformed input")


def previous(fd):
    pending = b""
    while data := os.read(fd, 65536):
        pending += data
        while b"\n" in pending:
            line, pending = pending.split(b"\n", 1)
            yield json.loads(line)
        if len(pending) > 65536:
            raise ValueError("Input batch too large")


def benchmark():
    # Compare parse overhead and monitor submissions, not guest latency.
    def measure(parser, raw, repeat):
        start = time.perf_counter_ns()
        for _ in range(repeat):
            result = list(parser(io.BytesIO(raw)))
        return (time.perf_counter_ns()-start)/repeat/1000, len(result)
    with patch.object(os, "read", io.BytesIO.read):
        for size in (0, 1, 16, 64):
            rows = [position(i) for i in range(size)]
            if size != 1:
                rows.append(position(321)+click(False))
            raw = encode(*rows)
            assert len(raw) <= 65536
            timings = {previous:[], batches:[]}
            counts = {}
            for i in range(34):
                for parser in ((previous, batches) if i%2 else (batches, previous)):
                    elapsed, counts[parser] = measure(parser, raw, 500 if size<=1 else 20)
                    if i>=4:
                        timings[parser].append(elapsed)
            assert counts[previous] == len(rows) and counts[batches] == (1 if size<=1 else 2)
            print("motion", size, "bytes", len(raw), "batches old/new", counts[previous],
                  counts[batches], "median parser us old/new",
                  *(round(statistics.median(v), 2) for v in timings.values()))


if __name__ == "__main__":
    check()
    if sys.argv[1:] == ["--benchmark"]:
        benchmark()
