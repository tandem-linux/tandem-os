"""Recreate seven local-only photo queries from a pinned scikit-image wheel, offline."""
import argparse
import ast
import base64
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import zipfile


# The wheel is a data archive. Its platform tag does not constrain the host.
WHEEL = {
    "record": "https://pypi.org/pypi/scikit-image/0.25.2/json",
    "package": "scikit-image",
    "version": "0.25.2",
    "filename": "scikit_image-0.25.2-cp313-cp313-win_amd64.whl",
    "size": 12885116,
    "url": ("https://files.pythonhosted.org/packages/8a/97/"
            "5fcf332e1753831abb99a2525180d3fb0d70918d461ebda9873f66dcc12f/"
            "scikit_image-0.25.2-cp313-cp313-win_amd64.whl"),
    "sha256": "64785a8acefee460ec49a354706db0b09d1f325674107d7fa3eadb663fb56d6f",
}
DIST = "scikit_image-0.25.2.dist-info"
MANIFEST_SHA256 = "bc7bd1c56c916af99abf2e89503b0120c958073bc9592b77c7d4140bac148fd6"

# Order and queries were fixed by visual inspection before running the model.
PHOTOS = (
    ("coffee.png", "碟子上放着一杯咖啡，旁边有一把勺子",
     "cc02f8ca188b167c775a7101b5d767d1e71792cf762c33d6fa15a4599b5a8de7"),
    ("chelsea.png", "一只猫的脸部特写",
     "596aa1e7cb875eb79f437e310381d26b338a81c2da23439704a73c4651e8c4bb"),
    ("rocket.jpg", "发射台上竖立着一枚火箭",
     "c2dd0de7c538df8d111e479619b129464d0269d0ae5fd18ca91d33a7fdfea95c"),
    ("grass.png", "地面长满了茂密的小草",
     "b6b6022426b38936c43a4ac09635cd78af074e90f42ffa8227ac8b7452d39f89"),
    ("brick.png", "一面由砖块砌成的墙",
     "7966caf324f6ba843118d98f7a07746d22f6a343430add0233eca5f6eaaa8fcf"),
    ("hubble_deep_field.jpg", "深空中密布着许多遥远的星系",
     "3a19c5dd8a927a9334bb1229a6d63711b1c0c767fb27e2286e7c84a3e2c2f5f4"),
    ("gravel.png", "地面铺着许多小石子",
     "c48615b451bf1e606fbd72c0aa9f8cc0f068ab7111ef7d93bb9b0f2586440c12"),
)
README = f"""本地图片检索验收样本
仅用于一次性离线测试。请勿收入成品镜像或提交仓库。

索引范围仅选 images 目录。关闭 OCR，用 manifest.json 的 query 逐项查询，预期首选项为同条目的 file。
清单及说明请留在索引范围之外。查询来自人工目检，已在模型测试前固定。
共七个不同场景，图像字节与 scikit-image 0.25.2 官方 wheel 相同，文件仅重新编号。
前两项、草地、砖墙和碎石的来源标注为 CC0。火箭与哈勃深空图由包内说明标为公有领域。
具体出处见 sources/image-notices.txt，包许可原文见 sources/LICENSE.txt。
wheel 来源与 PyPI SHA-256 见 sources/pypi-wheel.json。
逐图 SHA-256 已核对包内 RECORD 和 skimage/data/_registry.py。

清单 SHA-256  {MANIFEST_SHA256}
"""


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


def fixtures(archive):
    # Read the attribution docstrings as syntax only. Never import wheel code.
    module = ast.parse(archive.read("skimage/data/_fetchers.py"))
    docs = {fn.name: fn for fn in module.body if isinstance(fn, ast.FunctionDef)}
    records = {path: (digest, size) for path, digest, size in
               csv.reader(io.StringIO(archive.read(f"{DIST}/RECORD").decode()))}
    registry = dict(re.findall(r'"data/([^"]+)": "([0-9a-f]{64})"',
                               archive.read("skimage/data/_registry.py").decode()))
    payload = {"README.txt": README.encode(), "sources/pypi-wheel.json": json_bytes(WHEEL),
               "sources/LICENSE.txt": archive.read(f"{DIST}/LICENSE.txt")}
    manifest, notices = [], []
    for number, (original, query, expected) in enumerate(PHOTOS, 1):
        path = f"skimage/data/{original}"
        name = f"{number:02d}{Path(original).suffix}"
        data = archive.read(path)
        sha = hashlib.sha256(data)
        record = "sha256=" + base64.urlsafe_b64encode(sha.digest()).decode().rstrip("=")
        if (sha.hexdigest() != expected or registry.get(original) != expected
                or records.get(path) != (record, str(len(data)))):
            raise ValueError(f"Image checksum mismatch for {original}")
        fn = docs[Path(original).stem]
        notices.append(f"{name}    {path}\nSource and license notes from skimage/data/_fetchers.py, "
                       f"line {fn.lineno}, {fn.name}()\n\n{ast.get_docstring(fn)}\n")
        payload[f"images/{name}"] = data
        manifest.append({"file": name, "original": original, "query": query, "sha256": expected})
    payload["sources/image-notices.txt"] = "\n\n".join(notices).encode()
    payload["manifest.json"] = json_bytes(manifest)
    if hashlib.sha256(payload["manifest.json"]).hexdigest() != MANIFEST_SHA256:
        raise ValueError("Photo manifest changed")
    return payload


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("wheel", type=Path, help=WHEEL["filename"])
    cli.add_argument("output", type=Path, help="New local test directory outside the image")
    args = cli.parse_args()
    try:
        with args.wheel.open("rb") as stream:
            data = stream.read(WHEEL["size"] + 1)
        if len(data) != WHEEL["size"] or hashlib.sha256(data).hexdigest() != WHEEL["sha256"]:
            cli.error("Expected the exact PyPI wheel " + WHEEL["filename"])
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            payload = fixtures(archive)
        # Validate everything before creating output. Publish the manifest last.
        args.output.mkdir(mode=0o700)
        (args.output / "sources").mkdir()
        (args.output / "images").mkdir()
        for name, content in payload.items():
            with (args.output / name).open("xb") as target:
                target.write(content)
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        cli.error(str(exc))
    print(MANIFEST_SHA256, args.output / "manifest.json")


if __name__ == "__main__":
    main()
