#!/usr/bin/env python3
"""Generate tiny ONNX operator graphs, never model weights, for offline integration tests.

The graphs check token IDs, integer and FP32 tensors, CLIP preprocessing,
early termination, vector output, and that BGE / CLIP spaces stay separate.
They do not measure semantic relevance. Uses only the standard library.
"""
import sys
from pathlib import Path

root = Path(sys.argv[1])
(root / 'text').mkdir()
(root / 'image').mkdir()


def varint(x):
    b = bytearray()
    while x > 127:
        b.append((x & 127) | 128)
        x >>= 7
    b.append(x)
    return bytes(b)


def field(n, v):
    if isinstance(v, int):
        return varint(n * 8) + varint(v)
    if isinstance(v, str):
        v = v.encode()
    return varint(n * 8 + 2) + varint(len(v)) + v


def tensor(name, dtype, dims):
    shape = b''.join(field(1, field(1, d) if isinstance(d, int) else field(2, d)) for d in dims)
    typ = field(1, field(1, dtype) + field(2, shape))
    return field(1, name) + field(2, typ)


def node(op, arg, out, *attrs):
    msg = field(1, arg) + field(2, out) + field(4, op)
    for key, value in attrs:
        if isinstance(value, int):
            spec = field(3, value) + field(20, 2)
        else:
            spec = b''.join(field(8, a) for a in value) + field(20, 7)
        msg += field(5, field(1, key) + spec)
    return field(1, msg)


def graph(where, nodes, ins, out):
    g = nodes + field(2, 'tandem-unit-test')
    g += b''.join(field(11, i) for i in ins) + field(12, out)
    (root / where).write_bytes(field(1, 7) + field(7, g) + field(8, field(2, 11)))


for folder in ('text', 'image'):
    (root / folder / 'vocab.txt').write_text(
        '[PAD]\n[UNK]\n[CLS]\n[SEP]\n海\n岸\nsea\n##side\n为\n')
# CLS projection tensor contract. Export input IDs as floats for validation.
graph('text/model.onnx',
      node('Cast', 'input_ids', 'ids', ('to', 1)) +
      node('Unsqueeze', 'ids', 'last_hidden_state', ('axes', [1])),
      [tensor('input_ids', 7, [1, 8]), tensor('attention_mask', 7, [1, 8]),
       tensor('token_type_ids', 7, [1, 8])],
      tensor('last_hidden_state', 1, [1, 1, 8]))
graph('image/text.onnx', node('Cast', 'input_ids', 'text_embeds', ('to', 1)),
      [tensor('input_ids', 6, [1, 3])], tensor('text_embeds', 1, [1, 3]))
graph('image/vision.onnx',
      node('ReduceMean', 'pixel_values', 'image_embeds', ('axes', [2, 3]), ('keepdims', 0)),
      [tensor('pixel_values', 1, [1, 3, 224, 224])], tensor('image_embeds', 1, [1, 3]))
