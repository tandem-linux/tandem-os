#!/usr/bin/env python3
"""Build an offline, side-by-side desktop update for the verified preview 20 archive."""
import argparse
import hashlib
import io
import os
from pathlib import Path, PurePosixPath
import sys
import tarfile
import zipfile

BASE = "tandem-os-4.1-preview20-linux-x86_64"
SIZE = 49418037
SHA256 = "bce1e3dfcb12c67a69f2ff04e5f1e9d0e461be7cba51f015d8f04772a141e8b0"
# The payload can replace only these known files.
FILES = ("tandem-os", "tandem-indexd", "qml/DiskView.qml", "qml/FileManager.qml", "qml/FileSidebar.qml",
         "qml/FileSheets.qml", "qml/Finder.qml", "qml/Widgets.qml", "qml/WishStore.qml",
         "qml/Main.qml", "qml/WindowReview.qml", "AGENT.md", "SERVICES.md",
         "qml/ControlPanel.qml", "qml/DeviceSettings.qml", "qml/MenuBar.qml",
         "qml/SettingsPane.qml", "qml/LocalAgent.qml", "qml/DesktopMenu.qml",
         "SYSTEM.md", "INDEX.md", "SEMANTIC.md", "ROADMAP.md", "README.md", "run.sh")


def build(output):
    root = Path(__file__).resolve().parents[1]
    members = {"__main__.py": Path(__file__)}
    for name in FILES:
        folder = "docs" if name in {"ROADMAP.md", "AGENT.md", "SERVICES.md"} else "apps/desktop"
        members["overlay/" + name] = root / folder / name
    with zipfile.ZipFile(output, "x") as archive:
        for name, path in members.items():
            if path.is_symlink() or not path.is_file():
                raise ValueError(path)
            info = zipfile.ZipInfo(name)
            info.external_attr = 0o100644 << 16
            archive.writestr(info, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    print(hashlib.sha256(output.read_bytes()).hexdigest(), output.name)


def assemble(base, dest):
    if base.is_symlink() or not base.is_file():
        raise ValueError("请指定原始 preview20 便携包文件。")
    if base.stat().st_size != SIZE:
        raise ValueError("便携包大小与 preview20 不一致。")
    data = base.read_bytes()
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("便携包的 SHA-256 与 preview20 不一致。")
    # Parse exactly the verified bytes. Never run programs from either archive.
    with zipfile.ZipFile(sys.argv[0]) as update, tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as original:
        files = {name: update.read("overlay/" + name) for name in FILES}
        members = {}
        for entry in original:
            name = PurePosixPath(entry.name).relative_to(BASE)
            if name.is_absolute() or ".." in name.parts or name in members:
                raise ValueError(entry.name)
            if not (entry.isreg() or entry.isdir()):
                raise ValueError(entry.name)
            members[name] = entry
        if not all(members[PurePosixPath(name)].isreg() for name in FILES):
            raise ValueError("预览包缺少基础文件。")
        # mkdir is exclusive, including when dest is a symlink. Leave the
        # original tree untouched. The launcher is created last.
        dest.mkdir(mode=0o700)
        for name, entry in sorted(members.items(), key=lambda row: (row[0].as_posix() == "run.sh", row[0])):
            target = dest / name
            if entry.isdir():
                if name.parts:
                    target.mkdir(mode=0o700)
                continue
            content = files.get(name.as_posix())
            if content is None:
                with original.extractfile(entry) as handle:
                    content = handle.read()
            with target.open("xb") as handle:
                handle.write(content)
                os.fchmod(handle.fileno(), 0o700 if entry.mode & 0o111 else 0o600)
    print("已在新目录中生成桌面", dest)
    print("请在独立 Wayland 会话使用 TANDEM_INDEX_MODE=embedded ./run.sh --offline")
    print("仅有路径的旧配置需重新选择目录，连接后台服务时须同步升级。首次试用可加 --fresh，使用临时索引。")


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    if zipfile.is_zipfile(sys.argv[0]):
        parser.add_argument("archive", type=Path, nargs="?", default=Path(BASE + ".tar.gz"))
        parser.add_argument("destination", type=Path, nargs="?", default=Path("tandem-images-r4"))
        args = parser.parse_args()
        try:
            assemble(args.archive, args.destination)
        except FileExistsError:
            parser.exit(1, "目标已存在，请使用新目录。\n")
        except (OSError, ValueError, zipfile.BadZipFile) as err:
            parser.exit(1, str(err) + "\n")
    else:
        parser.add_argument("output", type=Path)
        build(parser.parse_args().output)
