"""Foreground checklist discovery and review. Private pipe, no public listener."""
import asyncio
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import secrets
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from private_aci import SDK, discover, private_apps
from checklist_apps import INBOX, MARKDOWN, candidates, resolve
from inbox import MANIFEST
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


def contract(app):
    return dict(MANIFEST, id=app.key, name=app.name)


async def probe(grant, app):
    # The registry exposes only callable actions. Verify both effects against
    # an empty, disposable store without calling any of the application's actions.
    async with asyncio.timeout(1.5), Session() as client:
        await client.authenticate(grant)
        await discover(client, contract(app), match_name=True)


def catalog():
    rows = []
    deadline = time.monotonic() + 11
    for app in candidates(SDK):
        if time.monotonic() > deadline:
            break
        try:
            with tempfile.TemporaryDirectory(prefix="td-list-", dir="/tmp") as tmp, ExitStack() as stack:
                root = Path(tmp)
                grant = private_apps(stack, root, app.key, None, root/"probe", binding=app.binding)
                asyncio.run(probe(grant, app))
        except Exception:
            # One missing or incompatible application cannot approve another one.
            continue
        rows.append(dict(id=app.key, name=app.name, binding=app.binding))
    return rows


async def drive(root, grant, source, app, selection):
    op_id = source["op_id"]
    count = len(source["items"])

    def send(state, total):
        message = dict(op_id=op_id, status=state, count=total)
        if selection:
            message["target"] = app.key
        print(json.dumps(message), flush=True)

    async with Session() as client:
        await client.authenticate(grant)
        actions = await discover(client, contract(app), match_name=True)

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
                send("empty", 0)
                return
            name = "create" if fresh else "undo"
            args = source if fresh else dict(op_id=op_id, receipt=row["receipt"],
                                             expected_version=row["version"])
            step = dict(id="write", app=app.key, action=name, effect="write", version=1,
                        timeout_ms=4500, signature=signature(actions[name]),
                        args={"$from": "input", "path": ["request"]})
            # A new Review is required even after a previous successful write.
            # The application retains the business receipt, not our transient grant.
            with Workflow(client, {"version": 1, "steps": [step]}, {"request": args},
                          root/name, secrets.token_bytes(32)) as flow:
                require(await flow.advance() == "approval")
                review = flow.review
                require(review.args == args and review.generation == actions[name]["generation"])
                send("draft" if fresh else "created", count if fresh else row["count"])
                require(receive() == {"op_id": op_id, "confirm": name, **selection})
                resolve(SDK, app.key, app.binding)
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
        send(row["status"], row["count"])


def storage(key):
    if key == MARKDOWN:
        return Path.home()/"Documents/Tandem"
    base = Path(os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share")
    require(base.is_absolute())
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    return base.resolve()/("tandem-inbox" if key == INBOX else "tandem-checklist-"+key)


def main():
    os.umask(0o077)
    source = receive()
    require(isinstance(source, dict))
    if source.keys() == {"discover"} and source["discover"] is True:
        print(json.dumps({"apps": catalog()}), flush=True)
        return
    selection = {}
    if "target" in source:
        selection = {field: source.pop(field) for field in ("target", "binding")}
        require(all(isinstance(s, str) and s for s in selection.values()))
    require(source.keys() == {"op_id", "title", "items"})
    require(isinstance(source["op_id"], str) and re.fullmatch(
        r"[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}", source["op_id"]))
    require(isinstance(source["items"], list) and len(source["items"]) <= 150)
    for text, cap in [(source["title"], 72)] + [(s, 90) for s in source["items"]]:
        require(isinstance(text, str) and text.strip() and len(text) <= cap and
                not re.search(r"[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]", text))
    app = resolve(SDK, selection.get("target", INBOX), selection.get("binding"))
    with tempfile.TemporaryDirectory(prefix="td-inbox-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        grant = private_apps(stack, root, app.key, None, storage(app.key), binding=app.binding)
        asyncio.run(drive(root, grant, source, app, selection))


if __name__ == "__main__":
    try:
        main()
    except (EOFError, BrokenPipeError):
        pass
    except Exception:
        sys.exit("Inbox operation not verified")
