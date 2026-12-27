#!/usr/bin/env python3
"""Probe only the child process created by this test, with tiny ONNX graphs."""
import json
import select
from pathlib import Path
import subprocess
import sys
import time

with subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                      stderr=subprocess.DEVNULL) as child:
    root = Path('/proc') / str(child.pid)
    def probe():
        child.stdin.write(b'{"operation":"text","value":"seaside"}\n')
        child.stdin.flush()
        assert select.select([child.stdout], [], [], 5)[0], 'model reply timeout'
        assert json.loads(child.stdout.readline(32768))['vector']
    def fds():
        return len(list((root / 'fd').iterdir()))
    def ticks():
        return (root / 'stat').read_text().split()[13:15]

    try:
        probe()
        before = fds()
        for _ in range(1000):
            probe()
        assert fds() == before
        # Allow the final pipe to drain before the idle window.
        time.sleep(.15)
        io, cpu = (root / 'io').read_text(), ticks()
        time.sleep(3)
        assert (root / 'io').read_text() == io and ticks() == cpu
        child.stdin.close()
        assert child.wait(timeout=4) == 0
        print(f'PASS 1000 requests, worker FD {before} -> {before}, stderr redirected to null by caller, '
              '3 s idle without I/O or CPU ticks')
    finally:
        if child.poll() is None:
            child.kill()
