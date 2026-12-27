"""Optional tandem.checklist.v2 provider. Copy this file as provider.py."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import inbox
from inbox import _require
from tandem_aci import CallError, PublicError, Session

APP = "net.example.Travel"
PROFILE = "tandem.checklist.v2"
MANIFEST = deepcopy(inbox.MANIFEST)
MANIFEST.update(id=APP, name="出行备忘", description="在本机保存出行清单，核对副本或归档未修改的清单。")
_actions = {spec["id"]: spec for spec in MANIFEST["actions"]}
_fields = _actions["create"]["input"]["properties"]
MANIFEST["actions"].append({
    "id": "read_copy", "name": "核对清单副本", "scope": "global", "version": 1, "effect": "read",
    "input": deepcopy(_actions["undo"]["input"]),
    "output": {
        **inbox.OUTPUT,
        "required": [*inbox.OUTPUT["required"], "title", "items"],
        "properties": {**inbox.OUTPUT["properties"], "title": _fields["title"], "items": _fields["items"]},
    },
})


def _read_copy(directory, args):
    op_id, receipt, version = args["op_id"], args["receipt"], args["expected_version"]
    _require(isinstance(receipt, str) and re.fullmatch("[0-9a-f]{32}", receipt), "ReceiptMismatch")
    _require(type(version) is int and version >= 1, "VersionMismatch")
    # A single row in a read-only SQLite snapshot supplies both the receipt
    # and the text. Never assemble a copy from a separate status/list pair.
    with inbox._store(directory) as db:
        db.execute("BEGIN")
        row = db.execute("""SELECT op_id, receipt, version, status, original_hash, content
                            FROM lists WHERE op_id=? AND length(CAST(content AS BLOB)) <= 65536""",
                         (op_id,)).fetchone()
        _require(row is not None and row["op_id"] == op_id
                 and row["status"] in ("created", "changed"), "NotActive")
        _require(row["receipt"] == receipt, "ReceiptMismatch")
        _require(type(row["version"]) is int and row["version"] == version, "VersionMismatch")
        _require(isinstance(row["content"], str), "InvalidCopy")
        try:
            data = json.loads(row["content"])
        except (ValueError, RecursionError):
            raise PublicError({"code": "InvalidCopy"}) from None
        _require(isinstance(data, dict) and data.keys() == {"title", "items"}, "InvalidCopy")
        content = inbox._content(data["title"], data["items"])
        _require(content == row["content"], "InvalidCopy")
        if row["status"] == "created":
            _require(version == 1 and row["original_hash"] == hashlib.sha256(content.encode()).digest(),
                     "InvalidCopy")
        else:
            _require(version > 1, "InvalidCopy")
        return dict(op_id=op_id, receipt=receipt, version=version, status=row["status"],
                    count=len(data["items"]), **data)


def _execute(directory, action, args):
    _require(action in ("get_status", "read_copy", "create", "undo"), "UnknownAction")
    op_id = args["op_id"]
    _require(isinstance(op_id, str) and inbox._UUID.fullmatch(op_id), "InvalidOperationId")
    # Registration and reads must also work on first use without creating a
    # store. Only a validated create may initialize one.
    if action == "create":
        inbox._content(args["title"], args["items"])
        with inbox._store(directory, initialize=True):
            pass
        return inbox._execute(directory, action, args)
    try:
        if action == "read_copy":
            return _read_copy(directory, args)
        return inbox._execute(directory, action, args)
    except FileNotFoundError:
        _require(action != "read_copy", "NotActive")
        return inbox._status(None, op_id)


async def serve(directory):
    async with Session() as app:
        loop = asyncio.get_running_loop()
        with ThreadPoolExecutor(max_workers=1) as worker:
            async def handle(request):
                return await loop.run_in_executor(worker, _execute, directory, request["action"], request["args"])

            await app.register(MANIFEST, handle)
            await app.closed.wait()


if __name__ == "__main__":
    if sys.argv[1:2] in (["list"], ["edit"]):
        inbox.main()
    elif len(sys.argv) == 3 and sys.argv[1] == "serve":
        try:
            asyncio.run(serve(Path(sys.argv[2])))
        except (CallError, PublicError, OSError, RuntimeError, ValueError, KeyError, sqlite3.Error):
            sys.exit("Travel provider unavailable. Check the private ACI session.")
    else:
        sys.exit("Usage: provider.py serve DIRECTORY | list DIRECTORY [--all] | "
                 "edit DIRECTORY OP_ID [--if-version N]")
