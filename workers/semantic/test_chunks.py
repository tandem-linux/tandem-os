#!/usr/bin/env python3
"""Offline protocol and packed-vector checks. Uses trusted test graphs by default."""
import argparse
import base64
import json
import math
from pathlib import Path
import runpy
import struct
import subprocess as sp
import sys
import tempfile

sys.path.insert(0,str(Path(__file__).resolve().parent))
import benchmark
import bge_zh


def validate_blobs():
    head = b"TTX2abcdefgh"
    block = head + struct.pack("=f", 1.0) + bytes([1,0,0,0])
    two = b"TTC1\x02" + block*2
    assert benchmark.vector_space("doc",block) == (head,4,1)
    assert benchmark.vector_space("doc",two) == (head,4,2)
    for kind,raw in [("doc",two[:-1]), ("doc",two.replace(b"abcdefgh",b"12345678",1)),
                     ("photo",two), ("doc",b"TTC1\x01"+block), ("doc",b"TTC1\x06"+block*6),
                     ("doc",head+struct.pack("=f",float("nan"))+bytes(4))]:
        try:
            benchmark.vector_space(kind,raw)
        except RuntimeError:
            continue
        raise AssertionError("Invalid packed vector was accepted")


def requests(worker, models, cases):
    payload = b"".join((json.dumps({"operation":op, "value":text},ensure_ascii=False)+"\n").encode()
                       for op,text in cases)
    proc = sp.run([worker,models],input=payload,stdout=sp.PIPE,stderr=sp.DEVNULL,timeout=60,check=True)
    lines = proc.stdout.splitlines()
    assert len(lines)==len(cases) and all(0 < len(line) < 32768 for line in lines)
    return [json.loads(line) for line in lines]


def graphs(worker, root):
    script = benchmark.DESKTOP/"tests/semantic-graphs.py"
    prior = sys.argv
    try:
        sys.argv = [str(script),str(root)]
        helpers = runpy.run_path(str(script))
    finally:
        sys.argv = prior
    cases = [("text","海岸"), ("textChunks","海岸"), ("textChunks","海岸"*800), ("query","海岸")]
    old, short, fixed, query = requests(worker,root,cases)
    assert short == {"vectors":[old["vector"]]} and len(fixed["vectors"])==1 and "vector" in query

    # Dynamic input, intentionally wide output. Five 2,048-dimensional
    # embeddings would overflow indexd's line limit. No partial success.
    field, node, graph, tensor = (helpers[k] for k in ("field","node","graph","tensor"))
    concat = field(1,"x")*2048 + field(2,"sentence_embedding") + field(4,"Concat")
    concat += field(5,field(1,"axis")+field(3,1)+field(20,2))
    graph("text/model.onnx",
          node("Cast","input_ids","values",("to",1)) +
          node("ReduceSum","values","x",("axes",[1]),("keepdims",1)) + field(1,concat),
          [tensor("input_ids",7,[1,"length"])],tensor("sentence_embedding",1,[1,2048]))
    old, short, oversized, query = requests(worker,root,cases)
    assert short == {"vectors":[old["vector"]]} and len(base64.b64decode(old["vector"]))==8192
    assert oversized == {"error":"模型分段向量超过响应上限"} and "vector" in query


def real_model(worker, models):
    if benchmark.fingerprints(models) != {"text/model.onnx":bge_zh.ONNX_SHA256,
                                        "text/vocab.txt":bge_zh.VOCAB_SHA256}:
        raise ValueError("Use only the pinned BGE model")
    sizes = (510,511,768,769,1153,1537,2048)
    body = ("天空高远，水面平静。" * 256)[:2048]
    cases = [("textChunks",body[:n]) for n in sizes]
    results = requests(worker,models,cases+[("text",body[:510]),("textChunks",body+"补充内容")])
    assert [len(r["vectors"]) for r in results[:-2]] == [1,2,2,3,4,5,5]
    assert results[0]["vectors"] == [results[-2]["vector"]]
    assert results[-3] == results[-1]
    for row in results[:-2]:
        assert set(row)=={"vectors"}
        for field in row["vectors"]:
            values = struct.unpack("=512f",base64.b64decode(field,validate=True))
            assert abs(math.hypot(*values)-1)<1e-5


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker",type=Path,default=benchmark.DESKTOP/"tools/semantic-worker")
    parser.add_argument("--models",type=Path)
    args = parser.parse_args()
    if not __debug__:
        sys.exit("Assertions required")
    worker = args.worker.resolve()
    validate_blobs()
    with tempfile.TemporaryDirectory(prefix="td-chunks-") as tmp:
        graphs(worker,Path(tmp))
    print("PASS packed vectors, fixed graph, 32 KiB refusal and recovery",flush=True)
    if args.models:
        real_model(worker,args.models.resolve())
        print("PASS pinned BGE short equivalence, chunk boundaries, L2 norm, 2048 input cap")
