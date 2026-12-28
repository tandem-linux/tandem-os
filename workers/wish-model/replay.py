#!/usr/bin/env python3
"""Run our actual Qt/Go regression against a private, local Qwen server."""
import argparse
from contextlib import closing
import http.client
import json
import os
from pathlib import Path
import secrets
import select
import subprocess as sp
import sys
import time
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))
from preview import current_adapter, preview

root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--runtime", type=Path, required=True, help="Trusted local node_modules and GGUF")
parser.add_argument("--theme", choices=["dark","light"], required=True)
parser.add_argument("--repeat", type=int, choices=range(1,11), default=1)
parser.add_argument("--movie", type=Path)
parser.add_argument("--backend", choices=["cpu", "prefer-cuda", "cuda"], default="cpu",
                    help="Prefer CUDA with CPU fallback, require CUDA, or stay on CPU (default)")
parser.add_argument("--cuda-lib-dir", type=Path, help="Trusted directory with CUDA and cuBLAS 13 for this worker only")
action = parser.add_mutually_exclusive_group()
action.add_argument("--interactive", action="store_true", help="Open a temporary Wayland desktop")
action.add_argument("--check", action="store_true", help="Test model and gateway without opening a window")
args = parser.parse_args()
if not __debug__ or (not args.check and not os.environ.get("WAYLAND_DISPLAY")):
    sys.exit("Requires assertions and an isolated Wayland desktop")
if (args.interactive or args.check) and (args.movie or args.repeat!=1):
    parser.error("Movie and repeat flags require the isolated regression")
if not (args.interactive or args.check) and not (root/"apps/desktop/tests/wish-replay.py").is_file():
    parser.error("For a packaged desktop choose --interactive or --check")
key = secrets.token_urlsafe(32)
env = {k:os.environ[k] for k in ("PATH","HOME","XDG_CACHE_HOME","TMPDIR") if k in os.environ}
env.update(TANDEM_MODEL_API_KEY=key, NODE_LLAMA_CPP_SKIP_DOWNLOAD="true",
           TANDEM_MODEL_BACKEND=args.backend)
if args.cuda_lib_dir:
    directory = args.cuda_lib_dir.resolve(strict=True)
    if args.backend == "cpu" or not directory.is_dir() or any(c in str(directory) for c in ":;\n"):
        parser.error("Use a trusted CUDA library directory with --backend cuda or prefer-cuda")
    env["LD_LIBRARY_PATH"] = str(directory)
started = time.monotonic()
with current_adapter(args.runtime) as stage, sp.Popen(
        ["node", "server.mjs"], cwd=stage, env=env, stdin=sp.DEVNULL,
        stdout=sp.PIPE, umask=0o077) as server:
    try:
        startup = 30 if args.backend == "cpu" else 220
        if args.backend != "cpu":
            print("正在检查本机显卡并预热模型，首次运行可能需要几分钟。", file=sys.stderr, flush=True)
        if not select.select([server.stdout], [], [], startup)[0]:
            raise RuntimeError("Timed out loading the local model")
        line = server.stdout.readline()
        if not line:
            raise RuntimeError("Model failed to start with the requested backend")
        meta = json.loads(line)
        ready_ms = round(1000 * (time.monotonic() - started))
        url = urlsplit(meta["url"])
        assert url.scheme=="http" and url.hostname=="127.0.0.1" and url.port
        assert meta["model"]=="tandem-qwen3" and url.path=="/v1/chat/completions"
        for headers in ({"Authorization":"Bearer wrong"},
                        {"Authorization":"Bearer "+key,"Origin":"https://example.invalid"}):
            with closing(http.client.HTTPConnection(url.hostname, url.port, timeout=5)) as http_conn:
                http_conn.request("POST",url.path,"{}",dict(headers, **{"Content-Type":"application/json"}))
                assert http_conn.getresponse().status==403
        device = meta["inference"]
        assert device["backend"] in ("cpu", "cuda")
        assert args.backend == "prefer-cuda" or device["backend"] == args.backend
        assert (device["gpuLayers"] > 0) == (device["backend"] == "cuda")
        assert device["fallback"] == (args.backend == "prefer-cuda" and device["backend"] == "cpu")
        print(json.dumps({"model":"Qwen3-0.6B-Q4_K_M", "cpu_threads":3, "auth_guards":"pass", "ready_ms":ready_ms, **device}), flush=True)
        service = dict(TANDEM_MODEL_API_KEY=key,TANDEM_MODEL_URL=meta["url"],TANDEM_MODEL_NAME=meta["model"])
        if args.interactive or args.check:
            desktop = root if Path(__file__).resolve().parent.parent.name=="tools" else root/"apps/desktop"
            sys.exit(preview(desktop,server,service,args.theme,args.check))
        testenv = dict(os.environ,**service)
        movie = ["--movie", str(args.movie.absolute())] if args.movie else []
        sys.exit(sp.call([sys.executable,"-IB","tests/wish-replay.py","--model","--theme",args.theme,
                          "--repeat",str(args.repeat),*movie],env=testenv,cwd=root/"apps/desktop"))
    finally:
        server.terminate()
        try:
            server.wait(timeout=6)
        except sp.TimeoutExpired:
            server.kill()
