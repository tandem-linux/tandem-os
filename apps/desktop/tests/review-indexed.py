"""Bundle R2 Wayland captures for offline, in-page chapter selection."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess


def embed(data, mime):
    return "data:" + mime + ";base64," + base64.b64encode(data).decode("ascii")


def film(folder, tone, cues):
    path = folder / ("indexed-" + tone + ".mp4")
    info = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-of", "json", "-show_streams", str(path)]))
    stream, = info["streams"]
    if ((stream["width"], stream["height"], stream["codec_name"]) != (1440, 810, "h264")
            or stream["avg_frame_rate"] != "24/1" or stream["pix_fmt"] != "yuv420p"):
        raise ValueError("Expected a private 1440×810 recording")
    if not 0 < cues[0] < cues[1] < cues[2] < float(stream["duration"]):
        raise ValueError("Check chapter times for " + tone)
    poster = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-ss", str(cues[0]+2), "-i", str(path),
        "-frames:v", "1", "-q:v", "3", "-f", "image2pipe", "-vcodec", "mjpeg", "-"])
    data = path.read_bytes()
    print(path.name, hashlib.sha256(data).hexdigest())
    return dict(tone=tone, clip=embed(data, "video/mp4"), poster=embed(poster, "image/jpeg"), cues=cues)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    for tone in ("light", "dark"):
        parser.add_argument("--"+tone, type=float, nargs=3, default=[6, 18, 32],
                            help="Chapter start times, in seconds, for the three test cases")
    args = parser.parse_args()
    films = [film(args.folder, tone, getattr(args, tone)) for tone in ("light", "dark")]
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    page = template.replace("__FILMS__", json.dumps(films, separators=(",", ":")))
    with (args.folder / "tandem-review.html").open("x", encoding="utf-8") as handle:
        handle.write(page)


if __name__ == "__main__":
    main()
