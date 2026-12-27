#!/usr/bin/env python3
"""Two ordinary file windows with overlapping edits, each using its own private test socket connection."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import tempfile

from service_test import Client, DEFAULT, running


def exercise(binary, root):
    home, cache, config, runtime, work, drafts = [root / name for name in
                                                  ("home", "cache", "cfg", "run", "Work", "Drafts")]
    for path in (home, cache, config, runtime, work, drafts):
        path.mkdir(mode=0o700)
    (work / "note.txt").write_text("firstsample")
    (drafts / "note.txt").write_text("secondsample")
    env = dict(HOME=str(home), XDG_CONFIG_HOME=str(config), XDG_RUNTIME_DIR=str(runtime),
               XDG_CACHE_HOME=str(cache), LANG="C.UTF-8", PATH="/usr/bin:/bin")
    qt = Path(os.getenv("TANDEM_QT_RUNTIME") or binary.parent / "runtime")
    if (qt / "lib").is_dir():
        env.update(LD_LIBRARY_PATH=str(qt / "lib"), QT_PLUGIN_PATH=str(qt / "plugins"))
    hello = dict(op="hello", version=2, store=str(cache), config=str(config))
    query = dict(op="search", tag="lookup", query="secondsample", scope="", image="")
    clear = dict(op="apply", path="", ocr=False, id=2)
    choose = dict(clear, path=str(work))
    pause = dict(op="pause", value=True)
    refresh = dict(op="refresh")
    checks = []

    def read(c):
        c.send(query)
        r = c.wait("results", tag="lookup")
        assert r["revision"] == c.state["revision"] and not r["error"]
        return [e["snippet"] for e in r["entries"]]

    def finish_choice(c, choice):
        basis = c.state["revision"]
        c.send(choice)
        r = c.wait("applied", id=2)
        assert r["ok"] and r["basis"] == basis and r["revision"] == c.state["revision"] != basis
        c.wait("refreshed")

    def expect_cancel(c, frame, op):
        # Model a UI action composed earlier, delivered after another window
        # saved its choice. The service must not reinterpret the old action.
        c.socket.sendall(frame)
        if op == "search":
            r = c.wait("results", tag="lookup")
            assert r["error"] and not r["entries"]
        elif op in ("apply", "options"):
            assert not c.wait("applied", id=2)["ok"]
        else:
            assert c.wait("state").get("stale") is True

    endpoint = runtime / "index.sock"
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(endpoint))
        endpoint.chmod(0o600)
        listener.listen()
        with running(binary, listener, env), Client(endpoint, hello) as a, Client(endpoint, hello) as b:
            assert a.state["version"] == 2 and a.state["revision"] == b.state["revision"]
            empty_choice = a.frame(choose)
            finish_choice(b, choose)
            a.wait("refreshed")
            assert a.state["count"] == 1 and read(a) == []
            checks.append("fresh_choice_visible_in_both_windows")
            options = dict(choose, op="options", grantId=a.state["grantId"])
            queued = [(msg["op"], a.frame(msg)) for msg in (query, clear, options, pause, refresh)]
            saved = a.frame(dict(choose, path=str(drafts)))
            finish_choice(b, dict(choose, path=str(drafts)))
            a.wait("refreshed")
            current = a.state["revision"]
            assert current == b.state["revision"]
            for op, frame in queued:
                expect_cancel(a, frame, op)
                assert not a.state["paused"] and a.state["revision"] == current
                assert read(a) == read(b) == ["secondsample"]
                checks.append("old_" + ("clear" if op == "apply" else op) + "_cancelled")
            expect_cancel(a, saved, "apply")
            checks.append("same_destination_does_not_validate_old_choice")
            finish_choice(b, clear)
            a.wait("refreshed")
            assert not a.state["grantId"] and not a.state["root"]
            expect_cancel(a, empty_choice, "apply")
            assert not a.state["root"]
            checks.append("empty_to_selected_to_empty_stays_empty")
            # A user picked a folder but has not pressed Save. The folder
            # at that path is replaced without any other settings change.
            selected = a.frame(choose)
            work.rename(root / "Previous")
            work.mkdir(mode=0o700)
            (work / "note.txt").write_text("thirdsample")
            expect_cancel(a, selected, "apply")
            assert not a.state["root"]
            checks.append("picker_identity_checked_at_save")
            finish_choice(a, choose)
            b.wait("refreshed")
            assert not read(a) and not read(b)
            checks.append("explicit_reselection_allowed")
            old_grant = a.state["grantId"]
            old_query = a.frame(query)
            finish_choice(b, clear)
            a.wait("refreshed")
            finish_choice(b, choose)
            a.wait("refreshed")
            assert a.state["grantId"] != old_grant
            expect_cancel(a, old_query, "search")
            checks.append("same_path_new_grant_cancels_old_query")
            # Search and settings in one input batch. Until the event loop
            # returns, a completed old search cannot have reached the UI.
            a.send(query, pause)
            result = a.wait("results")
            assert not result["entries"] and result["error"] and a.state["paused"]
            a.wait("refreshed")
            checks.append("in_flight_query_cancelled_on_pause")
            a.send(dict(pause, value=False))
            a.wait("refreshed")
            assert not read(a)
            saved_clear = a.frame(clear)
            grant = a.state["grantId"]
        with running(binary, listener, env), Client(endpoint, hello) as c:
            if c.state["busy"]:
                c.wait("refreshed")
            assert c.state["grantId"] == grant
            expect_cancel(c, saved_clear, "apply")
            assert c.state["root"] == str(work) and c.state["count"] == 1
            checks.append("restart_keeps_grant_but_retires_pending_edits")
            finish_choice(c, clear)
            assert not c.state["root"]
            checks.append("fresh_clear_succeeds")
    assert (drafts / "note.txt").read_text() == "secondsample"
    assert (work / "note.txt").read_text() == "thirdsample"
    assert (root / "Previous/note.txt").read_text() == "firstsample"
    checks.append("all_originals_intact")
    return checks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT)
    if not __debug__:
        parser.error("Run without -O")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="td-queue-", dir="/tmp") as tmp:
        checks = exercise(args.binary.resolve(strict=True), Path(tmp))
    print(json.dumps(dict(sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                          passed=checks), indent=2))
