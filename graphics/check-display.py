"""Private GPU test overlay only. Verify both directions without a visible window."""
import argparse
import json
import queue
import statistics
import subprocess
import threading
import time
from pathlib import Path
from PIL import ImageChops
from transport import read_update

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--cycles", type=int, choices=range(1, 11), default=1)
edition = parser.add_mutually_exclusive_group()
edition.add_argument("--inbox", action="store_true", help="Target an isolated Inbox test desktop")
edition.add_argument("--preview", action="store_true", help="Target an isolated integrated preview")
args = parser.parse_args()

base = Path(__file__).resolve().parents[1]
suffix = "preview" if args.preview else "inbox" if args.inbox else "gpu"
child = subprocess.Popen(["wsl.exe","-d","Ubuntu","--cd",str(base),"--","bash","-c",
    f'exec python3 -B vm.py "$HOME/.local/state/tandem-vm-{suffix}" gpu-display'],
    stdin=subprocess.PIPE,stdout=subprocess.PIPE)
frames = queue.SimpleQueue()


def receive():
    scene = None
    try:
        while True:
            scene, size = read_update(child.stdout, scene)
            assert scene.size == (1440, 900)
            frames.put((time.perf_counter(),size,scene.copy()))
    except EOFError:
        pass
    finally:
        frames.put(None)


def send(keys):
    ev = [dict(type="key",data=dict(down=down,key=dict(type="qcode",data=k)))
          for down, seq in [(True,keys),(False,reversed(keys))] for k in seq]
    child.stdin.write(json.dumps(ev).encode()+b"\n")
    child.stdin.flush()


def center(frame):
    # Ignore the clock, Dock and single-pixel changes in the idle scene.
    return frame.crop((440, 290, 1000, 610)).resize((56, 32)).convert("L")


def measure(keys, previous):
    baseline = center(previous)

    while not frames.empty():
        frames.get()
    start = time.perf_counter()
    send(keys)
    first = None
    count = total = 0
    while time.perf_counter()-start < 1.2:
        try:
            item = frames.get(timeout=.12)
        except queue.Empty:
            continue
        assert item
        now, size, frame = item
        if first is None and now >= start:
            histogram = ImageChops.difference(baseline, center(frame)).histogram()
            if sum(histogram[10:]) > 64:
                first = now
        count += 1
        total += size
    assert first is not None, "no central screen change after key event"
    print("input to first frame (ms)", round((first-start)*1000), "updates", count, "bytes", total)
    return frame, (first-start)*1000


try:
    threading.Thread(target=receive,daemon=True).start()
    item = frames.get(timeout=12)
    assert item
    print("first frame", item[2].size)
    time.sleep(.4)
    output = base.parent/".lab"
    output.mkdir(exist_ok=True)
    back = item[2]
    opens, closes = [], []
    for _ in range(args.cycles):
        review, delay = measure(["ctrl", "shift", "j"], back)
        opens.append(delay)
        back, delay = measure(["esc"], review)
        closes.append(delay)
    review.save(output/"gpu-review.png")
    print("median first central change in ms (open, close)",
          round(statistics.median(opens)), round(statistics.median(closes)))
finally:
    child.stdin.close()
    child.wait(timeout=8)
assert child.returncode==0
