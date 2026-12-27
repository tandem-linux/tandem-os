"""Build a local, self-contained gallery from verified stage recordings."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess as sp

SCENES = [
    ("4.1-preview21", "search", "图文检索", "预览二十一", "试着找「预约教练」",
     "用一张报销截图作参考，再用文字筛选。打开命中的滑雪卡片，可以看到「预约」和「教练」原本分在两行。使用合成截图与本机文字模型。"),
    ("4.1-search-r2", "indexed", "相册授权", "索引 R2", "照片授权跟着选区走",
     "先撤销等待审批的索引选区，再撤销生成中的相册来源。最后看直接从本地文件夹选择照片时的区别。"),
    ("4.1-preview19", "studio", "流式画室", "预览十九", "切换桌面时停止生成",
     "观察画室中的流式界面与中断处理。测试人为延长了等待时间，以便在指定时点切走。"),
    ("4.1-devices-r3", "center", "控制中心", "设备 R3", "从无线网络到蓝牙配对",
     "在控制中心扫描网络、建立临时连接、查找设备和配对。真实桌面连接隔离的 D-Bus 测试服务，未操作实体设备。"),
    ("4.1-preview20", "power", "会话安全", "预览二十", "系统准备休眠时收回授权",
     "观察临时相册与助手在电源状态变化前后的表现。由隔离服务发送测试信号，宿主机保持运行。"),
]


def clip(parent, release, name, theme):
    folder = parent / release
    video = folder / (name + "-" + theme + ".mp4")
    raw = video.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    if release != SCENES[0][0]:
        manifest = (folder / "SHA256SUMS.txt").read_text().splitlines()
        if not any(row.split(maxsplit=1) == [digest, video.name] for row in manifest):
            raise ValueError("Archive checksum mismatch " + video.name)
    meta = json.loads(sp.check_output(["ffprobe", "-v", "error", "-show_streams", "-of", "json", video]))
    track, = meta["streams"]
    if (track["codec_name"], track["pix_fmt"], track["width"], track["height"]) != ("h264", "yuv420p", 1440, 810):
        raise ValueError("Unexpected media " + video.name)
    sp.run(["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads", "2", "-i", video, "-f", "null", "-"], check=True)
    print(release, video.name, digest, track["duration"], flush=True)
    return dict(url="data:video/mp4;base64," + base64.b64encode(raw).decode("ascii"),
                filename=video.name, seconds=float(track["duration"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("releases", type=Path)
    args = parser.parse_args()
    scenes = [dict(label=label, version=version, title=title, desc=desc,
                   films=[clip(args.releases, release, key, theme) for theme in ("light", "dark")])
              for release, key, label, version, title, desc in SCENES]
    template = Path(__file__).with_suffix(".html").read_text()
    target = args.releases / SCENES[0][0] / "tandem-stage.html"
    with target.open("x", encoding="utf-8") as f:
        f.write(template.replace("__SCENES__", json.dumps(scenes, separators=(",", ":"), ensure_ascii=False)))


if __name__ == "__main__":
    main()
