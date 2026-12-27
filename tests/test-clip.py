"""Compare split projections against the pinned joint model using CPU ONNX Runtime."""
import argparse
import hashlib
from pathlib import Path

import numpy as np
import onnxruntime as ort


def session(model):
    config = ort.SessionOptions()
    config.intra_op_num_threads = 1
    config.inter_op_num_threads = 1
    config.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
    return ort.InferenceSession(str(model), sess_options=config, providers=["CPUExecutionProvider"])


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("split", type=Path)
    args = cli.parse_args()
    with args.source.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if digest != "a2c2849329eafb24100acec5a9421a39f8cb445296444c5c98855b69e5e7a751":
        cli.error("Unexpected model")
    vocab = (args.split / "vocab.txt").read_bytes()
    if hashlib.sha256(vocab).hexdigest() != "45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c":
        cli.error("Unexpected vocabulary")
    # Match QFile::readLine. Unicode splitlines() treats a character in the
    # vocabulary as an extra newline and shifts most Chinese token IDs.
    words = vocab.decode("utf-8").split("\n")
    assert [words[i] for i in (101, 102, 671, 4344, 4638)] == ["[CLS]", "[SEP]", "一", "猫", "的"]
    print("PASS Chinese WordPiece token IDs")
    joint = session(args.source)
    text = session(args.split / "text.onnx")
    vision = session(args.split / "vision.onnx")
    rng = np.random.default_rng(12345)
    for size in [3, 12, 52]:
        ids = rng.integers(103, 20000, (1, size), dtype=np.int64)
        ids[0, 0], ids[0, -1] = 101, 102
        words = dict(input_ids=ids, attention_mask=np.ones_like(ids))
        pixels = dict(pixel_values=rng.uniform(-1.5, 1.5, (1, 3, 224, 224)).astype(np.float32))
        original = joint.run(["text_embeds", "image_embeds"], {**words, **pixels})
        for name, result, expected in (("text", text.run(None, words)[0], original[0]),
                                       ("vision", vision.run(None, pixels)[0], original[1])):
            assert result.shape == expected.shape == (1, 512)
            assert np.isfinite(result).all() and np.linalg.norm(result) > 0
            np.testing.assert_allclose(result, expected, atol=1e-6, rtol=1e-6)
            print("PASS", size, name, "max absolute error", np.max(np.abs(result-expected)))


if __name__ == "__main__":
    main()
