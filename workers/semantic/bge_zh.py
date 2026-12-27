#!/usr/bin/env python3
"""Provision a pinned, quantized Chinese BGE model from a data-only npm archive.

No npm installation, JavaScript execution or provider credentials. The network
is used only with the explicit --download flag. Never overwrite an encoder.
"""
import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import urllib.request

PACKAGE = "@lemoncat7/dsh-companions-bge-small-zh"
VERSION = "1.0.0"
URL = f"https://registry.npmjs.org/{PACKAGE}/-/dsh-companions-bge-small-zh-{VERSION}.tgz"
INTEGRITY = "eP8YLZQKd9cWGXOq9EKVXyWJdQ+V1wHw+lhYXcr3vs5rFDLH3vGkzISGzdP5IMaZEtpMFhJvxKYxuwHJxwxegg=="
ARCHIVE_SIZE = 16_379_728
REVISION = "75c43b069aac4d136ba6bc1122f995fedcfd2781"
ONNX_SHA256 = "15b717c382bcb518ba457b93ea6850ede7f4f1cd8937454aa06972366cd19bcc"
TOKENIZER_SHA256 = "48cea5d44424912a6fd1ea647bf4fe50b55ab8b1e5879c3275f80e339e8fae26"
VOCAB_SHA256 = "45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c"
NOTICES = ("LICENSE", "LICENSE-APACHE-2.0", "NOTICE", "model-manifest.json")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        raise ValueError("Unexpected registry redirect")


def extract(raw):
    if len(raw) != ARCHIVE_SIZE or hashlib.sha512(raw).digest() != base64.b64decode(INTEGRITY):
        raise ValueError("Archive does not match the pinned npm integrity")
    wanted = {*NOTICES, "model.onnx", "tokenizer.json"}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
        contents = {}
        for item in archive:
            name = item.name.removeprefix("package/")
            if name not in wanted:
                continue
            if (not item.isfile() or item.name != "package/" + name or name in contents
                    or item.size > 24_010_842):
                raise ValueError("Invalid model archive member")
            contents[name] = archive.extractfile(item).read()
    if set(contents) != wanted:
        raise ValueError("Missing model or attribution files")
    if (hashlib.sha256(contents["model.onnx"]).hexdigest() != ONNX_SHA256
            or hashlib.sha256(contents["tokenizer.json"]).hexdigest() != TOKENIZER_SHA256):
        raise ValueError("Unexpected model or tokenizer")
    manifest = json.loads(contents["model-manifest.json"])
    if manifest["revision"] != REVISION or manifest["repository"] != "Xenova/bge-small-zh-v1.5":
        raise ValueError("Unexpected upstream revision")
    tokenizer = json.loads(contents.pop("tokenizer.json"))["model"]
    indices = tokenizer["vocab"]
    if tokenizer["type"] != "WordPiece" or sorted(indices.values()) != list(range(21128)):
        raise ValueError("Incompatible tokenizer")
    vocab = ("\n".join(sorted(indices, key=indices.get)) + "\n").encode("utf-8")
    if hashlib.sha256(vocab).hexdigest() != VOCAB_SHA256:
        raise ValueError("Incorrect token order")
    contents["vocab.txt"] = vocab
    contents["NOTICE"] += (f"\nTandem conversion: {PACKAGE}@{VERSION}.\n"
                           "Derived vocab.txt from tokenizer.json in token ID order. "
                           "Model bytes unchanged.\n").encode()
    return contents


def provision(root, contents):
    destination = root / "text"
    destination.mkdir(mode=0o700, parents=True, exist_ok=False)
    # Create the final name only once all bytes are written. Never replace
    # an existing file. model.onnx is the final readiness signal for indexd.
    for name in (*NOTICES, "vocab.txt", "model.onnx"):
        with tempfile.NamedTemporaryFile(dir=destination) as out:
            out.write(contents[name])
            out.flush()
            os.link(out.name, destination / name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--archive", type=Path, help="Existing trusted pinned .tgz, work offline")
    source.add_argument("--download", action="store_true", help="Fetch the pinned public npm archive")
    parser.add_argument("root", type=Path, help="Model root that does not yet contain text/")
    args = parser.parse_args()
    os.umask(0o077)
    if os.path.lexists(args.root / "text"):
        parser.error("Refusing to overwrite an existing text/ encoder")
    try:
        stream = (urllib.request.build_opener(NoRedirect()).open(URL, timeout=40)
                  if args.download else args.archive.open("rb"))
        with stream:
            raw = stream.read(ARCHIVE_SIZE + 1)
        provision(args.root, extract(raw))
    except (OSError, ValueError, tarfile.TarError) as exc:
        parser.error(str(exc))
    print(json.dumps({"model": "BAAI/bge-small-zh-v1.5", "revision": REVISION,
                      "model_sha256": ONNX_SHA256, "vocab_sha256": VOCAB_SHA256}))


if __name__ == "__main__":
    main()
