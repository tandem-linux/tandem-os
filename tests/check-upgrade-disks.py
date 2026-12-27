"""Read the final lab disks offline. No guest agent, mount, root, or VM launch."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path("/mnt/h/tandem-linux")
OLD = ROOT/"vm-rename/debian13-20261227-184916-D0AKNl"
NEW = ROOT/"vm-preview/debian13-20261227-190259-tBHRBg"
BASE = OLD/"tandem.qcow2"


def require(ok, what):
    if not ok:
        raise ValueError(what)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def reference(folder, expected):
    package = folder/"tandem-desktop-vm.deb"
    require(digest(package) == expected, f"Package changed: {package}")
    files = {}
    with subprocess.Popen(["dpkg-deb", "--fsys-tarfile", package], stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            for obj in archive:
                if obj.isfile():
                    require(re.fullmatch(r"\./opt/tandem/[-a-zA-Z0-9_./]+", obj.name) and
                            ".." not in Path(obj.name).parts, obj.name)
                    files[obj.name[1:]] = hashlib.sha256(archive.extractfile(obj).read()).digest()
        proc.stdout.read()
        require(proc.wait() == 0 and "/opt/tandem/tandem-os" in files, "Desktop not found")
    version = subprocess.check_output(["dpkg-deb", "-f", package, "Version"], text=True).strip()
    return version, files


def inspect(root, label, directory, release):
    disk = directory/"session.qcow2"
    require(directory.parent == root and re.fullmatch(r"(original|upgrade-[-a-z0-9_]+)", directory.name)
            and disk.resolve(strict=True) == disk, f"Unexpected test disk: {disk}")
    meta = json.loads(subprocess.check_output(["qemu-img", "info", "-f", "qcow2", "--output=json", disk]))
    require(meta["backing-filename"] == str(BASE) and meta["backing-filename-format"] == "qcow2"
            and meta["virtual-size"] == 8*1024**3, "Expected a lab overlay")
    subprocess.run(["qemu-img", "check", "-q", "-f", "qcow2", disk], check=True)
    # image.sh places the ext4 root at sector 2048. Convert just the partition
    # into a temporary sparse file. debugfs opens it read-only by default.
    with tempfile.TemporaryDirectory(prefix="td-inspect-", dir="/var/tmp") as tmp:
        raw = Path(tmp)/"partition.raw"
        opts = f"driver=raw,offset=1048576,file.driver=qcow2,file.file.driver=file,file.file.filename={disk}"
        subprocess.run(["qemu-img", "convert", "--image-opts", opts, "-O", "raw", "-S", "64k", raw],
                       check=True)

        def read(name):
            result = subprocess.run(["debugfs", "-R", "cat "+name, raw], capture_output=True, check=True)
            require(len(result.stderr.splitlines()) == 1, f"{name}: {result.stderr!r}")
            return result.stdout

        version, files = release
        status = read("/var/lib/dpkg/status").decode().split("\n\n")
        row, = (r for r in status if r.startswith("Package: tandem-desktop-vm\n"))
        want = "install ok " + ("half-configured" if label == "failed" else "installed")
        require("Status: "+want in row.splitlines() and "Version: "+version in row.splitlines(), row)
        if label == "failed":
            script = read("/var/lib/dpkg/info/tandem-desktop-vm.postinst")
            require(b"TANDEM_LAB_POSTINST_FAILURE" in script and b"exit 41" in script,
                    "Expected the deliberately failing lab fixture")
        for filename, checksum in files.items():
            require(hashlib.sha256(read(filename)).digest() == checksum, f"{label}: {filename}")
        require(read("/home/tandem/Documents/before-upgrade.txt") == b"original marker\n",
                "Missing pre-upgrade document")
        if label == "after":
            require(read("/home/tandem/Documents/after-upgrade.txt") == b"newer marker\n",
                    "Missing post-upgrade document")
        print(f"PASS {label}: {version}, {want}, {len(files)} regular files match the reference .deb",
              flush=True)


def main(root):
    require(os.geteuid() != 0 and root.resolve(strict=True) == root and
            root.parent == ROOT/"vm-tests" and re.fullmatch(r"upgrade-[a-zA-Z0-9-]+", root.name),
            "Run as the ordinary WSL user with an absolute lab-upgrade.sh result directory")
    require((root/"lab.log").read_text().rstrip().endswith(
        "PASS: isolated upgrade, refused live changes, failed staging, rollback and roll-forward."),
        "Wait for a successful lab run")
    require(digest(BASE) == "6db9d1364e18296d446bc1d19e046499c5ab3fa8e0fb3b317f2b4c65b23fd47f",
            "Unexpected base image")
    old = reference(OLD, "77cab975a3065356bcdd910b0cdcb30a29538c5448362c84220d86a7f1477e46")
    new = reference(NEW, "d482aa8cb3a4d61d286f7408ed32d300d03ff38f968a916d1cdfc8ed56f04bef")
    failed, = re.findall(r"^Private trial disk: (.+)$", (root/"install-failure.log").read_text(), re.M)
    pair, = json.loads((root/"rolled-forward.history.json").read_text())["pairs"]
    inspect(root, "before", Path(pair["before"]["path"]), old)
    inspect(root, "failed", Path(failed), new)
    inspect(root, "after", Path(pair["after"]["path"]), new)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
