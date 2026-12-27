"""Compare identical held gestures with and without the title blur request.

The only supported inputs are outputs from the two private 1280x800 tests.
Neither a protocol event alone nor a flat background proves actual blur.
"""
import argparse
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

# One texture strip between title and controls. Exclude the pointer, text,
# insertion hint, corner, and glyphs. Check the same ridge above the window
# and through its photo area, outside the requested 54-pixel region.
TITLE = (417, 390, 501, 426)
ABOVE = (368, 320, 502, 369)
BELOW = (368, 450, 502, 512)


def energy(frame, box):
    x, y, r, b = box
    a = frame.crop((x, y, r-1, b))
    b = frame.crop((x+1, y, r, b))
    return ImageStat.Stat(ImageChops.difference(a, b)).mean[0]


def compare(control, experiment):
    runs = [json.loads((folder / "report.json").read_text()) for folder in (control, experiment)]
    stats = {"area": TITLE, "controls": [ABOVE, BELOW], "themes": {}}
    for theme in ("light", "dark"):
        images = []
        for i, (folder, report) in enumerate(zip((control, experiment), runs)):
            data = report[theme]
            if (report.get("compositor") != "niri 26.04" or report.get("physical") is not False
                    or data["blur_requested"] is not bool(i)
                    or data["blur_region"] != ([0, 0, 604, 54] if i else None)
                    or not data["steps"]["swapped"]["revoked"]):
                raise ValueError("Expected the private control, then the blur-enabled trial")
            with Image.open(folder / (theme + "-out.png")) as image:
                if image.size != (1280, 800) or image.format != "PNG":
                    raise ValueError("Expected an original 1280x800 compositor capture")
                images.append(image.convert("L"))
        before, after = (energy(frame, TITLE) for frame in images)
        delta = ImageChops.difference(*images)
        controls = [ImageStat.Stat(delta.crop(box)).mean[0] for box in (ABOVE, BELOW)]
        ratio = after / before if before > 0 else None
        stats["themes"][theme] = dict(before=before, after=after, ratio=ratio,
                                     outside_delta=controls,
                                     passed=before>1 and ratio<.5 and max(controls)<1)
    return stats


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("control",type=Path)
    parser.add_argument("experiment",type=Path)
    result = compare(**vars(parser.parse_args()))
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if all(row["passed"] for row in result["themes"].values()) else 1)
