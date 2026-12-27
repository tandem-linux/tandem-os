#!/usr/bin/env python3
"""Exercise the real ACI client, manager and resident providers with a scripted Qt peer."""
import json
import select
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

BINDIR = Path(sys.argv[1]).resolve()
SEARCH, SHOW = "index.search", "review.show"
CREATE, CHECK, UNDO = "notes.create_draft", "notes.get_status", "notes.undo"


class Desktop:
    def __init__(self, proc, runtime):
        self.proc = proc
        self.runtime = Path(runtime)
        self.seq = 0
        self.calls = []
        assert self.read() == {"type": "ready"}

    def read(self):
        assert select.select([self.proc.stdout], [], [], 15)[0], "controller timed out"
        row = self.proc.stdout.readline(1025)
        assert row.endswith(b"\n"), ("unexpected end of controller output", row)
        return json.loads(row)

    def send(self, **payload):
        self.proc.stdin.write(json.dumps(payload).encode() + b"\n")
        self.proc.stdin.flush()

    def run(self, op, expected, *actions, task="t1", revision="r1"):
        ids = {"task": task, "revision": revision}
        self.send(op=op, **ids)
        for action, status, *count in actions:
            self.seq += 1
            callback = self.read()
            assert callback == {"type": "call", "seq": self.seq, "action": action, **ids}, callback
            self.calls.append(action)
            self.send(seq=self.seq, status=status, count=count[0] if count else 0)
        result = self.read()
        assert result == {"type": "result", "op": op, "status": expected,
                          "count": result["count"], **ids}, result
        return result["count"]


@contextmanager
def session(success=True):
    with tempfile.TemporaryDirectory(prefix="td-test-") as runtime:
        env = {"XDG_RUNTIME_DIR": runtime}
        with subprocess.Popen([BINDIR / "tandem-tasks"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=env, bufsize=0) as proc:
            try:
                desktop = Desktop(proc, runtime)
                assert not list(Path(runtime).rglob("manager.sock"))
                yield desktop
            finally:
                proc.stdin.close()
                try:
                    code = proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    raise
        assert (code == 0) == success, code
        assert not list(Path(runtime).iterdir()), "session directory survived controller exit"


def happy_path():
    with session() as d:
        assert d.run("search", "ok", (SEARCH, "ok", 5), (SHOW, "ok")) == 5
        assert d.run("review", "ok", (SHOW, "ok")) == 5
        d.run("create", "stale", task="other")
        d.run("create", "stale", revision="other")
        # Qt approves two out of five rows, without exposing their contents.
        assert d.run("create", "created", (CREATE, "created", 2), (CHECK, "created", 2)) == 2
        d.run("create", "created", (CHECK, "created"))
        d.run("undo", "undone", (UNDO, "undone"), (CHECK, "undone"))
        d.run("undo", "undone", (CHECK, "undone"))
        # The private manager records each completed dispatch. No direct Qt fallback.
        manager_log = sorted(d.runtime.glob("td-*/aci/logs/*.jsonl"))
        events = [json.loads(line) for log in manager_log for line in log.read_text().splitlines()]
        invocations = [e for e in events if e["event"] == "capability.invoke"]
        assert [e["app"].split(".")[-1].lower() + "." + e["action"] for e in invocations] == d.calls
        assert all(e["ok"] and e["client"] == "tasks" and e["transport"] == "uds" for e in invocations)


def interruptions():
    with session() as d:
        d.run("create", "stale")
        d.run("search", "empty", (SEARCH, "ok"))
        d.run("create", "stale")
        d.run("search", "empty", (SEARCH, "empty"))
        d.run("search", "denied", (SEARCH, "denied"))
        d.run("search", "stale", (SEARCH, "ok", 3), (SHOW, "stale"))
        d.run("create", "stale")
        d.run("search", "ok", (SEARCH, "ok", 1), (SHOW, "ok"))
        d.run("cancel", "cancelled")
        d.run("create", "stale")
        d.run("search", "ok", (SEARCH, "ok", 1), (SHOW, "ok"), task="t2")
        d.run("create", "cancelled", (CREATE, "cancelled"), task="t2")
        d.run("create", "missing", (CHECK, "missing"), task="t2")
        d.run("search", "ok", (SEARCH, "ok", 2), (SHOW, "ok"), revision="r2")
        d.run("create", "unknown", (CREATE, "created"), (CHECK, "unknown"), revision="r2")
        d.run("create", "changed", (CHECK, "changed"), revision="r2")
    with session() as d:
        d.run("status", "created", (CHECK, "created"))
        d.run("undo", "changed", (UNDO, "changed"))
        d.run("undo", "changed", (CHECK, "changed"))
    with session() as d:
        # A new process can observe and undo an existing, unchanged note.
        d.run("undo", "stale")
        d.run("status", "created", (CHECK, "created"))
        d.run("undo", "undone", (UNDO, "undone"), (CHECK, "undone"))
    with session(False) as d:
        d.send(op="search", task="t1", revision="r1")
        call = d.read()
        d.send(seq=call["seq"] + 1, status="ok", count=1)
        assert d.read()["status"] == "failed"
    with session(False) as d:
        d.run("search", "ok", (SEARCH, "ok", 2), (SHOW, "ok"))
        d.send(op="create", task="t1", revision="r1")
        creation = d.read()
        assert creation["action"] == CREATE
        d.send(seq=creation["seq"], status="created")
        assert d.read()["action"] == CHECK
        d.proc.stdin.close()
        assert d.read()["status"] == "unknown"


if __name__ == "__main__":
    happy_path()
    interruptions()
    print("PASS private ACI task discovery, search, review, creation, verification, cancellation and undo")
