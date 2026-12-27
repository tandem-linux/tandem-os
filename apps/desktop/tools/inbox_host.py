"""Foreground adapter for the packaged Inbox provider. Private pipe, no public listener."""
import asyncio
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import secrets
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from private_aci import SDK, discover, private_apps
from inbox import APP as PROVIDER, MANIFEST
from tandem_aci import Session
from workflow import Workflow, signature


def require(condition):
    if not condition:
        raise ValueError("Invalid Inbox state")


def receive():
    line = sys.stdin.buffer.readline(98305)
    if not line:
        raise EOFError
    require(len(line) <= 98304 and line.endswith(b"\n"))
    return json.loads(line)


def send(op_id, state, count):
    print(json.dumps(dict(op_id=op_id, status=state, count=count)), flush=True)


async def drive(root, grant, source):
    op_id = source["op_id"]
    count = len(source["items"])
    async with Session() as client:
        await client.authenticate(grant)
        actions = await discover(client, MANIFEST)

        async def status():
            row = await client.call_action(actions["get_status"], {"op_id": op_id}, timeout_ms=3500)
            require(row["op_id"] == op_id)
            if row["status"] != "missing":
                require(row["count"] > 0 and row["version"] > 0 and
                        re.fullmatch(r"[a-f0-9]{32}", row["receipt"]))
            return row

        row = await status()
        while row["status"] in ("missing", "created"):
            fresh = row["status"] == "missing"
            if fresh and not count:
                send(op_id, "empty", 0)
                return
            name = "create" if fresh else "undo"
            args = source if fresh else dict(op_id=op_id, receipt=row["receipt"],
                                             expected_version=row["version"])
            step = dict(id="write", app=PROVIDER, action=name, effect="write", version=1,
                        timeout_ms=4500, signature=signature(actions[name]),
                        args={"$from": "input", "path": ["request"]})
            # A new Review is required even after a previous successful write.
            # The application retains the business receipt, not our transient grant.
            with Workflow(client, {"version": 1, "steps": [step]}, {"request": args},
                          root/name, secrets.token_bytes(32)) as flow:
                require(await flow.advance() == "approval")
                review = flow.review
                require(review.args == args and review.generation == actions[name]["generation"])
                send(op_id, "draft" if fresh else "created", count if fresh else row["count"])
                require(receive() == {"op_id": op_id, "confirm": name})
                before = await status()
                if before != row:
                    require(before["status"] in ("changed", "undone"))
                    row = before
                    break
                result = await flow.advance(approval=review)
                observed = await status()
                if result == "completed":
                    answer = flow.outputs["write"]
                    require(answer["op_id"] == op_id and answer["receipt"] == observed["receipt"])
                    require(answer == observed or observed["status"] in ("changed", "undone"))
                else:
                    # A transport error is not permission to replay a write.
                    # Reopen the app for an independent status-only query.
                    raise RuntimeError("Unverified write")
                require(observed["status"] in (("created", "changed", "undone") if fresh else
                                                ("changed", "undone")))
                if not fresh:
                    require(observed["receipt"] == args["receipt"])
                elif observed["status"] == "created":
                    require(observed["count"] == count)
                row = observed
        send(op_id, row["status"], row["count"])


def main():
    os.umask(0o077)
    source = receive()
    require(isinstance(source, dict) and source.keys() == {"op_id", "title", "items"})
    require(isinstance(source["op_id"], str) and re.fullmatch(
        r"[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}", source["op_id"]))
    require(isinstance(source["items"], list) and len(source["items"]) <= 150)
    for text, cap in [(source["title"], 72)] + [(s, 90) for s in source["items"]]:
        require(isinstance(text, str) and text.strip() and len(text) <= cap and
                not re.search(r"[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]", text))
    base = Path(os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share")
    require(base.is_absolute())
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="td-inbox-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        grant = private_apps(stack, root, PROVIDER, SDK / "inbox.py", base.resolve()/"tandem-inbox")
        asyncio.run(drive(root, grant, source))


if __name__ == "__main__":
    try:
        main()
    except (EOFError, BrokenPipeError):
        pass
    except Exception:
        sys.exit("Inbox operation not verified")
