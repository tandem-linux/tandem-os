#!/usr/bin/python3 -IB
"""Verify six local npm archives and reconstruct a pinned Qwen3 GGUF offline."""

import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import tarfile
import tempfile


PACKAGE = "tripilot-model-qwen"
VERSION = "0.1.0-alpha.1"
MODEL = "Qwen3-0.6B-Q4_K_M.gguf"
SIZE = 396_705_472
SHA256 = "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a"
# Exact compressed byte lengths and npm dist.integrity SHA-512 digests.
# First the manifest package, then part-1 through part-5.
PINS = [
    (5715, "8n13QVrHDJ8Lij0ilicRhvGeWm3DtUVGqUHSgkUD6kQmgyniQ6zRpuc30ty4lhwaGd081P3mCBN40T1Gzhdo7Q=="),
    (75559802, "rlpP8nYliuSFp9um7J7q/8K5R/TbEpXdJ6ReyKEVPg+IelZniSBLBGfrJI5OxAr8c/1QCp5k+LBiNjwGZ2yyxw=="),
    (77956934, "XTcxtBOQj7y1IdfxdSCH2EyUYl7S3jCOhjEBA8q2o+ACJtS6fYDctBeMlURovsW2rvyWddVzOZWcBBDpA1vAdQ=="),
    (78486301, "lx9x+rUh36P20bdJup9zqdDIn0S+WQ+npYUb/Xh64Xyu+WFqzQtMeisH2kSE/RSqAF5bMtFa2x5YiIJv4+83MA=="),
    (78499835, "isM9b0BIo5UZRjanMfDEzo+yeLKyDA/jtnTOTML9yKG1zu1x3TRJwHTgQtY4p1AYeS1wa17hFAiqle3KvOutVg=="),
    (75495328, "74RjVXnHI90wyomYBcGQYaxZWKXam0JDa69KIsbzrdt4bLpNhrh0JY9qU2K7Zb+s7jXx2/nWVY8Lwn4AIaPPug=="),
]
NOTICES = ("LICENSE", "NOTICE", "provenance.json")


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def archive(source, index, package):
    size, expected = PINS[index]
    standard = source / f"{package}-{VERSION}.tgz"
    short = source / ("meta.tgz" if index == 0 else f"{package}.tgz")
    matches = [p for p in (standard, short) if os.path.lexists(p)]
    check(len(matches) == 1, f"Expected exactly one archive for {package}")
    # Read the checked compressed bytes once. Parsing this immutable snapshot
    # prevents a concurrent change to an archive between hashing and decoding.
    fd = os.open(matches[0], os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    with os.fdopen(fd, "rb") as src:
        meta = os.fstat(src.fileno())
        check(stat.S_ISREG(meta.st_mode) and meta.st_size == size, f"Invalid archive size or type: {package}")
        snapshot = src.read(size + 1)
    actual = base64.b64encode(hashlib.sha512(snapshot).digest()).decode("ascii")
    check(actual == expected, f"SHA-512 mismatch: {package}")
    return tarfile.open(fileobj=io.BytesIO(snapshot), mode="r|gz")


def verify(source, sink=None):
    full = hashlib.sha256()
    total = 0
    notices = {}
    parts = []
    for index in range(len(PINS)):
        package = PACKAGE if not index else f"{PACKAGE}-part-{index}"
        metadata = None
        found = False
        with archive(source, index, package) as files:
            for entry in files:
                check(entry.isfile(), "Non-regular archive member")
                if entry.name == "package/package.json":
                    metadata = json.load(files.extractfile(entry))
                elif not index and entry.name in {"package/" + n for n in NOTICES}:
                    notices[entry.name.split("/")[1]] = files.extractfile(entry).read()
                elif index and entry.name == "package/artifacts/weights.part":
                    part = parts[index - 1]
                    check(not found and part["npmPackage"] == package and part["npmVersion"] == VERSION
                          and part["name"] == "weights.part" and entry.size == part["bytes"],
                          f"Invalid fragment: {package}")
                    found = True
                    digest = hashlib.sha256()
                    with files.extractfile(entry) as data:
                        while chunk := data.read(1 << 20):
                            total += len(chunk)
                            digest.update(chunk)
                            full.update(chunk)
                            if sink is not None:
                                sink.write(chunk)
                    check(digest.hexdigest() == part["sha256"], f"Fragment SHA-256 mismatch: {package}")
        check(metadata and metadata["name"] == package and metadata["version"] == VERSION
              and metadata["license"] == "Apache-2.0" and not metadata.get("scripts"),
              f"Unexpected package metadata: {package}")
        if index:
            check(found, f"Missing payload: {package}")
        else:
            check(set(notices) == set(NOTICES), "Missing attribution or provenance")
            manifest = json.loads(notices["provenance.json"])
            model = manifest["model"]
            parts = model["parts"]
            check(manifest["package"] == PACKAGE and manifest["version"] == VERSION
                  and len(parts) == 5 and model["sha256"] == SHA256 and model["bytes"] == SIZE,
                  "Unexpected model manifest")
        print(f"PASS {package} SHA-512" + (" and payload SHA-256" if index else ""))
    check(total == SIZE and full.hexdigest() == SHA256, "GGUF size or full SHA-256 mismatch")
    print(f"PASS {MODEL} {total} bytes SHA-256 {SHA256}")
    return notices


def prepare(source, destination):
    parent = destination.parent.resolve(strict=True)
    target = parent / destination.name
    check(destination.name not in ("", ".", "..") and not target.is_relative_to(source),
          "Choose a new directory outside the archive cache")
    check(not os.path.lexists(target), "Output already exists")
    with tempfile.TemporaryDirectory(dir=parent, prefix=".qwen-stage-") as name:
        stage = Path(name)
        with (stage / MODEL).open("xb") as sink:
            notices = verify(source, sink)
        for item, data in notices.items():
            (stage / item).write_bytes(data)
        # Reserve a new directory exclusively, then publish the GGUF last.
        target.mkdir(mode=0o700)
        for item in (*NOTICES, MODEL):
            os.link(stage / item, target / item)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--archives", required=True, type=Path, help="Directory with all six local .tgz files")
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--check", action="store_true", help="Verify without writing a model")
    action.add_argument("--output", type=Path, help="New directory outside the input cache")
    args = parser.parse_args()
    os.umask(0o077)
    try:
        source = args.archives.resolve(strict=True)
        check(source.is_dir(), "Archive cache is not a directory")
        if args.check:
            verify(source)
        else:
            prepare(source, args.output)
    except (OSError, tarfile.TarError, ValueError, KeyError, TypeError) as exc:
        parser.exit(1, f"Verification failed: {exc}\n")


if __name__ == "__main__":
    main()
