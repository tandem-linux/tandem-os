"""Run only inside lab-index's disposable guest after granting Pictures via the UI."""
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import time


# Keep the six v1 document paraphrases comparable to workers/semantic/benchmark.py.
DOCUMENTS = (
    ("出差报销需要保留交通发票，填写费用明细，再交财务审核。", "如何申请退还差旅费"),
    ("登山出发前检查背包，带上水壶、雨衣和徒步鞋。", "爬山要准备的装备"),
    ("下周二上午到医院牙科复诊，请记得携带医保卡。", "看牙医的预约时间"),
    ("烘焙面包前让面团充分发酵，预热烤箱至两百度。", "做吐司需要多高的温度"),
    ("房屋租赁合同月底到期，续约需要提前联系房东。", "租的公寓要继续住怎么办"),
    ("拍摄星空要远离城市灯光，使用三脚架并延长曝光。", "夜间摄影技巧"),
)
SCREENS = (
    ("差旅报销-交通凭证.png", "核实返程的时间和启程地点"),
    ("差旅报销-住宿凭证.png", "酒店报帐需要哪些票据"),
    ("会议通知.png", "几时开会商量技术开发安排"),
)

home = Path.home()
assert home == Path("/home/tandem") and os.getuid() != 0
pictures = home / "Pictures"
assert pictures.resolve(strict=True) == pictures
assert sorted(p.name for p in pictures.iterdir()) == sorted(name for name, _ in SCREENS)
db = (home / ".cache/tandem/file-index/local-v1.sqlite").as_uri() + "?mode=ro"
prior = json.loads(sys.argv[1])
assert prior["stage"] == "restored" and prior["ocr_vectors"] == len(SCREENS)
report = {"screens": [], "documents": []}


def read_vectors(column, kind):
    with closing(sqlite3.connect(db, uri=True)) as con:
        rows = con.execute(f"select path,{column} from files where kind=? and length({column})>0", (kind,))
        return {Path(path): vector for path, vector in rows}


def wait_vectors(paths):
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        found = read_vectors("vec", "doc")
        if found.keys() == set(paths):
            assert all(len(v) == 528 and v[:4] == b"TTX2" for v in found.values())
            return
        time.sleep(.25)
    raise AssertionError("Index did not track the test documents")


def run(client, stream):
    def send(**fields):
        client.sendall(json.dumps(fields).encode() + b"\n")

    send(op="hello", version=2, store=str(home / ".cache"), config=str(home / ".config"))
    state = json.loads(stream.readline())
    assert state["op"] == "state" and state["root"] == str(pictures)
    assert hashlib.sha256(state["grantId"].encode()).hexdigest() == prior["grant_sha256"]
    revision = state["revision"]

    def query(tag, text, scope, expected, reason):
        send(op="search", tag=tag, revision=revision, scope=str(scope), query=text, image="")
        while True:
            response = json.loads(stream.readline())
            assert response["revision"] == revision
            if response["op"] != "results":
                continue
            assert response["tag"] == tag and not response["error"]
            hits = response["entries"]
            assert all(Path(hit["path"]).is_relative_to(scope) for hit in hits)
            match = bool(hits and hits[0]["name"] == expected and hits[0]["reason"] == reason)
            return dict(query=text, expected=expected, first=hits[0]["name"] if hits else None,
                        reason=hits[0]["reason"] if hits else None, top1=match)

    vectors = read_vectors("ocr_vec", "photo")
    assert set(vectors) == {pictures / name for name, _ in SCREENS}
    assert all(len(v) == 528 and v[:4] == b"TTX2" for v in vectors.values())
    for i, (name, text) in enumerate(SCREENS):
        report["screens"].append(query(f"s{i}", text, pictures, name, "图片文字语义"))

    # Only create synthetic files in the temporary VM. Do not change the
    # index configuration or explicitly refresh it. Exercise inotify.
    with tempfile.TemporaryDirectory(dir=pictures, prefix="semantic-") as temp:
        folder = Path(temp)
        paths = []
        for i, (body, _) in enumerate(DOCUMENTS):
            path = folder / f"{i}.txt"
            path.write_text(body, encoding="utf-8")
            paths.append(path)
        wait_vectors(paths)
        for i, (body, text) in enumerate(DOCUMENTS):
            assert text not in body
            report["documents"].append(query(f"d{i}", text, folder, paths[i].name, "文稿语义"))
    wait_vectors([])


with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(28)
    client.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "tandem/index.sock"))
    with client.makefile("rb") as stream:
        run(client, stream)
print(json.dumps(report, ensure_ascii=False, indent=2))
assert all(item["top1"] for item in report["documents"])
assert all(item["top1"] for item in report["screens"])
