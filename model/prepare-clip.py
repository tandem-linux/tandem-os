#!/usr/bin/env python3
"""Split one pinned Chinese-CLIP graph offline. No source code or weights are fetched."""
import argparse
import hashlib
from pathlib import Path
import tempfile

import onnx


REVISION = "f26904860903e70e050b8f48255e5f48401816e9"
SOURCE = f"https://huggingface.co/Xenova/chinese-clip-vit-base-patch16/blob/{REVISION}/onnx/model_quantized.onnx"
DIGEST = "a2c2849329eafb24100acec5a9421a39f8cb445296444c5c98855b69e5e7a751"


def split(source, name, inputs, output):
    # Retain the original projection and normalization, without the joint
    # image/text logit computation. The verified graph is topologically sorted.
    required = {output}
    nodes = []
    for node in reversed(source.graph.node):
        if required.intersection(node.output):
            required.update(node.input)
            nodes.append(node)
    graph = onnx.ModelProto()
    graph.ir_version = source.ir_version
    graph.opset_import.extend(source.opset_import)
    graph.graph.name = name
    graph.graph.node.extend(reversed(nodes))
    graph.graph.initializer.extend(x for x in source.graph.initializer if x.name in required)
    graph.graph.input.extend(x for x in source.graph.input if x.name in required)
    graph.graph.output.extend(x for x in source.graph.output if x.name == output)
    if [x.name for x in graph.graph.input] != inputs or len(graph.graph.output) != 1:
        raise ValueError(f"Unexpected {name} projection interface")
    onnx.checker.check_model(graph)
    return graph.SerializeToString(deterministic=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path, help="Local model_quantized.onnx")
    parser.add_argument("--vocab", type=Path, required=True, help="Local Chinese-CLIP vocab.txt")
    parser.add_argument("output", type=Path, help="New directory for the two projected encoders")
    args = parser.parse_args()
    if args.output.exists() or args.output.is_symlink():
        parser.error("Refusing to replace an existing model directory")
    if args.model.stat().st_size != 190842404:
        parser.error("Unexpected source model size")
    raw = args.model.read_bytes()
    if hashlib.sha256(raw).hexdigest() != DIGEST:
        parser.error("Unexpected source model digest")
    vocab = args.vocab.read_bytes()
    if hashlib.sha256(vocab).hexdigest() != "45bbac6b341c319adc98a532532882e91a9cefc0329aa57bac9ae761c27b291c":
        parser.error("Unexpected Chinese-CLIP WordPiece vocabulary")
    source = onnx.load_model_from_string(raw)
    del raw
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        stage = Path(tmp) / "image"
        stage.mkdir()
        (stage / "vocab.txt").write_bytes(vocab)
        for name, inputs, output in (
            ("text", ["input_ids", "attention_mask"], "text_embeds"),
            ("vision", ["pixel_values"], "image_embeds"),
        ):
            data = split(source, name, inputs, output)
            target = stage / (name + ".onnx")
            target.write_bytes(data)
            print(hashlib.sha256(data).hexdigest(), target.name, sep="  ")
            del data
        notice = ("Chinese-CLIP ViT-B/16, OFA-Sys\n"
                  "https://huggingface.co/OFA-Sys/chinese-clip-vit-base-patch16\n"
                  f"Quantized ONNX source by Xenova: {SOURCE}\nSHA-256: {DIGEST}\n"
                  "Tandem split the original graph at text_embeds and image_embeds.\n"
                  "Weights unchanged. The WordPiece vocabulary matches the BGE text encoder.\n")
        (stage / "SOURCE.txt").write_bytes(notice.encode())
        args.output.mkdir(mode=0o700)
        for f in stage.iterdir():
            f.rename(args.output / f.name)


if __name__ == "__main__":
    main()
