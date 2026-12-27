"""A single foreground rename review. No global endpoint or path-taking ACI method."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import fcntl
import json
import os
from pathlib import Path
import secrets
import select
import sys
import tempfile

HERE = Path(__file__).resolve()
sys.path.insert(0, str(HERE.parent))
from private_aci import discover, private_apps, require
from rename_store import RenameStore
from tandem_aci import Session
from workflow import Workflow, signature

PROVIDER = "org.tandem.Files"
TEXT = {"type": "string"}


def record(**fields):
    return {"type": "object", "required": list(fields), "properties": fields,
            "additionalProperties": False}


RESULT = record(op_id=TEXT, status={"type": "string", "enum": [
                    "empty", "draft", "applied", "partial", "undone", "review", "conflict", "changed"]},
                folder=TEXT, items={"type": "array", "items": record(before=TEXT, after=TEXT)},
                count={"type": "integer", "minimum": 0, "maximum": 32})


def action(name, label, write=False):
    return {"id": name, "name": label, "version": 1, "scope": "global",
            "effect": "write" if write else "read", "output": RESULT,
            "input": record(scope_id=TEXT, op_id=TEXT) if write else record(scope_id=TEXT)}


MANIFEST = {
    "id": PROVIDER, "name": "文件", "description": "预览选中文件的批量改名，确认执行或恢复。",
    "actions": [action("preview_rename", "核对选区与新名称"),
                action("latest_rename", "核对最近一批改名"),
                action("rename_selected", "仅执行已批准的改名", True),
                action("undo_rename", "仅还原已批准的批次", True)],
}


def receive():
    raw = sys.stdin.buffer.readline(196609)
    if not raw:
        raise EOFError
    require(len(raw) <= 196608 and raw.endswith(b"\n"))
    return json.loads(raw)


def send(row):
    print(json.dumps(row, ensure_ascii=False, separators=(",", ":")), flush=True)


async def serve(source_fd, lifetime_fd):
    # Nothing in the action schema can supply or replace a file reference. The
    # foreground host passed a sealed snapshot and a read-only lifetime pipe.
    with os.fdopen(source_fd, "rb") as stream:
        scope = json.load(stream)
    poll = select.poll()
    poll.register(lifetime_fd, select.POLLHUP | select.POLLERR | select.POLLNVAL)
    store = RenameStore(Path(scope["data"]), Path(scope["home"]))
    store.active = lambda: not poll.poll(0)
    source = scope["source"]
    first = source["mode"] == "preview"
    expected = "preview_rename" if first else "latest_rename"

    def dispatch(req):
        nonlocal expected
        name, args = req["action"], req["args"]
        require(name == expected and args["scope_id"] == scope["id"] and store.active())
        expected = None
        if name == "preview_rename":
            row = store.preview(source["refs"], source["prefix"])
            if row["status"] == "draft":
                expected = "rename_selected"
            return row
        if name == "latest_rename":
            row = store.latest()
            if row["status"] in ("applied", "partial"):
                expected = "undo_rename"
            return row
        if name == "rename_selected":
            return store.apply(args["op_id"])
        require(name == "undo_rename")
        return store.undo(args["op_id"])

    async with Session() as app:
        loop = asyncio.get_running_loop()
        with ThreadPoolExecutor(max_workers=1) as worker:
            async def handle(req):
                return await loop.run_in_executor(worker, dispatch, req)
            await app.register(MANIFEST, handle)
            await app.closed.wait()


async def drive(root, grant, scope):
    first = scope["source"]["mode"] == "preview"
    read = "preview_rename" if first else "latest_rename"
    write = "rename_selected" if first else "undo_rename"
    async with Session() as client:
        await client.authenticate(grant)
        actions = await discover(client, MANIFEST)
        ref = {"scope_id": scope["id"]}
        row = await client.call_action(actions[read], ref, timeout_ms=8000)
        if row["status"] not in (("draft",) if first else ("applied", "partial")):
            send(row)
            return
        op = row["op_id"]
        args = dict(ref, op_id=op)
        step = dict(id="rename", app=PROVIDER, action=write, effect="write", version=1,
                    timeout_ms=12000, signature=signature(actions[write]),
                    args={"$from": "input", "path": ["request"]})
        with Workflow(client, {"version": 1, "steps": [step]}, {"request": args},
                      root/"workflow", secrets.token_bytes(32)) as flow:
            require(await flow.advance() == "approval")
            approval = flow.review
            require(approval.args == args and approval.generation == actions[write]["generation"])
            send(row)
            require(receive() == {"op_id": op, "confirm": "apply" if first else "undo"})
            # Lost replies are never retried. A new latest_rename will consult
            # the provider's durable history instead of resending the write.
            require(await flow.advance(approval=approval) == "completed")
            answer = flow.outputs["rename"]
            require(answer["op_id"] == op and answer["folder"] == row["folder"])
            if answer["status"] == "applied":
                require(first and answer["items"] == row["items"] and answer["count"] == len(row["items"]))
            if answer["status"] == "undone":
                require(not first and answer["count"] == 0)
            send(answer)


def main():
    os.umask(0o077)
    if len(sys.argv) == 4 and sys.argv[1] == "serve":
        asyncio.run(serve(int(sys.argv[2]), int(sys.argv[3])))
        return
    require(len(sys.argv) == 1)
    source = receive()
    require(isinstance(source, dict) and (
        source == {"mode": "latest"} or (source.keys() == {"mode", "refs", "prefix"}
        and source["mode"] == "preview" and isinstance(source["refs"], list)
        and 1 <= len(source["refs"]) <= 32)))
    base = Path(os.environ.get("XDG_STATE_HOME") or Path.home()/".local/state")
    require(base.is_absolute())
    scope = {"source": source, "id": secrets.token_hex(24), "home": str(Path.home()),
             "data": str(base/"tandem-rename")}
    with tempfile.TemporaryDirectory(prefix="td-files-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        fd = os.memfd_create("tandem-selection", os.MFD_CLOEXEC | os.MFD_ALLOW_SEALING)
        stack.callback(os.close, fd)
        raw = json.dumps(scope, ensure_ascii=False).encode()
        require(os.write(fd, raw) == len(raw))
        os.lseek(fd, 0, os.SEEK_SET)
        fcntl.fcntl(fd, fcntl.F_ADD_SEALS, fcntl.F_SEAL_GROW | fcntl.F_SEAL_SHRINK |
                    fcntl.F_SEAL_WRITE | fcntl.F_SEAL_SEAL)
        life = os.dup(sys.stdin.fileno())
        stack.callback(os.close, life)
        grant = private_apps(stack, root, PROVIDER, HERE, str(fd), str(life), pass_fds=(fd, life))
        asyncio.run(drive(root, grant, scope))


if __name__ == "__main__":
    try:
        main()
    except (EOFError, BrokenPipeError):
        pass
    except Exception:
        sys.exit("File operation not verified")
