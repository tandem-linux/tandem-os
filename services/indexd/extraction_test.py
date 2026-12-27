#!/usr/bin/env python3
"""Replace an indexed document while a local test encoder holds its reply."""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
import time

from service_test import Client, DEFAULT, running


OLD, NEW = "autumnschedule", "springschedule"

# Orthogonal synthetic vectors let us tell the two replies apart in the
# indexer's real quantized cache. The worker has no external dependencies.
WORKER = """#!/usr/bin/python3 -I
import base64, json, struct, sys, time
from pathlib import Path
root = Path(sys.argv[1])
for line in sys.stdin:
    req = json.loads(line)
    op, value = req['operation'], req['value']
    if op == 'textChunks' and value == 'autumnschedule':
        (root / 'waiting').touch()
        deadline = time.monotonic() + 9
        while not (root / 'release').exists():
            if time.monotonic() > deadline:
                sys.exit(1)
            time.sleep(.005)
    elif op == 'textChunks' and value == 'springschedule':
        (root / 'updated').touch()
    coords = (1., 0.) if value == 'autumnschedule' else (0., 1.)
    vector = base64.b64encode(struct.pack('=ff', *coords)).decode()
    reply = {'vectors': [vector]} if op == 'textChunks' else {'vector': vector}
    print(json.dumps(reply), flush=True)
"""


def snapshot(db, path):
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
        conn.execute("BEGIN")
        row = conn.execute("SELECT body,vec,version FROM files WHERE path=?", (str(path),)).fetchone()
        body, vec, version = row or (None, None, None)
        token = None
        if vec:
            assert len(vec) == 18 and vec[:4] == b"TTX2", "unexpected vector format"
            token = {b"\x7f\x00": OLD, b"\x00\x7f": NEW}[vec[-2:]]

        def fts(word):
            return conn.execute("SELECT count(*) FROM contents WHERE contents MATCH ?", (word,)).fetchone()[0]

        return dict(body=body, vector_for=token, old_fts=fts(OLD), new_fts=fts(NEW),
                    pending=version == "pending")


def search(client, word):
    client.send(dict(op="search", tag="search", query=word, scope="", image=""))
    result = client.wait("results", tag="search")
    assert not result["error"], result["error"]
    return result["entries"]


def exercise(binary, root, version):
    home, cache, cfg, runtime, folder, model = [root / n for n in
                                               ("home", "cache", "config", "run", "Work", "model")]
    for d in (home, cache, cfg, runtime, folder, model, model / "text"):
        d.mkdir(mode=0o700)
    for filename in ("model.onnx", "vocab.txt"):
        (model / "text" / filename).write_text("fixture")
    worker = root / "encoder"
    worker.write_text(WORKER)
    worker.chmod(0o700)
    report, incoming = folder / "report.txt", root / "next.txt"
    report.write_text(OLD)
    incoming.write_text(NEW)
    prior = report.stat()
    db = cache / "tandem/file-index/local-v1.sqlite"
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8",
               TANDEM_SEMANTIC_DIR=str(model), TANDEM_SEMANTIC_WORKER=str(worker))
    qt = Path(os.environ.get("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=version, store=str(cache), config=str(cfg))
    endpoint = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        with running(binary, listener, env), Client(endpoint, hello) as c:
            c.apply(folder)
            deadline = time.monotonic() + 5
            while not (model / "waiting").exists():
                if time.monotonic() > deadline:
                    raise RuntimeError("test encoder did not receive the original textChunks request")
                time.sleep(.005)
            initial = snapshot(db, report)
            assert initial == dict(body=None, vector_for=None, old_fts=0, new_fts=0, pending=True)
            incoming.replace(report)
            assert report.stat().st_ino != prior.st_ino and report.read_text() == NEW
            (model / "release").touch()
            c.wait("refreshed")
            # Freeze the first batch before inotify can repair a stale write.
            c.send(dict(op="pause", value=True))
            c.wait("state", paused=True)
            c.wait("refreshed")
            early = snapshot(db, report)
            assert not (model / "updated").exists(), "replacement was reindexed before the check"
            checks = dict(discard_body=not early["body"], discard_vector=early["vector_for"] is None,
                          discard_fts=early["old_fts"] == early["new_fts"] == 0)
            c.send(dict(op="pause", value=False))
            c.wait("state", paused=False)
            c.wait("refreshed")
            c.send(dict(op="refresh"))
            c.wait("refreshed")
            final = snapshot(db, report)
            hits = search(c, NEW)
            checks.update(reencoded=(model / "updated").exists(),
                          fresh_cache=final == dict(body=NEW, vector_for=NEW, old_fts=0,
                                                    new_fts=1, pending=False),
                          new_hit=len(hits) == 1 and hits[0]["path"] == str(report)
                          and hits[0]["reason"] == "文稿内容" and hits[0]["snippet"] == NEW,
                          old_absent=not search(c, OLD))
            c.apply("")
    return dict(sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                first_batch=early, after_refresh=final, checks=checks, passed=all(checks.values()))


def run(binary, version=2):
    with tempfile.TemporaryDirectory(prefix="td-extract-", dir="/tmp") as tmp:
        return exercise(binary.resolve(strict=True), Path(tmp), version)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    parser.add_argument("--before", type=Path, help="Optional comparison build, reported only")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without -O")
    result = {}
    if args.before:
        result["before"] = run(args.before, version=1)
    result["candidate"] = run(args.binary)
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["candidate"]["passed"] else 1)
