#!/usr/bin/env python3
"""Exercise real indexd composition filters with generated PNGs. No ML models."""
import argparse
import json
import os
from pathlib import Path
import random
import shutil
import socket
import struct
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "services/indexd"))
from service_test import Client, running


def picture(path, palette, split, rng):
    """Write small RGB PNGs with noise and mirrored color arrangements."""
    def frame(kind, payload):
        return (struct.pack(">I", len(payload)) + kind + payload
                + struct.pack(">I", zlib.crc32(kind + payload)))
    width, height = 80, 56
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            second = split(x / width, y / height)
            for channel in palette[int(second)]:
                raw.append(max(0, min(255, channel + rng.randint(-6, 6))))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + frame(b"IHDR", header)
                     + frame(b"IDAT", zlib.compress(raw)) + frame(b"IEND", b""))


def fixture(corpus):
    red, blue = (226, 33, 32), (36, 94, 227)
    green, yellow = (59, 180, 46), (251, 229, 52)
    black, white = (14, 14, 14), (239, 239, 239)
    orange, cyan = (239, 139, 32), (20, 220, 222)
    rng = random.Random(4325)
    vertical = lambda x, y: x >= .46
    horizontal = lambda x, y: y >= .54
    center = lambda x, y: .23 <= x <= .77 and .23 <= y <= .77
    rows = [(red, blue, vertical), (blue, red, vertical),
            (green, yellow, horizontal), (yellow, green, horizontal),
            (black, white, center), (white, black, center),
            (red, orange, horizontal), (blue, cyan, horizontal)]
    for i, (a, b, cut) in enumerate(rows):
        picture(corpus / f"f{i}.png", [a, b], cut, rng)
    (corpus / "d0.txt").write_text("摄影手册 灰度校准", encoding="utf-8")


POSITIVE = [("左边红色右边蓝色的图片", 0), ("帮我找出左蓝色、右红色的照片", 1),
            ("上半部分绿色，下半部分黄色", 2), ("上黄下绿的壁纸", 3),
            ("深色背景中心白色的图片", 4), ("白底黑色居中", 5),
            ("暖色调图片", 6), ("冷色调照片", 7)]


def check(binary, folder, corpus, probe, wallpapers, version=2):
    cache, config, runtime, home = [folder / name for name in ("cache", "config", "run", "home")]
    for path in (cache, config, runtime, home):
        path.mkdir(parents=True, mode=0o700)
    env = dict(HOME=str(home), XDG_CACHE_HOME=str(cache), XDG_CONFIG_HOME=str(config),
               XDG_RUNTIME_DIR=str(runtime), LANG="C.UTF-8", PATH="/usr/bin:/bin")
    qt = Path(os.getenv("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=version, store=str(cache), config=str(config))
    address = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(address))
        address.chmod(0o600)
        listener.listen()
        with running(binary, listener, env), Client(address, hello) as client:
            client.apply(corpus)
            client.wait("refreshed")
            assert client.state["count"] == 9 and client.state["modelStatus"] == "本地关键词与图像特征"

            def search(query, image=""):
                client.send(dict(op="search", query=query, tag="probe", scope="", image=str(image)))
                reply = client.wait("results", tag="probe")
                if reply["error"]:
                    raise RuntimeError(reply["error"])
                return [(hit["name"], hit["reason"]) for hit in reply["entries"]]

            def names(query):
                return sorted(name for name, _ in search(query))

            results = []
            for question, target in POSITIVE:
                hits = search(question)
                results.append(dict(query=question, expected=f"f{target}.png", hits=hits,
                                    correct=[h[0] for h in hits] == [f"f{target}.png"]))
            controls = {
                "opposite_colors": names("上面红色，下面绿色的图片") == [],
                "unknown_subject": names("白底黑色居中海豹照片") == [],
                "download_scope": names("下载目录白底黑色居中图片") == [],
                "existing_color": names("红色的照片") == ["f0.png", "f1.png", "f6.png"],
                "existing_content": names("灰度校准") == ["d0.txt"],
                "two_colors": names("红色和蓝色图片") == ["f0.png", "f1.png"],
                "monochrome": names("黑白照片") == ["f4.png", "f5.png"],
                "reference_and_filter": search("左蓝色右红色照片", probe) == [
                    ("f1.png", "颜色与构图相近")],
            }
            # A separate real-asset check outside the synthetic accuracy tally.
            client.apply(wallpapers)
            client.wait("refreshed")
            assert client.state["count"] == 2
            observed = {q: names(q) for q in ("明亮的壁纸", "暗色调照片", "上方深色的图片",
                                             "冷色调照片", "暖色调照片", "上浅下深的图片",
                                             "白色照片", "海岸边的悬崖", "夜晚的雪山")}
            return {"exact_result_sets": sum(row["correct"] for row in results),
                    "queries": results, "controls": controls, "wallpapers": observed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, help="Optional earlier indexd for comparison")
    parser.add_argument("--indexd", type=Path, default=ROOT / "apps/desktop/tandem-indexd")
    args = parser.parse_args()
    report = {"dataset": "generated-color-layout-v1", "trained_model": False,
              "images": 8, "documents": 1, "positive_queries": len(POSITIVE)}
    with tempfile.TemporaryDirectory(prefix="td-color-") as temp:
        root = Path(temp).resolve()
        corpus = root / "corpus"
        corpus.mkdir()
        fixture(corpus)
        probe = root / "probe.png"
        probe.write_bytes((corpus / "f0.png").read_bytes())
        wallpapers = root / "wallpapers"
        wallpapers.mkdir()
        for i, theme in enumerate(("light", "dark")):
            shutil.copyfile(ROOT / f"apps/desktop/assets/wallpaper-{theme}.jpg", wallpapers / f"i{i}.jpg")
        if args.before:
            report["before"] = check(args.before.resolve(), root / "before", corpus, probe, wallpapers, version=1)
        result = report["after"] = check(args.indexd.resolve(), root / "after", corpus, probe, wallpapers)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    if (result["exact_result_sets"] != len(POSITIVE) or not all(result["controls"].values())
            or result["wallpapers"]["明亮的壁纸"] != ["i0.jpg"]
            or result["wallpapers"]["暗色调照片"] != ["i1.jpg"]
            or any(r["hits"][0][1] != "颜色与构图" for r in result["queries"])):
        raise SystemExit("Unexpected color/layout search results")


if __name__ == "__main__":
    main()
