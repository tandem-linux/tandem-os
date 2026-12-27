"""Create a self-contained mobile review of the R1 Wayland recordings and timings."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess as sp

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("folder", type=Path, help="Folder with both recordings, stills and evidence.json")
args = parser.parse_args()
root = args.folder
evidence = json.loads((root / "evidence.json").read_text())
assets = {}


def embed(name, mime):
    raw = (root / name).read_bytes()
    assert hashlib.sha256(raw).hexdigest() == evidence["media"][name]
    return "data:" + mime + ";base64," + base64.b64encode(raw).decode("ascii")


for tone in ("light", "dark"):
    video = f"grant-{tone}.mp4"
    codecs = json.loads(sp.check_output(["ffprobe", "-v", "error", "-of", "json",
                                         "-show_streams", str(root / video)]))["streams"]
    assert len(codecs) == 1 and codecs[0]["codec_name"] == "h264"
    stream = codecs[0]
    assert (stream["width"], stream["height"]) == (1440, 810)
    assert float(stream["duration"]) > 6 and stream["avg_frame_rate"] == "24/1"
    assets[tone] = dict(clip=embed(video, "video/mp4"),
                        expired=embed(f"expired-{tone}.jpg", "image/jpeg"),
                        reselect=embed(f"reselect-{tone}.jpg", "image/jpeg"))

bench = evidence["bench"]
rows = []
for key, label in (("build_ms", "首次建库"), ("rescan_ms", "重扫未改动目录"),
                   ("query_ms", "查询 100 项"), ("query_p95_ms", "查询 P95")):
    old, new = (bench[k]["median"][key] for k in ("before", "candidate"))
    rows.append(f"<tr><td>{label}</td><td>{old:,.2f}</td><td>{new:,.2f}</td></tr>")

page = """<!doctype html>
<html lang="zh-CN" data-tone="light"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; media-src data:; script-src 'unsafe-inline'; style-src 'unsafe-inline'">
<title>tandem OS · 搜索与索引 R1</title>
<style>
*{box-sizing:border-box}html{color-scheme:light;--bg:#f3f5f9;--panel:#fff;--ink:#192332;--sub:#536477;--line:#d9e0eb;--blue:#225fbd}
html[data-tone=dark]{color-scheme:dark;--bg:#10141c;--panel:#1c222d;--ink:#edf3fd;--sub:#b5c2d2;--line:#323b48;--blue:#96c0ff}
body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.65 system-ui,"PingFang SC",sans-serif}
main{width:min(100% - 32px,1040px);margin:0 auto;padding-bottom:48px}
header,nav{display:flex;align-items:center;justify-content:space-between;gap:8px}header{padding:19px 0;border-bottom:1px solid var(--line)}
strong{letter-spacing:-.5px}header i{color:var(--blue);font:900 18px system-ui;letter-spacing:-1px;margin-right:8px}
nav{border-radius:24px;background:var(--panel);padding:4px;gap:0}
button,a{font-family:inherit;font-weight:600;line-height:1.5;font-size:14px;color:var(--ink);cursor:pointer;text-decoration:none}
button{background:transparent;border:0;border-radius:24px;padding:7px 16px}button[aria-pressed=true]{background:var(--ink);color:var(--bg)}
a,.accent{color:var(--blue);font-weight:600}h1,h2,p{margin:0}h1{font-size:clamp(26px,4.9vw,46px);letter-spacing:-1px;line-height:1.22;margin:6px 0 12px}
h2{font-size:20px;letter-spacing:-.4px}p{color:var(--sub)}.accent{font-size:13px;margin:24px 0 0}
video,img{display:block;width:100%;aspect-ratio:16/9;border-radius:14px;background:#111722}
video{margin-top:22px;box-shadow:0 9px 26px #11244c18}
.line{display:flex;gap:6px 14px;justify-content:space-between;align-items:center;flex-wrap:wrap;margin:12px 0 23px}
small,figcaption{color:var(--sub);font-size:13px}
.grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:18px}
figure{margin:0}figcaption{padding:8px 0 0}
article{margin-top:22px;background:var(--panel);border-radius:20px;padding:clamp(16px,3vw,30px)}
table{font-size:15px;border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums;margin:10px 0}
th,td{padding:10px 0;text-align:right;border-bottom:1px solid var(--line)}
th:first-child,td:first-child{text-align:left}th{color:var(--sub);font-weight:500}
article p{font-size:14px;margin-top:8px}footer{border-top:1px solid var(--line);padding-top:15px;margin-top:21px}
@media(max-width:640px){.grid{grid-template-columns:1fr;gap:14px}body{font-size:15px}button{padding:6px 12px}video,img{border-radius:10px}}
</style></head><body><main>
<header><strong><i aria-hidden="true">///</i>tandem OS</strong>
<nav aria-label="选择录屏主题"><button id="light">浅色</button><button id="dark">深色</button></nav></header>
<p class="accent">搜索与索引　/　R1</p>
<h1>同名目录换了，旧授权随即失效</h1>
<p>看左侧相册和文件网格。暂停索引后，测试程序换入同名目录。原相册和缩略图消失，重新授权并继续索引后，窗口只列出新目录的两份文件。</p>
<video id="player" controls playsinline muted preload="metadata" aria-label="私有 Wayland 会话实录"></video>
<div class="line"><small>Qt 实录　·　1440 × 810　·　无声</small><a id="save">下载当前视频 ↓</a></div>
<div class="grid">
<figure><img id="expired" alt="目录授权失效，文件列表和相册已清空"><figcaption>01　旧授权失效，暂停期间也会清空结果。</figcaption></figure>
<figure><img id="reselect" alt="重新选择目录后按钮变成重新授权"><figcaption>02　明确选回目录，才能重新授权。</figcaption></figure>
</div>
<article><h2>身份校验增加了多少时间</h2>
<p>在 50 个文件夹里放入 5,000 份测试文稿。两版服务交替运行四轮，表中按轮取中位数，单位为毫秒。</p>
<table><thead><tr><th>操作</th><th>预览二十</th><th>R1</th></tr></thead><tbody>__ROWS__</tbody></table>
<p>每轮先预热 2 次，再测 20 次。P95 表示约 95% 查询在这个时间内返回。新版有一轮 P95 为 70.98 毫秒。测试使用云端 CPU，未启用 OCR 和模型。</p></article>
<article><h2>搜索质量与可见范围</h2>
<p>同时间戳文件替换与权限检查由 4/9 提升到 9/9。延迟抽取测试通过 7/7，目录授权与升级检查通过 13/13。</p>
<p>本机中文 OCR 和 BGE 在 12 张合成文字截图上，原词和改写各有 11 张排首位。6 条无关问题均无返回。自然照片的物体与场景检索仍待验证。</p></article>
<footer><small>Debian 13 · Wayland · 私有 Sway 软件渲染。视频采用 24 fps 编码，重复帧不计作硬件性能证据。此页可离线使用。</small></footer></main>
<script>
const assets=__ASSETS__,byId=id=>document.getElementById(id)
function show(tone){
  const current=assets[tone],v=byId("player"),link=byId("save")
  v.pause(); v.poster=current.expired;v.src=current.clip;v.load()
  for(const key of ["expired","reselect"])byId(key).src=current[key]
  link.href=current.clip;link.download="grant-"+tone+".mp4"
  document.documentElement.dataset.tone=tone
  for(const key of ["light","dark"])byId(key).setAttribute("aria-pressed",String(key===tone))
}
for(const tone of ["light","dark"])byId(tone).onclick=()=>show(tone)
show("light")
</script></body></html>"""
(root / "tandem-search.html").write_text(page.replace("__ROWS__", "".join(rows)).replace(
    "__ASSETS__", json.dumps(assets, separators=(",", ":"))), encoding="utf-8")
