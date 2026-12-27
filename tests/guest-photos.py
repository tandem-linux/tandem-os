"""Test real visual retrieval in lab-index's guest with OCR off."""
import hashlib
import json
import os
from pathlib import Path
import socket
import sys


home = Path.home()
assert home == Path("/home/tandem") and os.getuid() != 0
pictures = home / "Pictures"
prior, cases = map(json.loads, sys.argv[1:])
assert prior["stage"] == "restored" and prior["visual_vectors"] == len(cases) + 3
assert not prior["ocr_vectors"]
for row in cases:
    assert hashlib.sha256((pictures / row["file"]).read_bytes()).hexdigest() == row["sha256"]


def run(client, stream):
    def send(**fields):
        client.sendall(json.dumps(fields).encode() + b"\n")

    send(op="hello", version=2, store=str(home / ".cache"), config=str(home / ".config"))
    state = json.loads(stream.readline())
    assert state["op"] == "state" and state["root"] == str(pictures) and not state["ocr"]
    assert hashlib.sha256(state["grantId"].encode()).hexdigest() == prior["grant_sha256"]
    revision = state["revision"]

    def query(tag, text):
        send(op="search", tag=tag, revision=revision, scope=str(pictures), query=text, image="")
        while True:
            result = json.loads(stream.readline())
            assert result["revision"] == revision
            if result["op"] == "results":
                assert result["tag"] == tag and not result["error"]
                hits = result["entries"]
                assert all(Path(h["path"]).parent == pictures and not h["snippet"] for h in hits)
                return hits

    report = []
    for i, case in enumerate(cases):
        hits = query(f"p{i}", case["query"])
        correct = bool(hits and hits[0]["name"] == case["file"] and hits[0]["reason"] == "图文语义")
        report.append(dict(query=case["query"], target=case["file"], top1=correct,
                           matches=[(h["name"], h["reason"]) for h in hits]))
    for j, text in enumerate(("机器人手臂和螺丝刀", "办公桌上的台灯")):
        hits = query(f"negative{j}", text + "照片")
        report.append(dict(query=text, target=None, top1=not hits,
                           matches=[(h["name"], h["reason"]) for h in hits]))
    # Report previously unused shorthand separately. Never tune or skip
    # the original questions in response to this second measurement.
    short = []
    for i, text in enumerate(("咖啡杯", "猫咪", "运载火箭", "草坪", "砖墙", "星空", "碎石路")):
        hits = query(f"short{i}", text)
        short.append(dict(query=text, target=cases[i]["file"],
                          top1=bool(hits and hits[0]["name"] == cases[i]["file"]
                                    and hits[0]["reason"] == "图文语义"),
                          matches=[(h["name"], h["reason"]) for h in hits]))
    return {"scenes": report, "short": short}


with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(28)
    client.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "tandem/index.sock"))
    with client.makefile("rb") as stream:
        report = run(client, stream)
print(json.dumps(report, ensure_ascii=False, indent=2))
failures = [row for group in report.values() for row in group if not row["top1"]]
assert not failures, failures
