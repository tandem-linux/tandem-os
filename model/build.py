#!/usr/bin/env python3
"""Build the optional, offline Debian 13 amd64 model tree from fixed artifacts."""
import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
NODE = "node-v24.22.3-linux-x64"
NODE_TAR_SHA256 = "4f2b175a6d53a5c617a80dba2676238a0688cef28c6da4eba35c7d844e66fcfb"


def digest(path, algorithm="sha256"):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, algorithm).hexdigest()


def fetch(url):
    return subprocess.check_output(["curl", "-q", "--proto", "=https", "-fsSL", "--retry", "2",
                                    "--connect-timeout", "12", "--max-time", "600", url])


def artifact(url, target, expected, network, algorithm="sha256"):
    if not target.exists():
        if not network:
            raise FileNotFoundError(f"Missing offline file: {target}")
        raw = fetch(url)
        if hashlib.new(algorithm, raw).hexdigest() != expected:
            raise ValueError(f"Downloaded artifact differs from its pin: {url}")
        target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(raw)
    if target.is_symlink() or not target.is_file() or digest(target, algorithm) != expected:
        raise ValueError(f"Unexpected cached file: {target}")
    return target


def wheels(cache, dest, network):
    source = cache / "wheelhouse-313"
    existing = {digest(p): p for p in source.glob("*.whl") if not p.is_symlink()}
    lock = HERE / "requirements.lock"
    dest.mkdir()
    shutil.copyfile(lock, dest / lock.name)

    def copy(line):
        package, sha = line.split(" --hash=sha256:")
        path = existing.get(sha)
        if path is None:
            if not network:
                raise FileNotFoundError(f"Missing wheel: {package}")
            name, version = package.split("==")
            meta = json.loads(fetch(f"https://pypi.org/pypi/{name}/{version}/json"))
            wheel = next(item for item in meta["urls"] if item["digests"]["sha256"] == sha)
            filename = wheel["filename"]
            if (not wheel["url"].startswith("https://files.pythonhosted.org/")
                    or Path(filename).name != filename or not filename.endswith(".whl")):
                raise ValueError(f"Invalid wheel for {name}")
            path = artifact(wheel["url"], source / filename, sha, network)
        shutil.copyfile(path, dest / path.name)

    with ThreadPoolExecutor(6) as pool:
        list(pool.map(copy, lock.read_text().splitlines()))


def weights(source, cache, target, network):
    recipe = runpy.run_path(str(source / "prepare.py"))
    parts = cache / "qwen3-parts"
    version = recipe["VERSION"]

    def download(index):
        name = recipe["PACKAGE"] + (f"-part-{index}" if index else "")
        filename = f"{name}-{version}.tgz"
        sha = base64.b64decode(recipe["PINS"][index][1]).hex()
        artifact(f"https://registry.npmjs.org/{name}/-/{filename}", parts / filename,
                 sha, network, "sha512")

    with ThreadPoolExecutor(4) as pool:
        list(pool.map(download, range(len(recipe["PINS"]))))
    recipe["prepare"](parts.resolve(), target)


def runtime(source, cache, target, scratch, network):
    basename = NODE + ".tar.xz"
    archive = artifact("https://nodejs.org/dist/v24.22.3/" + basename,
                       cache / basename, NODE_TAR_SHA256, network)
    subprocess.run(["tar", "-xJf", archive, "-C", scratch], check=True)
    node = scratch / NODE / "bin"
    (target / "node/bin").mkdir(parents=True)
    shutil.copy(node / "node", target / "node/bin/node")
    shutil.copyfile(node.parent / "LICENSE", target / "node/LICENSE")
    model = target / "tandem-qwen3"
    # Keep the model's upstream LICENSE intact beside the worker's notice.
    for name in ("package.json", "package-lock.json", "LICENSE-tandem"):
        shutil.copyfile(source / name, model / name)
    packages = json.loads((model / "package-lock.json").read_text())["packages"]
    # npm ci accepts integrity-addressed package data offline. No registry
    # metadata, credentials or shared user cache are needed during install.
    blobs = scratch / "npm/_cacache/content-v2/sha512"
    required = {}
    for name, package in packages.items():
        if not name or package.get("optional"):
            continue
        url = package["resolved"]
        if not url.startswith("https://registry.npmjs.org/") or not package["integrity"].startswith("sha512-"):
            raise ValueError(f"Unexpected npm dependency source for {name}")
        sha = base64.b64decode(package["integrity"][7:]).hex()
        required[sha] = url

    def cache_blob(item):
        sha, url = item
        tarball = cache / "qwen3-llama-cache" / (hashlib.sha256(url.encode()).hexdigest() + ".tgz")
        artifact(url, tarball, sha, network, "sha512")
        dest = blobs / sha[:2] / sha[2:4] / sha[4:]
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(tarball, dest)

    with ThreadPoolExecutor(8) as pool:
        list(pool.map(cache_blob, required.items()))
    env = {"PATH": f"{node}:/usr/bin:/bin", "HOME": str(scratch), "LANG": "C.UTF-8"}
    subprocess.run([node / "npm", "ci", "--cache", scratch / "npm", "--ignore-scripts",
                    "--offline", "--omit=optional", "--no-audit", "--no-fund"],
                   env=env, cwd=model, check=True)
    print("PASS npm SHA-512 and offline installation", len(required))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path, help="tandem-os source directory")
    parser.add_argument("--cache", required=True, type=Path, help="local model archive cache")
    parser.add_argument("--output", required=True, type=Path, help="new directory on a Linux filesystem")
    parser.add_argument("--download", action="store_true", help="fetch missing pinned files from public registries")
    args = parser.parse_args()
    os.umask(0o077)
    source = args.source.resolve(strict=True) / "workers/wish-model"
    cache = args.cache.resolve()
    output = args.output.absolute()
    if os.path.lexists(output):
        parser.error("The output path already exists")
    with tempfile.TemporaryDirectory(prefix="tandem-model-", dir=output.parent) as tmp:
        work = Path(tmp)
        stage = work / "debian13"
        stage.mkdir()
        weights(source, cache, stage / "tandem-qwen3", args.download)
        runtime(source, cache, stage, work, args.download)
        wheels(cache, stage / "wheelhouse", args.download)
        files = [p for p in stage.rglob("*") if p.is_file() and not p.is_symlink()]
        with (stage / "SHA256SUMS").open("x") as checksums:
            for path in sorted(files, key=lambda p: p.as_posix()):
                print(f"{digest(path)}  {path.relative_to(stage)}", file=checksums)
        subprocess.run(["chmod", "-R", "u+rwX,go+rX,go-w", stage], check=True)
        stage.rename(output)
        print("PASS offline tree", output, len(files), "verified files")


if __name__ == "__main__":
    main()
