"""Stage a local upgrade in a throwaway tree, never inside a live guest."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parents[1]
SOURCE = HERE.parent / "tandem-os/apps/desktop"
BASE_SHA256 = "a3bcda11d22dfddc694fb2f176d8142fac19e17d8263d1122e031eb9886ada06"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sync(src, dest):
    rel = src.relative_to(SOURCE)
    if (not re.fullmatch(r"qml/(?:[\w-]+/)*[\w-]+\.(?:qml|js|svg)|tools/[\w-]+(?:\.(?:py|mjs|sh))?", rel.as_posix())
            or not src.is_file() or src.resolve() != src):
        raise ValueError(f"Not a supported workspace file: {rel}")
    target = dest / rel
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, target)
    target.chmod(0o755 if rel.parts[0] == "tools" else 0o644)
    return f"{digest(target)}  {rel.as_posix()}\n"


def inbox_payload(app, out):
    native = Path(os.environ["TANDEM_LAB_NATIVE"])
    if (native.parent != out.parent or not native.name.startswith("native-")
            or native.resolve() != native):
        raise ValueError("Use a native payload from tests/lab-native.sh")
    subprocess.run(["sha256sum", "-c", "--quiet", native / "bin.sha256"], cwd=native, check=True)
    subprocess.run(["sha256sum", "-c", "--quiet", native / "source.sha256"],
                   cwd=SOURCE.parents[1], check=True)
    for name in ("tandem-os", "tandem-indexd"):
        shutil.copyfile(native / name, app / name)
        (app / name).chmod(0o755)
        yield f"{digest(app / name)}  {name}\n"
    for name in ("INBOX.md", "check_inbox.py", "inbox.py",
                 "MARKDOWN_TASKS.md", "test_markdown_tasks.py", "markdown_tasks.py"):
        rel = "sdk/python/" + name
        src = HERE.parent / "aci" / rel
        if src.resolve() != src:
            raise ValueError("Expected a regular SDK file")
        shutil.copyfile(src, app / rel)
        (app / rel).chmod(0o644)
        yield f"{digest(app / rel)}  {rel}\n"


def main(base, out, files):
    original = base / "tandem-desktop-vm.deb"
    if os.geteuid() == 0 or digest(original) != BASE_SHA256:
        raise SystemExit("Run unprivileged with the pinned Debian candidate package.")
    current = subprocess.check_output(["dpkg-deb", "-f", original, "Version"], text=True).strip()
    version = f"{current}+lab{time.time_ns()}"
    manifest = []
    with tempfile.TemporaryDirectory(prefix="tandem-pkg-") as folder:
        subprocess.run(["dpkg-deb", "-x", original, folder], check=True)
        app = Path(folder) / "opt/tandem"
        for name in files:
            if name == "qml/":
                # Only replace the QML subdirectory in this throwaway extraction.
                shutil.rmtree(app / "qml")
                for src in sorted((SOURCE / "qml").rglob("*")):
                    if src.is_symlink():
                        raise ValueError(f"Unexpected link: {src}")
                    if src.is_file():
                        manifest.append(sync(src, app))
                        (app / src.relative_to(SOURCE)).parent.chmod(0o755)
            else:
                manifest.append(sync(SOURCE / name, app))
        if os.environ.get("TANDEM_LAB_NATIVE"):
            manifest.extend(inbox_payload(app, out))
        if not manifest or not (app / "qml/Main.qml").is_file():
            raise ValueError("No desktop to package")
        (out / "patch.sha256").write_text("".join(manifest))
        subprocess.run(["bash", HERE / "package.sh", app, version, out / "update.deb"], check=True)
    print(f"{version}: {len(manifest)} workspace files, sha256={digest(out / 'update.deb')}")


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3:])
