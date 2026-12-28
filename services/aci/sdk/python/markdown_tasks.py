"""A local ACI checklist provider with editable Markdown and private receipts."""
import argparse
import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
import ctypes
import fcntl
import hashlib
import json
import os
from pathlib import Path
import secrets
import sqlite3
import stat
import string
import sys

if __name__ == "__main__":  # python3 -IB /trusted/path/markdown_tasks.py
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import inbox
from inbox import _require
from tandem_aci import CallError, PublicError, Session

APP = "org.tandem.Markdown"
MANIFEST = {
    "id": APP, "name": "Markdown 清单",
    "description": "在本机创建、核对和归档可直接编辑的 Markdown 清单。",
    "actions": inbox.MANIFEST["actions"],
}
_ESCAPE = str.maketrans({**{c: "\\" + c for c in string.punctuation},
                         "&": "&amp;", "<": "&lt;", ">": "&gt;"})


def _markdown(title, items):
    lines = ["# " + title.translate(_ESCAPE), ""]
    lines.extend("- [ ] " + item.translate(_ESCAPE) for item in items)
    return ("\n".join(lines) + "\n").encode("utf-8")


@contextmanager
def _directory(path, create=False):
    """Walk without following links. Read requests never mkdir, even for HOME/Documents."""
    _require(path.is_absolute() and ".." not in path.parts and len(path.parts) > 1,
             "PrivateDirectoryRequired")
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
    fd = os.open("/", flags)
    try:
        for name in path.parts[1:]:
            try:
                child = os.open(name, flags, dir_fd=fd)
            except FileNotFoundError:
                if not create:
                    yield None
                    return
                try:
                    os.mkdir(name, 0o700, dir_fd=fd)
                    os.fsync(fd)
                except FileExistsError:  # Another process created it. Validate below.
                    pass
                child = os.open(name, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        info = os.fstat(fd)
        _require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700,
                 "PrivateDirectoryRequired")
        yield fd
    finally:
        os.close(fd)


def _move(src, name, dst, target):
    """One same-filesystem rename, never replace a user's file or link."""
    rename = getattr(ctypes.CDLL(None, use_errno=True), "renameat2", None)
    _require(rename is not None, "AtomicPublishUnavailable")
    rename.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
    if rename(src, os.fsencode(name), dst, os.fsencode(target), 1):  # RENAME_NOREPLACE
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))
    os.fsync(dst)
    os.fsync(src)


def _exists(directory, name):
    if directory is None:
        return False
    try:
        os.stat(name, dir_fd=directory, follow_symlinks=False)
        return True
    except FileNotFoundError:
        return False


def _match(directory, name, meta, *, renamed=False):
    """An equal-looking replacement or a write followed by a revert is an edit."""
    if directory is None:
        return None
    try:
        info = os.stat(name, dir_fd=directory, follow_symlinks=False)
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid()
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_nlink != 1
                or info.st_ino != meta["ino"] or info.st_size != meta["size"]
                or info.st_mtime_ns != meta["mtime"]
                or (not renamed and info.st_ctime_ns != meta["ctime"])):
            return None
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(fd, "rb") as stream:
            digest = hashlib.sha256(stream.read(info.st_size + 1)).hexdigest()
            after = os.fstat(fd)
        if (os.path.samestat(info, after) and info.st_ctime_ns == after.st_ctime_ns
                and digest == meta["sha256"]):
            return after.st_ctime_ns
    except FileNotFoundError:
        pass
    return None


def _stage(state, temporary, body, count):
    fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=state)
    with os.fdopen(fd, "wb") as stream:
        stream.write(body)
        stream.flush()
        os.fsync(fd)
        info = os.fstat(fd)
    os.fsync(state)
    return {"phase": "publishing", "count": count, "sha256": hashlib.sha256(body).hexdigest(),
            "ino": info.st_ino, "size": info.st_size, "mtime": info.st_mtime_ns,
            "ctime": info.st_ctime_ns}


def _checkpoint(db, op_id, meta):
    # Commit intent BEFORE touching a visible file. The directory lock spans
    # both transactions. A read after a crash can infer which side of the
    # no-replace rename won without replaying it or rewriting the receipt.
    db.execute("UPDATE lists SET content=? WHERE op_id=?", (json.dumps(meta), op_id))
    db.commit()
    db.execute("BEGIN IMMEDIATE")


def _inspect(root, state, archive, name, temporary, meta):
    phase = meta["phase"]
    if phase == "publishing" and _match(state, temporary, meta) is not None:
        return "changed" if _exists(root, name) else "missing"
    if phase == "archiving" and not _exists(root, name):
        return "undone" if _match(archive, name, meta, renamed=True) is not None else "changed"
    if _match(root, name, meta, renamed=phase == "publishing") is None:
        return "changed"
    return "created"


def _archive(db, base, root, op_id, meta):
    name = op_id + ".md"
    with _directory(base / "archive", True) as target:
        _require(not _exists(target, name), "FileConflict")
        meta["phase"] = "archiving"
        _checkpoint(db, op_id, meta)
        if _match(root, name, meta) is None:
            return "changed"
        _move(root, name, target, name)
        if _match(target, name, meta, renamed=True) is not None:
            return "undone"
        # A concurrent save won the race. Put it back only if the former
        # path is still free. No files are ever overwritten or unlinked.
        _move(target, name, root, name)
        return "changed"


def _execute(directory, action, args):
    op_id = args["op_id"]
    _require(isinstance(op_id, str) and inbox._UUID.fullmatch(op_id), "InvalidOperationId")
    _require(action in ("create", "get_status", "undo"), "UnknownAction")
    create = action == "create"
    if create:
        content = inbox._content(args["title"], args["items"])
        fingerprint = hashlib.sha256(content.encode()).digest()
    missing = inbox._status(None, op_id)
    base = Path(directory)
    name = op_id + ".md"
    with ExitStack() as stack:
        root = stack.enter_context(_directory(base, create))
        if root is None:
            return missing
        fcntl.flock(root, fcntl.LOCK_EX)
        state = stack.enter_context(_directory(base / ".state", create))
        if state is None or (not create and not _exists(state, inbox._FILENAME)):
            return missing
        archive = stack.enter_context(_directory(base / "archive"))
        write = action != "get_status"
        # Keep the receipt terminal once a read observes takeover or a completed
        # archive. Coarse filesystem timestamps can hide a later byte-for-byte
        # revert. Status never creates a store or writes to the Markdown file.
        db = stack.enter_context(inbox._store(base / ".state", initialize=create, write=True))
        row = db.execute("SELECT * FROM lists WHERE op_id=?", (op_id,)).fetchone()
        if row is None:
            if not create:
                return missing
            _require(not _exists(root, name) and not _exists(archive, name), "FileConflict")
            receipt = secrets.token_hex(16)
            temporary = receipt + ".pending"
            body = _markdown(args["title"], args["items"])
            meta = _stage(state, temporary, body, len(args["items"]))
            db.execute("""INSERT INTO lists(op_id,original_hash,receipt,version,status,content)
                          VALUES(?,?,?,1,'created',?)""", (op_id, fingerprint, receipt, "{}"))
            _checkpoint(db, op_id, meta)
            status = "missing"
        else:
            receipt = row["receipt"]
            temporary = receipt + ".pending"
            meta = json.loads(row["content"])
            _require(meta.get("phase") in ("active", "publishing", "archiving")
                     and len(receipt) == 32 and all(c in "0123456789abcdef" for c in receipt),
                     "UnrecognizedStore")
            if create:
                _require(row["original_hash"] == fingerprint, "OperationConflict")
            status = row["status"]
            if status == "created":
                status = _inspect(root, state, archive, name, temporary, meta)

        if status == "missing":
            if not create:
                return missing
            _require(not _exists(archive, name) and _match(state, temporary, meta) is not None,
                     "FileConflict")
            _move(state, temporary, root, name)
            status = "created"
        if status == "created" and write:
            stamp = _match(root, name, meta, renamed=meta["phase"] == "publishing")
            if stamp is None:
                status = "changed"
            else:
                meta.update(phase="active", ctime=stamp)
        if action == "undo":
            _require(args["receipt"] == receipt, "ReceiptMismatch")
            if status != "changed":
                _require(type(args["expected_version"]) is int and args["expected_version"] == 1,
                         "VersionMismatch")
            if status == "created":
                status = _archive(db, base, root, op_id, meta)
        version = 1 if status == "created" else 2
        if write or (row["status"] == "created" and status in ("changed", "undone")):
            db.execute("UPDATE lists SET status=?,version=?,content=? WHERE op_id=?",
                       (status, version, json.dumps(meta), op_id))
        return {"op_id": op_id, "status": status, "receipt": receipt,
                "version": version, "count": meta["count"]}


async def serve(directory):
    async with Session() as app:
        with _directory(Path(directory)):
            pass
        loop = asyncio.get_running_loop()
        with ThreadPoolExecutor(max_workers=1) as worker:
            async def handle(request):
                return await loop.run_in_executor(worker, _execute, directory, request["action"], request["args"])

            await app.register(MANIFEST, handle)
            await app.closed.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["serve"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    try:
        asyncio.run(serve(args.directory))
    except PublicError as error:
        sys.exit(error.detail["code"])
    except (CallError, OSError, ValueError, RuntimeError, sqlite3.Error, KeyError, TypeError):
        sys.exit("Markdown operation failed. Check the private directory and ACI session.")


if __name__ == "__main__":
    main()
