#!/usr/bin/env python3
"""Exercise the lifetime of an index-directory selection, using only private files."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
import uuid

from service_test import Client, DEFAULT, running


def exercise(binary, root, old=None):
    home, cache, cfg, runtime, folder = [root / n for n in ("home", "cache", "prefs", "run", "Work")]
    for p in (home, cache, cfg, runtime, folder):
        p.mkdir(mode=0o700)
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(cfg), XDG_CACHE_HOME=str(cache),
               XDG_RUNTIME_DIR=str(runtime), PATH="/usr/bin:/bin", LANG="C.UTF-8")
    qt = Path(os.environ.get("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=2, store=str(cache), config=str(cfg))
    endpoint = runtime / "index.sock"
    db = cache / "tandem/file-index/local-v1.sqlite"
    ini = cfg / "tandem/file-index.ini"
    checks = []

    def lookup(c, text, blocked=False):
        c.send(dict(op="search", tag="grant-check", query=text, scope="", image=""))
        r = c.wait("results", tag="grant-check")
        assert bool(r["error"]) == blocked, r
        if blocked:
            assert not r["entries"]
        return [e["snippet"] for e in r["entries"]]

    def grant(c, text):
        c.apply(folder)
        c.wait("refreshed")
        value = c.state["grantId"]
        assert str(uuid.UUID(value)) == value and c.state["count"] == 1
        assert lookup(c, text) == [text]
        return value

    def options(c, key, ok=False):
        c.send(dict(op="options", id=21, path=str(folder), grantId=key, ocr=False))
        c.wait("applied", id=21, ok=ok)
        if ok:
            c.wait("refreshed")

    def invalid(c):
        if c.state["busy"] or c.state["grantId"]:
            c.wait("state", grantId="", busy=False)
        assert c.state["root"] == str(folder) and not c.state["count"], c.state
        assert "重新选择" in c.state["status"], c.state
        lookup(c, "report", True)
        assert "grantId=" not in ini.read_text()

    def replace(name, text):
        folder.rename(root / name)
        folder.mkdir(mode=0o700)
        (folder / "report.txt").write_text(text)

    def no_scan():
        with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as conn:
            assert conn.execute("select body from files").fetchall() == [(original,)]
        conn.close()

    original, second, third = "originalfile", "differentdata", "unselecteddata"
    (folder / "report.txt").write_text(original)
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        if old:
            with running(old, listener, env), Client(endpoint, dict(hello, version=1)) as c:
                c.apply(folder)
                c.wait("refreshed")
                assert lookup(c, original) == [original]
            assert "grantId=" not in ini.read_text()
            with running(binary, listener, env), Client(endpoint, hello) as c:
                invalid(c)
                assert db.is_file()
                checks.append("legacy_path_is_not_consent")
        with running(binary, listener, env), Client(endpoint, hello) as c:
            original_id = grant(c, original)
            options(c, original_id, True)
            assert grant(c, original) == original_id
            checks.append("unchanged_root_keeps_grant")
        with running(binary, listener, env), Client(endpoint, hello) as c:
            assert lookup(c, original) == [original] and c.state["grantId"] == original_id
            checks.append("restart_keeps_same_object")
            c.send(dict(op="pause", value=True))
            c.wait("state", paused=True)
            c.wait("refreshed")
            replace("first", second)
            options(c, original_id)
            lookup(c, original, True)
            invalid(c)
            no_scan()
            checks.append("paused_root_swap_denied_on_read")
            c.send(dict(op="pause", value=False))
            c.wait("state", paused=False)
            c.wait("refreshed")
            invalid(c)
            c.send(dict(op="refresh"))
            c.wait("refreshed")
            invalid(c)
            no_scan()
            checks.append("resume_refresh_cannot_rebind")
        with running(binary, listener, env), Client(endpoint, hello) as c:
            invalid(c)
            no_scan()
            checks.append("restart_after_revocation_blocked")
            key = grant(c, second)
            assert key != original_id and not lookup(c, original)
            options(c, original_id)
            assert lookup(c, second) == [second]
            checks.append("explicit_grant_rotates_id_and_drops_stale_options")
            replace("second", third)
            c.wait("state", busy=False, grantId="")
            invalid(c)
            checks.append("live_watcher_revokes_before_query")
            assert grant(c, third) != key
        replace("third", "offlinechange")
        with running(binary, listener, env), Client(endpoint, hello) as c:
            invalid(c)
            checks.append("offline_root_swap_denied_at_startup")
            c.apply("")
            assert not db.exists() and not c.state["grantId"] and not c.state["root"]
            checks.append("purge_after_detachment")
            if old:
                grant(c, "offlinechange")
        if old:
            with running(old, listener, env), Client(endpoint, dict(hello, version=1)) as c:
                assert not c.state["root"]
                checks.append("downgrade_has_no_ambient_root")
                c.apply(folder)
                c.wait("refreshed")
                c.apply("")
                assert not db.exists()
            with running(binary, listener, env), Client(endpoint, hello) as c:
                invalid(c)
                assert not db.exists()
                checks.append("downgrade_purge_does_not_recreate_cache")
                c.apply("")
    assert [(root / name / "report.txt").read_text() for name in ("first", "second", "third", "Work")] == [
        original, second, third, "offlinechange"]
    checks.append("source_files_intact")
    return checks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    parser.add_argument("--legacy", type=Path, help="Optional pre-grant service to seed a legacy profile")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Run without -O")
    with tempfile.TemporaryDirectory(prefix="td-grant-", dir="/tmp") as tmp:
        checks = exercise(args.binary.resolve(strict=True), Path(tmp),
                          args.legacy.resolve(strict=True) if args.legacy else None)
    print(json.dumps(dict(sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                          passed=checks), indent=2))
