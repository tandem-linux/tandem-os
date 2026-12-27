#!/usr/bin/env python3
"""Paired Linux indexd benchmark using private temporary profiles and real sockets."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import statistics
import tempfile
import time

from service_test import Client, DEFAULT, running


def elapsed(start):
    return round((time.monotonic_ns() - start) / 1_000_000, 3)


def measure(binary, tree, root, version):
    home, cache, cfg, runtime = (root / p for p in ("home", "cache", "config", "run"))
    for p in (home, cache, cfg, runtime):
        p.mkdir(mode=0o700)
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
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
            c.socket.settimeout(90)
            start = time.monotonic_ns()
            c.apply(tree)
            c.wait("refreshed")
            result = dict(build_ms=elapsed(start))
            expected = 101 * sum(1 for child in tree.iterdir() if child.is_dir())
            assert c.state["count"] == expected and not c.state["busy"]
            result["cache_bytes"] = (cache / "tandem/file-index/local-v1.sqlite").stat().st_size
            start = time.monotonic_ns()
            c.send(dict(op="refresh"))
            c.wait("refreshed")
            result["rescan_ms"] = elapsed(start)
            times = []
            for i in range(22):
                query = dict(op="search", tag="probe", query="银色月光", scope="", image="")
                start = time.monotonic_ns()
                c.send(query)
                r = c.wait("results", tag="probe")
                times.append(elapsed(start))
                assert not r["error"] and len(r["entries"]) == 100
                assert all(e["reason"] == "文稿内容" and Path(e["path"]).parent == tree/"7"
                           for e in r["entries"])
            result["query_ms"] = statistics.median(times[2:])
            result["query_p95_ms"] = sorted(times[2:])[18]
            c.apply("")
            return result


def compare(args):
    variants = {"before": args.before.resolve(strict=True), "candidate": args.binary.resolve(strict=True)}
    report = {"files": 100 * args.folders, "folders": args.folders, "matches": 100, "query_samples_per_round": 20,
              "warmups": 2, "ocr": False, "models": False, "runs": []}
    with tempfile.TemporaryDirectory(prefix="td-measure-", dir="/tmp") as tmp:
        tree = Path(tmp) / "Work"
        tree.mkdir()
        for i in range(args.folders):
            sub = tree / str(i)
            sub.mkdir()
            for j in range(100):
                topic = "银色月光" if i == 7 else "项目材料"
                (sub / f"旅行计划{j}.md").write_text(f"{topic} 与研发记录 会议{i} {j}")
        for n in range(args.rounds):
            pair = {}
            order = list(variants)
            if n % 2:
                order.reverse()
            for label in order:
                with tempfile.TemporaryDirectory(prefix="profile-", dir=tmp) as profile:
                    pair[label] = measure(variants[label], tree, Path(profile), 1 if label == "before" else 2)
            report["runs"].append(pair)
    for label, path in variants.items():
        report[label] = dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                             median={k: statistics.median(r[label][k] for r in report["runs"])
                                     for k in report["runs"][0][label]})
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    parser.add_argument("--rounds", type=int, default=4, choices=range(1, 11))
    parser.add_argument("--folders", type=int, default=50, choices=(10, 20, 50),
                        help="Temporary folders with 100 documents each. Use 20 on low-space runners.")
    if not __debug__:
        parser.error("Run without -O")
    print(json.dumps(compare(parser.parse_args()), indent=2))
