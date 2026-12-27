"""Verify the four isolated live-agent runs and export an offline comparison."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import subprocess as sp

from PIL import Image
from io import BytesIO


def ffmpeg(*args):
    return sp.check_output(["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads",
                            "2", *args], timeout=90)


def snapshot(path, seconds):
    return ffmpeg("-ss", str(seconds), "-i", path, "-frames:v", "1", "-q:v", "2",
                  "-f", "image2pipe", "-vcodec", "mjpeg", "-")


def card(frame):
    with Image.open(BytesIO(frame)) as im:
        return im.convert("RGB").crop((1206, 560, 1370, 640)).tobytes()


def delta(a, b):
    return round(sum(abs(x - y) > 12 for x, y in zip(a, b)) / len(a), 4)


def check(path, old):
    log = path.with_suffix(".log").read_text()
    moments = {tag: float(t) for tag, t in re.findall(r"^FRAME (\w+) ([0-9.]+)$", log, re.M)}
    base = ["settings", "paired", "selected", "approve", "album", "signal"]
    assert list(moments) == base + (["retained"] if old else ["revoked", "blocked", "ready", "fresh"])
    assert list(moments.values()) == sorted(set(moments.values()))
    (count, wall), = re.findall(r"Captured (\d+) samples during ([0-9.]+)", log)
    if old:
        assert "FAIL sleep client alive True" in log and "sleep retained the old MCP client" in log
        assert moments["retained"] - moments["signal"] >= 3
        exit_ms = None
    else:
        assert "PASS overlapping shutdown blocked pairing" in log and "Traceback" not in log
        exit_ms = int(re.search(r"client exit ms (\d+) card delta", log)[1])
    meta, = json.loads(sp.check_output([
        "ffprobe", "-v", "error", "-show_entries",
        "stream=codec_name,width,height,avg_frame_rate,duration,nb_frames,pix_fmt",
        "-of", "json", path], timeout=12))["streams"]
    assert (meta["width"], meta["height"], meta["codec_name"], meta["avg_frame_rate"],
            meta["pix_fmt"]) == (1440, 810, "h264", "24/1", "yuv420p")
    assert max(moments.values()) + .15 < float(meta["duration"])
    ffmpeg("-i", path, "-f", "null", "-")
    seek = {k: round(v+.17, 3) for k, v in moments.items() if k != "signal"}
    # Anchor each independent recording to the injected event. The two runs
    # have different pairing times. Never infer process exit time from frames.
    seek["signal"] = moments["signal"]
    seek["compare"] = round(moments["signal"]+1.25, 3)
    assert seek["compare"] < (moments["retained"] if old else moments["blocked"])
    original = card(snapshot(path, seek["selected"]))
    visible = card(snapshot(path, seek["album"]))
    poster = snapshot(path, seek["compare"])
    final = card(poster)
    diffs = {"visible": delta(original, visible), "after": delta(original, final),
             "after_vs_visible": delta(visible, final)}
    print(path.name, exit_ms, diffs, flush=True)
    assert diffs["visible"] > .30
    if old:
        assert diffs["after"] > .30 and diffs["after_vs_visible"] < .05
    else:
        assert diffs["after"] < .05 and diffs["after_vs_visible"] > .30
    return dict(meta=meta, samples=int(count), wall_seconds=float(wall), seek=seek,
                event_seconds=moments, decoded=True, differences=diffs, exit_ms=exit_ms,
                old_client_alive_after_3s=old, sha256=hashlib.sha256(path.read_bytes()).hexdigest()), poster


def uri(mime, raw):
    return "data:" + mime + ";base64," + base64.b64encode(raw).decode("ascii")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("runs", type=Path)
    cli.add_argument("output", type=Path)
    opt = cli.parse_args()
    if not __debug__:
        raise SystemExit("Checks must be enabled")
    evidence, clips, files = {}, {}, {}
    for tone in ("light", "dark"):
        for kind in ("before", "power"):
            key = kind + "-" + tone
            src = opt.runs.resolve(strict=True) / (key + ".mp4")
            evidence[key], image = check(src, kind == "before")
            files[src.name] = src.read_bytes()
            files[key + ".jpg"] = image
            clips[key] = dict(file=src.name, src=uri("video/mp4", files[src.name]),
                              poster=uri("image/jpeg", image), seek=evidence[key]["seek"],
                              exit=evidence[key]["exit_ms"])
    template = Path(__file__).with_name("review-power.html").read_text()
    files["tandem-review.html"] = template.replace("__RECORDINGS__", json.dumps(clips, separators=(",", ":"))).encode()
    files["media.json"] = (json.dumps(evidence, indent=2) + "\n").encode()
    opt.output.mkdir(parents=True, exist_ok=True)
    for name in files:
        if (opt.output / name).exists() or (opt.output / name).is_symlink():
            raise SystemExit(f"Output already exists: {name}")
    for name, data in files.items():
        with (opt.output / name).open("xb") as stream:
            stream.write(data)


if __name__ == "__main__":
    main()
