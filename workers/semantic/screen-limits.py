#!/usr/bin/env python3
"""Reproduce candidate starvation via a disposable tandem-indexd Unix socket.

Use --image /path/to/01.png from screen-fixture.sh. Both regressions are
reported even if one fails. No embedding models or user index are involved.
"""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "services/indexd"))
from service_test import Client, running

COUNT = 260
SCREEN = "01.png"
OLDER = "ledger-old.txt"


def populate(folder, image):
    shutil.copyfile(image, folder / SCREEN)
    old = folder / OLDER
    old.write_text("记录", encoding="utf-8")
    os.utime(old, (1_600_000_000, 1_600_000_000))
    newer = []
    for i in range(COUNT):
        path = folder / f"ledger-{i:03}.txt"
        path.write_text("发票", encoding="utf-8")
        stamp = 1_700_000_000 + i * 60
        os.utime(path, (stamp, stamp))
        newer.append(path)
    return newer


def verify_setup(db):
    # Prove that all competing documents precede the screenshot under the
    # old global FTS limit. Never infer a search failure from bad OCR.
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
        hits = list(conn.execute(
            "SELECT f.name, f.kind, f.body FROM contents JOIN files f ON f.id=contents.rowid "
            "WHERE contents MATCH ? ORDER BY rank", ('"发 票"',)))
        assert len(hits) == COUNT + 1 and hits[-1][:2] == (SCREEN, "photo"), "check OCR and FTS order"
        assert "交通发票" in "".join(hits[-1][2].split()), "expected the invoice fixture"
        assert all(kind == "doc" for _, kind, _ in hits[:-1])
        names = [r[0] for r in conn.execute(
            "SELECT name FROM files WHERE name LIKE 'ledger-%' ORDER BY mtime DESC")]
        assert len(names) == COUNT + 1 and names[-1] == OLDER
        assert conn.execute("SELECT count(*) FROM files WHERE length(vec)>0").fetchone()[0] == 0
        return len(hits)


def search(client, tag, query):
    client.send(dict(op="search", tag=tag, query=query, scope="", image=""))
    result = client.wait("results", tag=tag)
    assert not result["error"], result["error"]
    return result["entries"]


def exercise(client, folder, db, newer):
    client.socket.settimeout(120)
    client.send(dict(op="apply", id=1, path=str(folder), ocr=True))
    client.wait("applied", id=1, ok=True)
    client.wait("refreshed")
    assert client.state["ocr"] and not client.state["busy"] and not client.state["paused"]
    assert client.state["count"] == COUNT + 2 and client.state["root"] == str(folder)
    rank = verify_setup(db)
    hits = search(client, "ocr", "发票的截图")
    screen_ok = (len(hits) == 1 and hits[0]["name"] == SCREEN and hits[0]["kind"] == "photo"
                 and hits[0]["reason"] == "图片文字" and "发票" in "".join(hits[0]["snippet"].split()))

    before = search(client, "before", "ledger")
    assert before and before[0]["name"] == newer[-1].name
    assert all(row["reason"] == "文件名" and row["name"] != OLDER for row in before)
    client.send(dict(op="pause", value=True))
    client.wait("state", paused=True)
    # Delete only the exact files created inside this script's private corpus.
    for path in newer:
        path.unlink()
    remaining = search(client, "after", "ledger")
    assert client.state["paused"] and verify_setup(db) == rank, "stale rows were not retained"
    older_ok = (len(remaining) == 1 and remaining[0]["name"] == OLDER
                and remaining[0]["kind"] == "doc" and remaining[0]["reason"] == "文件名")
    return dict(screenshot=dict(query="发票的截图", fts_rank=rank, hits=len(hits), passed=screen_ok),
                stale=dict(query="ledger", initial_hits=len(before), deleted=COUNT, paused=True,
                           hits=len(remaining), passed=older_ok))


def run(indexd, image, root):
    home, config, cache, runtime, folder = [root / n for n in ("home", "cfg", "cache", "run", "corpus")]
    for path in (home, config, cache, runtime, folder):
        path.mkdir(mode=0o700)
    newer = populate(folder, image)
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(config), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    if os.getenv("TESSDATA_PREFIX"):
        env["TESSDATA_PREFIX"] = os.environ["TESSDATA_PREFIX"]
    qt = Path(os.getenv("TANDEM_QT_RUNTIME") or indexd.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=2, store=str(cache), config=str(config))
    addr = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(addr))
        addr.chmod(0o600)
        listener.listen()
        with running(indexd, listener, env), Client(addr, hello) as client:
            return exercise(client, folder, cache / "tandem/file-index/local-v1.sqlite", newer)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--indexd", type=Path, default=ROOT / "apps/desktop/tandem-indexd")
    parser.add_argument("--image", type=Path, required=True, help="Synthetic 01.png from screen-fixture.sh")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without -O")
    indexd = args.indexd.resolve(strict=True)
    if args.image.is_symlink() or not args.image.is_file() or args.image.stat().st_size > 2_000_000:
        parser.error("Expected a small regular PNG fixture")
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="td-limits-", dir="/tmp") as tmp:
        cases = run(indexd, args.image, Path(tmp))
    hashes = {name: hashlib.sha256(path.read_bytes()).hexdigest()
              for name, path in (("indexd", indexd), ("image", args.image))}
    ok = all(case["passed"] for case in cases.values())
    print(json.dumps(dict(synthetic=True, models=False, sha256=hashes, **cases, passed=ok),
                     ensure_ascii=False, indent=2))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
