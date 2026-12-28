"""Foreground checklist discovery and review. Private pipe, no public listener."""
import asyncio
from contextlib import ExitStack, asynccontextmanager
import json
import os
from pathlib import Path
import re
import secrets
import select
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from private_aci import SDK, discover, private_apps
from checklist_apps import INBOX, MARKDOWN, candidates, resolve
from inbox import MANIFEST, OUTPUT
from tandem_aci import Session
from workflow import Workflow, signature


def require(condition):
    if not condition:
        raise ValueError("Invalid Inbox state")


def unique_object(pairs):
    value = dict(pairs)
    require(len(value) == len(pairs))
    return value


def receive():
    line = sys.stdin.buffer.readline(98305)
    if not line:
        raise EOFError
    require(len(line) <= 98304 and line.endswith(b"\n"))
    return json.loads(line, object_pairs_hook=unique_object)


def contract(app, *, read_only=False):
    actions = list(MANIFEST["actions"])
    if app.read_copy:
        methods = {item["id"]: item for item in actions}
        fields = methods["create"]["input"]["properties"]
        output = dict(OUTPUT, required=[*OUTPUT["required"], "title", "items"],
                      properties=dict(OUTPUT["properties"], title=fields["title"], items=fields["items"]))
        actions.append(dict(id="read_copy", name="核对清单副本", scope="global", version=1, effect="read",
                            input=methods["undo"]["input"], output=output))
    if read_only:
        actions = [item for item in actions if item["effect"] == "read"]
    return dict(MANIFEST, id=app.key, name=app.name, actions=actions)


async def verified_actions(client, app, *, read_only=False):
    manifest = contract(app, read_only=read_only)
    actions = await discover(client, manifest, match_name=True)
    if app.read_copy:
        # The SDK signature covers schemas and effects, but not display names.
        require(all(actions[spec["id"]]["name"] == spec["name"] for spec in manifest["actions"]))
    return actions


async def probe(grant, app):
    # The registry exposes only callable actions. Verify both effects against
    # an empty, disposable store without calling any of the application's actions.
    async with asyncio.timeout(1.5), Session() as client:
        await client.authenticate(grant)
        await verified_actions(client, app)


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
        row = dict(id=app.key, name=app.name, binding=app.binding)
        if app.read_copy:
            row["read_copy"] = True
        rows.append(row)
    return rows


def identity(app):
    return dict(id=app.key, name=app.name, binding=app.binding)


def checked_status(row, op_id):
    require(isinstance(row, dict) and row.keys() == set(OUTPUT["required"]))
    require(row["op_id"] == op_id and type(row["count"]) is int and type(row["version"]) is int)
    if row["status"] == "missing":
        require(row["version"] == row["count"] == 0 and row["receipt"] == "")
    else:
        require(row["status"] in ("created", "changed", "undone") and 1 <= row["count"] <= 150 and
                row["version"] > 0 and isinstance(row["receipt"], str) and
                re.fullmatch(r"[a-f0-9]{32}", row["receipt"]))
    return row


async def drive(root, grant, source, app, selection, *, delivery_info=False):
    op_id = source["op_id"]
    count = len(source["items"])

    def send(state, total):
        message = dict(op_id=op_id, status=state, count=total)
        if selection:
            message["target"] = app.key
        if delivery_info and state in ("created", "changed", "undone"):
            resolve(SDK, app.key, app.binding)
            message["app"] = identity(app)
        print(json.dumps(message), flush=True)

    async with Session() as client:
        await client.authenticate(grant)
        actions = await verified_actions(client, app)

        async def status():
            row = await client.call_action(actions["get_status"], {"op_id": op_id}, timeout_ms=3500)
            return checked_status(row, op_id)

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


def validate_content(title, items):
    require(isinstance(items, list) and len(items) <= 150)
    for text, cap in [(title, 72)] + [(s, 90) for s in items]:
        require(isinstance(text, str) and text.strip() and len(text) <= cap and
                not re.search(r"[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]", text))


def require_open_pipe():
    # A read request is one line. The desktop keeps the pipe open until
    # delivery. EOF (or further input) ends this one foreground permission.
    if select.select([sys.stdin], [], [], 0)[0]:
        raise EOFError


@asynccontextmanager
async def read_session():
    loop = asyncio.get_running_loop()
    task = asyncio.current_task()
    fd = sys.stdin.fileno()

    def revoke():
        loop.remove_reader(fd)
        task.cancel()  # Session.call_action also cancels its in-flight ACI request.

    require_open_pipe()
    loop.add_reader(fd, revoke)
    try:
        async with Session() as client:
            yield client
    except asyncio.CancelledError:
        raise EOFError from None
    finally:
        loop.remove_reader(fd)


async def status_only(grant, app, op_id):
    # ACI grants by effect. Even for v2, the host calls exactly one
    # get_status and discards its private receipt, never opening read_copy.
    async with read_session() as client:
        await client.authenticate(grant)
        access = await client.access()
        require(access["can_read"] is True and access["can_write"] is False)
        actions = await verified_actions(client, app, read_only=True)
        resolve(SDK, app.key, app.binding)
        require_open_pipe()
        row = await client.call_action(actions["get_status"], {"op_id": op_id}, timeout_ms=3500)
        checked_status(row, op_id)
        return dict(op_id=op_id, app=identity(app), status=row["status"], count=row["count"])


async def read_copy(grant, app, op_id):
    # A separate manager exposes only the two reads. No workflow, write
    # approval, receipt or content from a previous host process is reused.
    async with read_session() as client:
        await client.authenticate(grant)
        access = await client.access()
        require(access["can_read"] is True and access["can_write"] is False)
        actions = await verified_actions(client, app, read_only=True)
        resolve(SDK, app.key, app.binding)

        async def status():
            require_open_pipe()
            row = await client.call_action(actions["get_status"], {"op_id": op_id}, timeout_ms=3500)
            checked_status(row, op_id)
            require(row["status"] in ("created", "changed"))
            return row

        before = await status()
        args = dict(op_id=op_id, receipt=before["receipt"], expected_version=before["version"])
        # EOF and a status response may be ready in the same event loop turn.
        require_open_pipe()
        copy = await client.call_action(actions["read_copy"], args, timeout_ms=3500)
        require(await status() == before)
        require(isinstance(copy, dict) and copy.keys() == before.keys() | {"title", "items"})
        require(all(type(copy[k]) is type(v) and copy[k] == v for k, v in before.items()))
        validate_content(copy["title"], copy["items"])
        require(len(copy["items"]) == before["count"])
        return dict(op_id=op_id, target=app.key, status="copy", count=before["count"],
                    title=copy["title"], items=copy["items"])


def storage(key, *, read_only=False):
    if key == MARKDOWN:
        return Path.home()/"Documents/Tandem"
    base = Path(os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share")
    require(base.is_absolute())
    if not read_only:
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
    require(isinstance(source["op_id"], str) and re.fullmatch(
        r"[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}", source["op_id"]))
    history = "status_only" in source
    reading = "read_copy" in source or history
    if reading:
        if history:
            require(selection and source.keys() == {"op_id", "name", "status_only"} and
                    source["status_only"] is True)
        else:
            require(selection and source.keys() == {"op_id", "read_copy"} and source["read_copy"] is True)
        require_open_pipe()
    else:
        delivery_info = "delivery_info" in source
        if delivery_info:
            require(source.pop("delivery_info") is True)
        require(source.keys() == {"op_id", "title", "items"})
        validate_content(source["title"], source["items"])
    # Resolve just the pinned package, never probe other applications or
    # dispatch to a replacement. Name is part of the public binding too.
    app = resolve(SDK, selection.get("target", INBOX), selection.get("binding"))
    if history:
        require(source["name"] == app.name)
    elif reading:
        require(app.read_copy)
    with tempfile.TemporaryDirectory(prefix="td-inbox-", dir="/tmp") as tmp, ExitStack() as stack:
        root = Path(tmp)
        grant = private_apps(stack, root, app.key, None, storage(app.key, read_only=reading),
                             binding=app.binding, read_only=reading, status_only=history)
        if not reading:
            asyncio.run(drive(root, grant, source, app, selection, delivery_info=delivery_info))
            return
        query = status_only if history else read_copy
        result = asyncio.run(query(grant, app, source["op_id"]))
    resolve(SDK, app.key, app.binding)
    require_open_pipe()
    sys.stdout.buffer.write(json.dumps(result, ensure_ascii=False, separators=(",", ":")).encode("utf-8") + b"\n")
    sys.stdout.buffer.flush()


if __name__ == "__main__":
    try:
        main()
    except (EOFError, BrokenPipeError):
        pass
    except Exception:
        sys.exit("Inbox operation not verified")
