#!/usr/bin/env python3
"""Offline, paired search evaluation via the actual tandem-indexd socket protocol."""
import argparse
from collections import defaultdict
from contextlib import closing
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
DESKTOP = ROOT / "apps/desktop"
sys.path.insert(0, str(ROOT / "services/indexd"))
from service_test import Client, running  # reuse the private activation fixture

# One relevant target per query. Names carry no topic information.
DOCUMENTS = [
    ("出差报销需要保留交通发票，填写费用明细，再交财务审核。", "交通发票", "如何申请退还差旅费"),
    ("登山出发前检查背包，带上水壶、雨衣和徒步鞋。", "徒步鞋", "爬山要准备的装备"),
    ("下周二上午到医院牙科复诊，请记得携带医保卡。", "牙科复诊", "看牙医的预约时间"),
    ("烘焙面包前让面团充分发酵，预热烤箱至两百度。", "预热烤箱", "做吐司需要多高的温度"),
    ("房屋租赁合同月底到期，续约需要提前联系房东。", "租赁合同", "租的公寓要继续住怎么办"),
    ("拍摄星空要远离城市灯光，使用三脚架并延长曝光。", "延长曝光", "夜间摄影技巧"),
]
PICTURES = [
    ("wallpaper-light.jpg", "海岸边的悬崖"),
    ("wallpaper-dark.jpg", "夜晚的雪山"),
    ("icons/home.png", "房子图标"),
    ("icons/notes.png", "笔记本图标"),
    ("icons/trash.png", "垃圾桶图标"),
    ("icons/settings.png", "齿轮图标"),
    ("icons/files.png", "文件夹图标"),
    ("icons/launcher.png", "彩色方格图标"),
]
# Keep v1 reproducible. v2 describes the visible subjects, without filenames,
# app labels or explicit colour filters. See PICTURES.md for the asset review.
CURRENT_PICTURES = [
    ("wallpaper-light.jpg", "海岸边的悬崖"),
    ("wallpaper-dark.jpg", "覆盖积雪的山峰"),
    ("icons/home.png", "房子图标"),
    ("icons/notes.png", "带有手写笔迹的便签图标"),
    ("icons/trash.png", "垃圾桶图标"),
    ("icons/settings.png", "两根竖向滑杆图标"),
    ("icons/files.png", "文件夹图标"),
    ("icons/launcher.png", "圆形底上的两条斜带图标"),
]
PICTURE_V2_SHA256 = "44e8f980128a2148894504c80b3f9489c9d39b2e5cbaff951b33bfe56cba5d60"
ENCODERS = {
    "doc": ("text/model.onnx", "text/vocab.txt"),
    "photo": ("image/vision.onnx", "image/text.onnx", "image/vocab.txt"),
}


def dataset(folder, pictures=PICTURES):
    queries = []
    for i, (body, exact, paraphrase) in enumerate(DOCUMENTS):
        name = f"d{i}.md"
        (folder / name).write_text(body, encoding="utf-8")
        queries.extend([("literal", exact, "", name), ("paraphrase", paraphrase, "", name)])
    for i, (asset, description) in enumerate(pictures):
        name = f"i{i}" + Path(asset).suffix
        shutil.copyfile(DESKTOP / "assets" / asset, folder / name)
        queries.append(("text_to_image", description, "", name))
        if asset.startswith("icons/"):
            # A different rendering of the same icon, never the indexed file itself.
            dark = DESKTOP / "assets/icons/dark" / Path(asset).name
            if dark.read_bytes() == (folder / name).read_bytes():
                raise ValueError("An image probe duplicates its target")
            queries.append(("image_to_image", "", str(dark), name))
    return queries


def picture_manifest(folder):
    rows = []
    for i, (asset, description) in enumerate(CURRENT_PICTURES):
        target = f"i{i}" + Path(asset).suffix
        row = dict(target=target, query=description, asset=asset, group="wallpaper",
                   sha256=hashlib.sha256((folder / target).read_bytes()).hexdigest())
        if asset.startswith("icons/"):
            probe = DESKTOP / "assets/icons/dark" / Path(asset).name
            row.update(group="icon", probe_sha256=hashlib.sha256(probe.read_bytes()).hexdigest())
        rows.append(row)
    raw = json.dumps(rows, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()
    return rows, hashlib.sha256(raw).hexdigest()


def picture_groups(manifest, results):
    groups = {}
    for group in ("wallpaper", "icon"):
        targets = {row["target"] for row in manifest if row["group"] == group}
        ranks = [row["rank"] for row in results if row["target"] in targets]
        groups[group] = dict(queries=len(ranks), top1=ranks.count(1),
                             top3=sum(1 for rank in ranks if rank and rank <= 3))
    return groups


def resources(pid):
    # QProcess is launched from the index thread. The main thread's children
    # alone would omit the encoder. VmHWM is per-process, not additive.
    proc = Path("/proc") / str(pid)
    # Some cloud kernels omit /proc/*/task/*/children. procps supports both.
    command = subprocess.run(["ps", "-o", "pid=", "--ppid", str(pid)], text=True, capture_output=True)
    if command.returncode not in (0, 1):
        raise RuntimeError("Could not enumerate the private indexer's worker processes")
    children = command.stdout.split()

    def peak(p):
        return next(int(line.split()[1]) for line in (p / "status").read_text().splitlines()
                    if line.startswith("VmHWM:"))

    def counters(p):
        # Fields after the closing ')' start with process state (field 3).
        stat = (p / "stat").read_text().rsplit(")", 1)[1].split()
        ticks = int(stat[11]) + int(stat[12])
        writes = next(int(line.split()[1]) for line in (p / "io").read_text().splitlines()
                      if line.startswith("write_bytes:"))
        return ticks, writes

    workers = [Path("/proc") / p for p in children]
    paths = [proc] + workers
    before = [counters(p) for p in paths]
    start = time.monotonic()
    time.sleep(1)
    after = [counters(p) for p in paths]
    seconds = time.monotonic() - start
    ticks, writes = [sum(y - x for x, y in zip(a, b)) for a, b in zip(zip(*before), zip(*after))]
    return {"index_hwm_kib": peak(proc),
            "worker_hwm_kib": max(map(peak, workers), default=0),
            "idle": {"seconds": round(seconds, 3), "write_bytes": writes,
                     "cpu_ms": round(1000 * ticks / os.sysconf("SC_CLK_TCK"), 2)}}


def vector_space(kind, blob):
    """Return (format + model fingerprint, embedding width, number of passages)."""
    signature = {"doc": b"TTX2", "photo": b"TIM2"}.get(kind)
    count = 1
    if blob.startswith(b"TTC1"):
        if kind != "doc" or len(blob) < 5 or not 2 <= blob[4] <= 5:
            raise RuntimeError("Invalid text chunk header")
        count, blob = blob[4], blob[5:]
    width, remainder = divmod(len(blob), count)
    if remainder or not 17 <= width <= 4112 or blob[:4] != signature:
        raise RuntimeError("Invalid semantic vector size or tag")
    for offset in range(0, len(blob), width):
        norm = struct.unpack_from("=f", blob, offset+12)[0]
        if blob[offset:offset+12] != blob[:12] or not 0 < norm <= 1:
            raise RuntimeError("Invalid semantic vector fingerprint or scale")
    return blob[:12], width-16, count


def vectors(cache, enabled, expected):
    path = cache / "tandem/file-index/local-v1.sqlite"
    counts, spaces, chunks = defaultdict(int), {}, defaultdict(int)
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        for kind, blob in db.execute("SELECT kind, vec FROM files WHERE length(vec)>0"):
            signature, dim, count = vector_space(kind, blob)
            if spaces.setdefault(kind, (signature, dim)) != (signature, dim):
                raise RuntimeError(f"Inconsistent vector space for {kind}")
            counts[kind] += 1
            if kind == "doc":
                chunks[count] += 1
    if counts != {k: expected[k] for k in enabled}:
        raise RuntimeError(f"Incomplete vector index: {counts}. Check model files and ONNX Runtime.")
    return dict(counts), {k:v[1] for k,v in spaces.items()}, dict(chunks)


def fingerprints(root):
    hashes = {}
    for group in ENCODERS.values():
        if not any((root / path).exists() for path in group):
            continue
        for path in group:
            file = root / path
            if not file.is_file() or not file.stat().st_size:
                raise ValueError(f"Missing or empty model component: {path}")
            digest = hashlib.sha256()
            with file.open("rb") as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    digest.update(chunk)
            hashes[path] = digest.hexdigest()
    if not hashes:
        raise ValueError("Supply a complete text/ or image/ encoder")
    return hashes


def latency(samples):
    times = sorted(samples)
    def percentile(p):
        return round(times[math.ceil(p * len(times)) - 1], 3)
    return {"requests": len(times), "p50_ms": percentile(.50), "p95_ms": percentile(.95)}


def measure(client, pid, queries, rounds, synthetic, *, picture_details=False):
    ranks, timings = defaultdict(list), defaultdict(list)
    reasons = defaultdict(int)
    no_target = []
    pictures = []
    requests = 0
    for r in range(rounds):
        for j, (group, question, probe, target) in enumerate(queries):
            # indexd accepts 128 messages per connection per second, including
            # setup. Keep a single connection. Exclude pacing from latency.
            if requests and requests % 100 == 0:
                time.sleep(1.01)
            requests += 1
            tag = f"{r}-{j}"
            start = time.perf_counter_ns()
            client.send(dict(op="search", tag=tag, query=question, image=probe, scope=""))
            reply = client.wait("results", tag=tag)
            timings[group].append((time.perf_counter_ns() - start) / 1e6)
            if reply["error"]:
                raise RuntimeError(reply["error"])
            if r == 0:
                hits = reply["entries"]
                if target is None:
                    no_target.append(len(hits))
                    continue
                match = next((i for i, hit in enumerate(hits, 1) if hit["name"] == target), None)
                ranks[group].append(match)
                reason = hits[match-1]["reason"] if match else "未命中"
                reasons[reason] += 1
                if picture_details and group == "text_to_image" and not synthetic:
                    pictures.append(dict(query=question, target=target, rank=match,
                                         reason=reason, returned=len(hits)))
    report = {"latency": latency(sum(timings.values(), [])), **resources(pid)}
    if not synthetic:
        report["rankings"] = {}
        for group, rows in ranks.items():
            report["rankings"][group] = dict(
                queries=len(rows), ranks=rows, latency=latency(timings[group]),
                recall_at_1=round(rows.count(1) / len(rows), 4),
                recall_at_3=round(sum(1 for rank in rows if rank and rank <= 3) / len(rows), 4),
                mrr=round(sum(1 / rank for rank in rows if rank) / len(rows), 4))
        report["target_reasons"] = dict(reasons)
        if pictures:
            report["picture_results"] = pictures
        if no_target:
            report["negative_controls"] = dict(queries=len(no_target), result_counts=no_target,
                                               any_hit=sum(n>0 for n in no_target))
    return report


def run(root, folder, queries, args, models=None, *, expected=None):
    enabled = []
    current = getattr(args, "picture_set", "legacy") == "current"
    if expected is None:
        expected = {"doc": len(DOCUMENTS), "photo": len(CURRENT_PICTURES if current else PICTURES)}
    paths = {name: root / name for name in ("run", "cache", "config", "home")}
    for path in paths.values():
        path.mkdir(mode=0o700, parents=True)
    env = dict(HOME=str(paths["home"]), XDG_CACHE_HOME=str(paths["cache"]),
               XDG_CONFIG_HOME=str(paths["config"]), XDG_RUNTIME_DIR=str(paths["run"]),
               LANG="C.UTF-8", PATH="/usr/bin:/bin")
    qt = Path(os.getenv("TANDEM_QT_RUNTIME") or args.indexd.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    if models:
        enabled = [k for k, files in ENCODERS.items() if all((models / f).is_file() for f in files)]
        if not enabled or not os.access(args.worker, os.X_OK):
            raise ValueError("Supply a complete encoder and executable semantic-worker")
        env.update(TANDEM_SEMANTIC_DIR=str(models), TANDEM_SEMANTIC_WORKER=str(args.worker))
    addr = paths["run"] / "index.sock"
    hello = dict(op="hello", version=2, store=str(paths["cache"]), config=str(paths["config"]))
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(addr))
        addr.chmod(0o600)
        listener.listen()
        with running(args.indexd, listener, env) as pid, Client(addr, hello) as client:
            client.socket.settimeout(60)
            start = time.perf_counter_ns()
            client.apply(folder)
            client.wait("refreshed")
            elapsed = (time.perf_counter_ns() - start) / 1e6
            state = client.state
            if state["count"] != sum(expected.values()) or state["paused"]:
                raise RuntimeError("The fixture did not finish indexing")
            counts, dims, chunks = vectors(paths["cache"], enabled, expected)
            result = measure(client, pid, queries, args.rounds, models and args.smoke, picture_details=current)
            if enabled and not result["worker_hwm_kib"]:
                raise RuntimeError("Encoder exited during search. Check the model and query contract.")
            return dict(index_ms=round(elapsed, 3), model=state["modelStatus"], vectors=counts,
                        vector_dimensions=dims, document_chunks=chunks, **result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    choices = parser.add_mutually_exclusive_group()
    choices.add_argument("--models", type=Path, help="Trusted local text/ and/or image/ encoder root")
    choices.add_argument("--smoke", action="store_true", help="Check wiring on generated ONNX operator graphs")
    parser.add_argument("--indexd", type=Path, default=DESKTOP / "tandem-indexd")
    parser.add_argument("--worker", type=Path, default=DESKTOP / "tools/semantic-worker")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--picture-set", choices=("legacy", "current"), default="legacy",
                        help="Use historical v1 labels (default) or reviewed v2 wallpaper and icon labels")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    args.indexd, args.worker = args.indexd.resolve(), args.worker.resolve()
    if args.models:
        args.models = args.models.resolve()
        model_hashes = fingerprints(args.models)
    with tempfile.TemporaryDirectory(prefix="tandem-bench-") as tmp:
        root = Path(tmp).resolve()
        folder = root / "corpus"
        folder.mkdir()
        current = args.picture_set == "current"
        pictures = CURRENT_PICTURES if current else PICTURES
        queries = dataset(folder, pictures)
        if current:
            manifest, digest = picture_manifest(folder)
            if digest != PICTURE_V2_SHA256:
                raise RuntimeError("v2 assets or labels differ from the reviewed set. See PICTURES.md.")
        baseline = run(root / "baseline", folder, queries, args)
        report = dict(dataset="tandem-zh-v2" if current else "tandem-zh-v1",
                      documents=len(DOCUMENTS), images=len(pictures),
                      queries=len(queries), rounds=args.rounds, baseline=baseline,
                      semantic=None, status="no_model_supplied")
        if args.smoke:
            models = root / "operators"
            models.mkdir()
            subprocess.run([sys.executable, "-B", str(DESKTOP / "tests/semantic-graphs.py"), str(models)], check=True)
            report.update(status="test_graphs_only", smoke=run(root / "smoke", folder, queries, args, models))
        elif args.models:
            result = run(root / "semantic", folder, queries, args, args.models)
            if fingerprints(args.models) != model_hashes:
                raise RuntimeError("The supplied model files changed during the benchmark")
            report.update(status="user_supplied_encoders", semantic=result, model_sha256=model_hashes)
            report["delta_recall_at_3"] = {
                k: round(v["recall_at_3"] - baseline["rankings"][k]["recall_at_3"], 4)
                for k, v in result["rankings"].items()
            }
        if current:
            if picture_manifest(folder)[1] != digest:
                raise RuntimeError("The picture set changed during the benchmark")
            report.update(picture_set="current", picture_manifest=manifest, picture_set_sha256=digest)
            for result in (baseline, report["semantic"]):
                if result is not None:
                    result["picture_groups"] = picture_groups(manifest, result["picture_results"])
        print(json.dumps(report, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
