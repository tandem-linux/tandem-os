#!/usr/bin/env python3
"""Exercise search identity and revoked access on a private, paused index."""
import argparse
from contextlib import closing
import ctypes
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile

from service_test import Client, DEFAULT, running


OLD, NEW = "springinventory", "winterinventory"
NESTED, PRIVATE, CONTROL = "subtreeresult", "restrictedresult", "unchangedresult"


def prepare_pair(old, new):
    # Several Linux filesystems stamp both inodes with exactly the same
    # ctime on RENAME_EXCHANGE. Give them identical sizes and mtimes too.
    old.write_text(NEW)
    new.write_text(OLD)
    times = (1_700_000_000_000_000_000,) * 2
    os.utime(old, ns=times)
    os.utime(new, ns=times)
    rename = getattr(ctypes.CDLL(None), "renameat2", None)
    at_fdcwd, exchange = -100, 2
    if not rename or rename(at_fdcwd, bytes(old), at_fdcwd, bytes(new), exchange):
        old.write_text(OLD)
        new.write_text(NEW)
        os.utime(old, ns=times)
        os.utime(new, ns=times)
    first, second = old.stat(), new.stat()
    assert first.st_dev == second.st_dev and first.st_ino != second.st_ino
    assert first.st_size == second.st_size and first.st_mtime_ns == second.st_mtime_ns
    return first, second


def search(client, query):
    client.send(dict(op="search", tag="lookup", query=query, scope="", image=""))
    result = client.wait("results", tag="lookup")
    assert not result["error"], result["error"]
    return result["entries"]


def exact(client, query, path):
    rows = search(client, query)
    return (len(rows) == 1 and rows[0]["path"] == str(path)
            and rows[0]["reason"] == "文稿内容" and rows[0]["snippet"] == query)


def exercise(binary, root, version):
    home, cache, cfg, runtime, folder = [root / n for n in ("home", "cache", "config", "run", "Work")]
    for d in (home, cache, cfg, runtime, folder, folder / "box", root / "incoming"):
        d.mkdir(mode=0o700)
    vault = folder / "vault"
    nested = vault / "inner" / "note.txt"
    nested.parent.mkdir(parents=True)
    private, control = folder / "limit.txt", folder / "keep.txt"
    for path, body in ((nested, NESTED), (private, PRIVATE), (control, CONTROL)):
        path.write_text(body)
    report, replacement = folder / "box/report.txt", root / "incoming/report.txt"
    first, second = prepare_pair(report, replacement)
    collision = first.st_ctime_ns == second.st_ctime_ns

    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    qt = Path(os.environ.get("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=version, store=str(cache), config=str(cfg))
    endpoint = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        with running(binary, listener, env), Client(endpoint, hello) as c:
            c.apply(folder)
            c.wait("refreshed")
            c.send(dict(op="pause", value=True))
            c.wait("state", paused=True)
            c.wait("refreshed")
            assert exact(c, OLD, report) and not search(c, NEW)
            assert exact(c, NESTED, nested) and exact(c, PRIVATE, private)
            assert exact(c, CONTROL, control)

        # Move whole parent directories. Renaming the files themselves would
        # update their ctime. The service must revalidate even after a restart.
        report.parent.rename(root / "outgoing")
        replacement.parent.rename(report.parent)
        now = report.stat()
        assert now.st_ino == second.st_ino and now.st_ctime_ns == second.st_ctime_ns
        if not collision:
            # Emulate only the clock collision in the stopped test database.
            # The actual directory swap, inode and permissions remain real.
            db = cache / "tandem/file-index/local-v1.sqlite"
            with closing(sqlite3.connect(db.as_uri() + "?mode=rw", uri=True)) as conn:
                with conn:
                    row = conn.execute("UPDATE files SET ctime=? WHERE path=? AND ctime=?",
                                       (now.st_ctime_ns, str(report), first.st_ctime_ns))
                    assert row.rowcount == 1
        with running(binary, listener, env), Client(endpoint, hello) as c:
            assert c.state["paused"] and exact(c, CONTROL, control)
            checks = {
                "stale_content_hidden": not search(c, OLD),
                "stale_name_hidden": not search(c, report.name),
                "new_content_waits_for_refresh": not search(c, NEW),
            }
            try:
                vault.chmod(0o111)
                private.chmod(0)
                if os.access(vault, os.R_OK) or os.access(private, os.R_OK):
                    raise RuntimeError("Run as an unprivileged user without DAC override")
                assert os.access(nested, os.R_OK), "the nested file must remain directly readable"
                checks.update(unlistable_ancestor_hidden=not search(c, NESTED),
                              unreadable_file_hidden=not search(c, PRIVATE),
                              unchanged_visible=exact(c, CONTROL, control))
            finally:
                vault.chmod(0o700)
                private.chmod(0o600)
            c.send(dict(op="pause", value=False))
            c.wait("state", paused=False)
            c.wait("refreshed")
            checks.update(old_removed=not search(c, OLD),
                          new_indexed=exact(c, NEW, report),
                          access_restored=exact(c, NESTED, nested) and exact(c, PRIVATE, private))
            c.apply("")
    assert report.read_text() == NEW and (root / "outgoing/report.txt").read_text() == OLD
    return dict(sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                ctime_match="filesystem" if collision else "simulated_in_stopped_cache",
                checks=checks, passed=all(checks.values()))


def run(binary, version=2):
    with tempfile.TemporaryDirectory(prefix="td-id-", dir="/tmp") as tmp:
        return exercise(binary.resolve(strict=True), Path(tmp), version)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    parser.add_argument("--before", type=Path, help="Optional comparison build, reported only")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without -O")
    result = {}
    if args.before:
        result["before"] = run(args.before, version=1)
    result["candidate"] = run(args.binary)
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["candidate"]["passed"] else 1)
