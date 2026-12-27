"""Private example ACI application and local console for one explicit SQLite store."""
import argparse
import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import sqlite3
import stat
import sys
import tempfile

if __name__ == "__main__":  # Support python3 -IB /trusted/path/inbox.py
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from tandem_aci import CallError, PublicError, Session

APP = "org.example.Inbox"
TEXT = {"type": "string"}
OUTPUT = {
    "type": "object", "additionalProperties": False,
    "required": ["op_id", "status", "receipt", "version", "count"],
    "properties": {
        "op_id": TEXT, "status": {"type": "string", "enum": ["created", "changed", "undone", "missing"]},
        "receipt": TEXT, "version": {"type": "integer", "minimum": 0},
        "count": {"type": "integer", "minimum": 0, "maximum": 150},
    },
}


def _action(name, label, **fields):
    properties = {"op_id": TEXT, **fields}
    return {
        "id": name, "name": label, "scope": "global", "version": 1,
        "effect": "read" if name == "get_status" else "write",
        "input": {"type": "object", "properties": properties, "required": list(properties),
                  "additionalProperties": False},
        "output": OUTPUT,
    }


MANIFEST = {
    "id": APP, "name": "本机待办", "description": "在独立的本地待办库创建、核对和归档清单。",
    "actions": [
        _action("create", "新建清单", title=TEXT, items={"type": "array", "items": TEXT}),
        _action("get_status", "核对清单"),
        _action("undo", "归档未修改的清单", receipt=TEXT, expected_version={"type": "integer", "minimum": 1}),
    ],
}

_UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069\ud800-\udfff]")
_APP_ID = 0x54494E42  # TINB
_FILENAME = "inbox.sqlite3"


def _require(condition, code):
    if not condition:
        raise PublicError({"code": code})


def _line(text, limit):
    return isinstance(text, str) and 0 < len(text) <= limit and text.strip() and not _CONTROL.search(text)


def _content(title, items):
    _require(_line(title, 72), "InvalidTitle")
    _require(isinstance(items, list) and 1 <= len(items) <= 150
             and all(_line(item, 90) for item in items), "InvalidItems")
    # Preserve the exact approved text. Never trim, interpolate or evaluate it.
    return json.dumps({"title": title, "items": items}, ensure_ascii=False, separators=(",", ":"))


def _publish(temp, target):
    # Linux renameat2(RENAME_NOREPLACE) makes the database visible in one
    # operation. A link/unlink pair could leave a rejected two-link database
    # after a crash. Never fall back to a rename which replaces an existing file.
    rename = getattr(ctypes.CDLL(None, use_errno=True), "renameat2", None)
    _require(rename is not None, "AtomicPublishUnavailable")
    rename.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
    directory = os.open(target.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        if rename(directory, os.fsencode(temp.name), directory, os.fsencode(target.name), 1):
            code = ctypes.get_errno()
            if code != errno.EEXIST:
                raise OSError(code, os.strerror(code))
            # Another creator won. _store will validate its file before use.
        os.fsync(directory)
    finally:
        os.close(directory)


def _initialize(target):
    fd, name = tempfile.mkstemp(dir=target.parent, prefix=".inbox-init-")
    temp = Path(name)
    try:
        with closing(sqlite3.connect(name, isolation_level=None)) as db:
            db.execute("PRAGMA journal_mode=DELETE")
            db.execute("PRAGMA synchronous=FULL")
            db.execute("BEGIN IMMEDIATE")
            db.execute(f"PRAGMA application_id={_APP_ID}")
            db.execute("PRAGMA user_version=1")
            db.execute("""CREATE TABLE lists (
                op_id TEXT PRIMARY KEY NOT NULL,
                original_hash BLOB NOT NULL,
                receipt TEXT UNIQUE NOT NULL,
                version INTEGER NOT NULL CHECK(version >= 1),
                status TEXT NOT NULL CHECK(status IN ('created','changed','undone')),
                content TEXT NOT NULL
            )""")
            db.commit()
        os.fsync(fd)
        _publish(temp, target)
    finally:
        os.close(fd)
        temp.unlink(missing_ok=True)


def _path(directory, initialize):
    base = Path(directory)
    _require(base.is_absolute() and base == base.resolve(), "PrivateDirectoryRequired")
    if initialize:
        base.mkdir(mode=0o700, exist_ok=True)
    info = base.lstat()
    _require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.geteuid()
             and stat.S_IMODE(info.st_mode) == 0o700, "PrivateDirectoryRequired")
    path = base / _FILENAME
    if initialize and not os.path.lexists(path):
        _initialize(path)
    info = path.lstat()
    _require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid()
             and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o600, "PrivateFileRequired")
    return path


@contextmanager
def _store(directory, *, initialize=False, write=False):
    path = _path(directory, initialize)
    mode = "rw" if write or initialize else "ro"
    db = sqlite3.connect(path.as_uri() + "?mode=" + mode, uri=True, timeout=2, isolation_level=None)
    db.row_factory = sqlite3.Row
    try:
        db.execute("PRAGMA trusted_schema=OFF")
        _require(db.execute("PRAGMA application_id").fetchone()[0] == _APP_ID
                 and db.execute("PRAGMA user_version").fetchone()[0] == 1, "UnrecognizedStore")
        if write:
            db.execute("PRAGMA synchronous=FULL")
            db.execute("BEGIN IMMEDIATE")
        yield db
        if write:
            db.commit()
    finally:
        # Closing an unfinished transaction rolls it back.
        db.close()


def _status(row, op_id):
    if row is None:
        return {"op_id": op_id, "status": "missing", "receipt": "", "version": 0, "count": 0}
    return {"op_id": op_id, "status": row["status"], "receipt": row["receipt"],
            "version": row["version"], "count": len(json.loads(row["content"])["items"])}


def _execute(directory, action, args):
    op_id = args["op_id"]
    _require(isinstance(op_id, str) and _UUID.fullmatch(op_id), "InvalidOperationId")
    _require(action in ("create", "get_status", "undo", "edit"), "UnknownAction")
    if action in ("create", "edit"):
        content = _content(args["title"], args["items"])
    with _store(directory, write=action != "get_status") as db:
        query = "SELECT * FROM lists WHERE op_id=?"
        row = db.execute(query, (op_id,)).fetchone()
        if action == "create":
            fingerprint = hashlib.sha256(content.encode()).digest()
            if row is not None:
                _require(row["original_hash"] == fingerprint, "OperationConflict")
                return _status(row, op_id)
            db.execute("""INSERT INTO lists(op_id,original_hash,receipt,version,status,content)
                          VALUES(?,?,?,1,'created',?)""",
                       (op_id, fingerprint, secrets.token_hex(16), content))
        elif action == "edit":
            _require(row is not None and row["status"] != "undone", "NotActive")
            _require(args.get("expected_version") in (None, row["version"]), "VersionMismatch")
            db.execute("UPDATE lists SET content=?,version=version+1,status='changed' WHERE op_id=?",
                       (content, op_id))
        elif action == "undo" and row is not None:
            _require(args["receipt"] == row["receipt"], "ReceiptMismatch")
            if row["status"] == "changed":
                return _status(row, op_id)
            # A repeated undo must match the original approved version as well.
            original_version = row["version"] - int(row["status"] == "undone")
            _require(args["expected_version"] == original_version, "VersionMismatch")
            if row["status"] == "undone":
                return _status(row, op_id)
            db.execute("UPDATE lists SET status='undone',version=version+1 WHERE op_id=?", (op_id,))
        else:
            return _status(row, op_id)
        return _status(db.execute(query, (op_id,)).fetchone(), op_id)


async def serve(directory):
    """Run a resident provider until its local ACI session closes. Never reconnect silently."""
    async with Session() as app:
        with _store(directory, initialize=True):
            pass
        # Serialize requests even if a client stops waiting while SQLite commits.
        loop = asyncio.get_running_loop()
        with ThreadPoolExecutor(max_workers=1) as worker:
            async def handle(request):
                _require(request["action"] in ("create", "get_status", "undo"), "UnknownAction")
                return await loop.run_in_executor(worker, _execute, directory, request["action"], request["args"])

            await app.register(MANIFEST, handle)
            await app.closed.wait()


def _list(directory, include_archived):
    with _store(directory) as db:
        query = "SELECT * FROM lists"
        if not include_archived:
            query += " WHERE status!='undone'"
        for row in db.execute(query + " ORDER BY rowid"):
            item = _status(row, row["op_id"])
            del item["receipt"]
            yield {**item, **json.loads(row["content"])}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("serve", "list", "edit"):
        cmd = commands.add_parser(name)
        cmd.add_argument("directory", type=Path)
        if name == "list":
            cmd.add_argument("--all", action="store_true", help="include archived lists")
        elif name == "edit":
            cmd.add_argument("op_id")
            cmd.add_argument("--if-version", type=int)
    args = parser.parse_args()
    try:
        if args.command == "serve":
            asyncio.run(serve(args.directory))
        elif args.command == "list":
            for item in _list(args.directory, args.all):
                print(json.dumps(item, ensure_ascii=False))
        else:
            raw = sys.stdin.buffer.read(262145)
            _require(len(raw) <= 262144, "InvalidEdit")
            update = json.loads(raw.decode())
            _require(isinstance(update, dict) and update.keys() == {"title", "items"}, "InvalidEdit")
            result = _execute(args.directory, "edit", dict(update, op_id=args.op_id,
                                                           expected_version=args.if_version))
            del result["receipt"]
            print(json.dumps(result))
    except PublicError as error:
        sys.exit(error.detail["code"])
    except (CallError, OSError, ValueError, RuntimeError, sqlite3.Error, KeyError, TypeError):
        sys.exit("Inbox operation failed. Check the private directory, data and ACI session.")


if __name__ == "__main__":
    main()
