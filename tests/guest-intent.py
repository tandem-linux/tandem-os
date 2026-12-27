"""One-shot Qwen3 timings in lab-lock's private SDDM guest. No MCP connection."""
import inspect
import json
import os
import re
from unittest.mock import patch


def instrument(plan, worker, threads):
    """Instrument only private copies. Fail if any expected code site changed."""
    def replace(source, before, after):
        if source.count(before) != 1:
            raise RuntimeError("Unexpected packaged classifier revision")
        return source.replace(before, after)

    if threads not in ("2", "3", "4"):
        raise ValueError("Unexpected CPU thread count")
    # Linux's monotonic clock is shared with Node's process.hrtime. Keep
    # stdout, its 32-byte bound, the pinned assets and bwrap argv untouched.
    plan = replace(plan, "def classify(prompt, runtime, node):",
                   "def classify(prompt, runtime, node):\n    marks = [monotonic()]")
    for line in ('    with os.fdopen(os.dup(assets["/model.gguf"]), "rb") as src:',
                 '    args = ["/usr/bin/prlimit"]',
                 '        child = stack.enter_context(sp.Popen(args, pass_fds=fds, cwd="/",env={"LANG":"C"},'):
        plan = replace(plan, line, line[:len(line)-len(line.lstrip())]+"marks.append(monotonic())\n"+line)
    plan = replace(plan, "def command(stack, runtime, node, *, studio=False):",
                   "def command(stack, runtime, node, *, studio=False, marks):")
    plan = replace(plan, "args, fds = command(stack, runtime, node)",
                   "args, fds = command(stack, runtime, node, marks=marks)")
    plan = replace(plan, "stderr=sp.DEVNULL", "stderr=sp.PIPE")
    line = '            return task if permitted(task,prompt) else "reject"'
    plan = replace(plan, line, '''            stages = json.loads(child.stderr.read(1024))
            os.write(2, json.dumps(marks + stages + [monotonic()]).encode())
''' + line)

    # Static ESM imports complete before the first statement. Record the
    # first generated text chunk without persisting its contents.
    start = "const prompt = JSON.parse(await new Response(process.stdin).text())"
    worker = replace(worker, start, """const now = () => Number(process.hrtime.bigint()) / 1e9
const marks = [now()]
let first = 0
""" + start)
    for line in ("const llama = await getLlama(", "const model = await llama.loadModel(",
                 "const context = await model.createContext(", "  const grammar = await llama.createGrammarForJsonSchema(",
                 "    const output=await session.prompt(", "    const task=intents[grammar.parse(output).task]"):
        mark = "marks.push(first, now())" if "const task=" in line else "marks.push(now())"
        worker = replace(worker, line, line[:len(line)-len(line.lstrip())]+mark+"\n"+line)
    worker = replace(worker, "{contextSize:1024,threads:3}", "{contextSize:1024,threads:"+threads+"}")
    worker = replace(worker, "maxTokens:32,temperature:0,seed:13}",
                     "maxTokens:32,temperature:0,seed:13,onTextChunk:()=>{if(!first)first=now()}}")
    worker = replace(worker, "  await llama.dispose()", """  await llama.dispose()
  marks.push(now())
  process.stderr.write(JSON.stringify(marks))""")
    return plan, worker


def guest():
    import json
    import os
    from pathlib import Path
    import subprocess
    import sys
    import tempfile
    from time import monotonic

    runtime = Path("/run/user/1000")
    if (os.getuid() != 1000 or os.environ.get("XDG_RUNTIME_DIR") != str(runtime)
            or runtime.resolve() != runtime or runtime.stat().st_uid != 1000
            or runtime.stat().st_mode & 0o777 != 0o700 or not (runtime/"bus").is_socket()
            or not (runtime/os.environ["WAYLAND_DISPLAY"]).is_socket()
            or not Path("/etc/tandem-vm-login.conf").is_file()
            or os.listdir("/sys/class/net") != ["lo"]):
        raise RuntimeError("Expected a private offline guest login")
    tools = Path("/opt/tandem/tools")
    model = "/opt/tandem-ai/tandem-qwen3"
    node = "/opt/tandem-ai/node/bin/node"
    python = "/opt/tandem-ai/agent/bin/python"
    if any(os.environ.get("TANDEM_AGENT_"+key) != path for key, path in
           (("MODEL_DIR", model), ("NODE", node), ("PYTHON", python))):
        raise RuntimeError("Unexpected assistant paths")
    env = dict(LANG="C.UTF-8", PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=str(runtime),
               WAYLAND_DISPLAY=os.environ["WAYLAND_DISPLAY"])
    with tempfile.TemporaryDirectory(dir=runtime, prefix="qa-intent-") as tmp:
        root = Path(tmp)
        plan, worker = instrument((tools/"local_plan.py").read_text(),
                                  (tools/"intent.mjs").read_text(), sys.argv[1])
        (root/"local_plan.py").write_text(plan)
        (root/"intent.mjs").write_text(worker)
        host = root/"tandem_host.py"
        host.write_bytes((tools/host.name).read_bytes())
        args = [python, "-IB", host, "ask", "--runtime", model, "--node", node, "--check"]
        line = (sys.argv[2]+"\n").encode()
        start = monotonic()
        result = subprocess.run(args, cwd="/", env=env, input=line, capture_output=True, timeout=35)
        end = monotonic()
        if result.returncode or json.loads(result.stdout) != {"stage":"planned", "task":"split-album"}:
            raise RuntimeError("Expected a successful isolated split-album classification")
        print(json.dumps([start] + json.loads(result.stderr) + [end]))


def sdk_import():
    # Match the desktop launcher. Import the MCP Python modules but never
    # construct a client, open a socket, or look up another desktop.
    import os
    import sys
    import time
    from pathlib import Path
    start = time.monotonic()
    cpu = time.process_time()
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client
    elapsed = time.monotonic()-start
    used = time.process_time()-cpu
    assert ClientSession and StdioServerParameters and stdio_client and os.getuid()==1000
    files = {getattr(m, "__cached__", "") for m in list(sys.modules.values())}
    files = [Path(p) for p in files if p and p.startswith("/opt/tandem-ai/agent/")]
    print("PASS isolated SDK import ms=%.1f cpu=%.1f bytecode=%d/%d" %
          (elapsed*1000,used*1000,sum(p.is_file() for p in files),len(files)))


def exercise(vm, frame, save, click, chord):
    state = vm.get("state")
    if not (vm.get("action") == "qa-lock-only" and os.environ.get("TANDEM_VM_LOGIN") == "sddm"
            and os.environ.get("TANDEM_VM_NETWORK") == "none"
            and os.environ.get("TANDEM_QA_DESKTOP") == "intent"
            and re.fullmatch(r"/tmp/tandem-qa-lock-[A-Za-z0-9]{8}", str(state))
            and os.environ.get("TANDEM_VM_STATE_DIR") == str(state) and state.resolve() == state
            and (state/"path").read_text() == str(state/"run")+"\n"):
        raise RuntimeError("Expected lab-lock's disposable offline SDDM fixture")
    sequence = os.environ.get("TANDEM_QA_INTENT_THREADS", "3,3")
    if not re.fullmatch(r"[234](,[234]){0,11}", sequence):
        raise ValueError("Use 1–12 comma-separated thread counts from 2, 3, 4")
    program = inspect.getsource(instrument)+"\n"+inspect.getsource(guest)+"\nguest()"
    prompt = "把文件和手记左右分屏，用选中的照片做一个临时相册"
    labels = ("python", "policy_assets", "sha256", "limits", "sandbox_node_import", "input",
              "llama", "model", "context", "grammar_session", "first_chunk", "remaining",
              "dispose", "worker_exit", "host_exit")
    for i, threads in enumerate(sequence.split(","), 1):
        # lab-lock defaults to a 15s QGA wait. Keep the actual classifier's
        # 25s worker limit and the desktop's 35s host limit in the guest.
        with patch.dict(os.environ, TANDEM_EXEC_TIMEOUT="45"):
            rc, out, err = vm["execute"](["/usr/bin/python3", "-IB", "-c", program, threads, prompt])
        if rc:
            detail = err.decode(errors="replace").strip().splitlines()
            raise RuntimeError(f"Guest intent round {i} failed ({rc}): "+(detail[-1][:160] if detail else ""))
        marks = json.loads(out)
        if (len(marks) != len(labels)+1 or
                not all(0 <= b-a < 36 for a, b in zip(marks, marks[1:]))):
            raise RuntimeError("Missing or unordered classifier timing samples")
        phases = " ".join(f"{k}={(b-a)*1000:.1f}" for k, a, b in zip(labels, marks, marks[1:]))
        print(f"PASS split-album round={i} threads={threads} ms total={(marks[-1]-marks[0])*1000:.1f} {phases}",
              flush=True)
        if os.environ.get("TANDEM_QA_INTENT_IMPORT")=="1":
            probe=inspect.getsource(sdk_import)+"\nsdk_import()"
            with patch.dict(os.environ,TANDEM_EXEC_TIMEOUT="30"):
                rc,out,_=vm["execute"](["/usr/bin/env","-i","LANG=C.UTF-8","PATH=/usr/bin:/bin",
                                         "/opt/tandem-ai/agent/bin/python","-IB","-c",probe])
            if rc or not out.startswith(b"PASS isolated SDK import"):
                raise RuntimeError("Unable to import the installed SDK")
            print(out.decode().strip(),flush=True)
