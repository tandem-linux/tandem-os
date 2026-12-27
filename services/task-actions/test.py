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
LIST_CREATE, LIST_CHECK, LIST_UNDO = "lists.create", "lists.get_status", "lists.undo"
PREVIEW, ADD = "calendar.preview_reminder", "calendar.create_reminder"
VERIFY, REMOVE = "calendar.get_status", "calendar.undo_reminder"

REVIEW = ((SEARCH, "ok", 5), (SHOW, "ok"))
NOTE = ((CREATE, "created", 2), (CHECK, "created", 2))
LIST = ((LIST_CREATE, "created", 2), (LIST_CHECK, "created", 2))
RESUME = ((LIST_CHECK, "missing"), (CHECK, "created", 2))
PRE_UNDO = ((LIST_CHECK, "created", 2), (CHECK, "created", 2))
REMOVE_LIST = ((LIST_UNDO, "undone"), (LIST_CHECK, "undone"))
REMOVE_NOTE = ((UNDO, "undone"), (CHECK, "undone"))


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

    def dispatch(self, op, actions, task, revision):
        ids = {"task": task, "revision": revision}
        self.send(op=op, **ids)
        for action, status, *count in actions:
            self.seq += 1
            callback = self.read()
            assert callback == {"type": "call", "seq": self.seq, "action": action, **ids}, callback
            self.calls.append(action)
            self.send(seq=self.seq, status=status, count=count[0] if count else 0)
        return ids

    def run(self, op, expected, *actions, task="t1", revision="r1"):
        ids = self.dispatch(op, actions, task, revision)
        result = self.read()
        assert result == {"type": "result", "op": op, "status": expected,
                          "count": result["count"], **ids}, result
        assert type(result["count"]) is int and 0 <= result["count"] <= 2**32 - 1
        return result["count"]

    def disconnect(self, op, pending, *actions):
        ids = self.dispatch(op, actions, "t1", "r1")
        assert self.read() == {"type": "call", "seq": self.seq + 1, "action": pending, **ids}
        self.proc.stdin.close()
        assert self.read() == {"type": "result", "op": op, "status": "unknown", "count": 0, **ids}

    def verify_log(self, calendar):
        # The manager must account for every completed callback, in the same order.
        logs = sorted(self.runtime.glob("td-*/aci/logs/*.jsonl"))
        events = [json.loads(line) for log in logs for line in log.read_text().splitlines()]
        providers = {"Calendar": 4} if calendar else {"Index": 1, "Review": 1, "Notes": 3, "Lists": 3}
        expected = {"org.tandem." + app: count for app, count in providers.items()}
        policy, = self.runtime.glob("td-*/aci/config.toml")
        assert sorted(json.loads(s[3:]) for s in policy.read_text().splitlines()
                      if s.startswith("id=")) == sorted(expected)
        registrations = [e for e in events if e["event"] == "provider.register"]
        assert len(registrations) == len(expected)
        assert {e["app"]: e["actions_count"] for e in registrations if e["allowed"]} == expected
        invocations = [e for e in events if e["event"] == "capability.invoke"]
        assert [e["app"].split(".")[-1].lower() + "." + e["action"] for e in invocations] == self.calls
        assert all(e["ok"] and e["client"] == "tasks" and e["transport"] == "uds" for e in invocations)
        if calendar:
            assert all(e["effect"] == ("read" if action in (PREVIEW, VERIFY) else "write")
                       for e, action in zip(invocations, self.calls))


@contextmanager
def session(success=True, *, calendar=False):
    with tempfile.TemporaryDirectory(prefix="td-test-") as runtime:
        env = {"XDG_RUNTIME_DIR": runtime}
        command = [BINDIR / "tandem-tasks"] + (["--calendar"] if calendar else [])
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=env, bufsize=0) as proc:
            try:
                desktop = Desktop(proc, runtime)
                assert not list(Path(runtime).rglob("manager.sock"))
                yield desktop
                if success:
                    desktop.verify_log(calendar)
            finally:
                proc.stdin.close()
                try:
                    code = proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    raise
                diagnostic = proc.stderr.read()
        assert (code == 0) == success, code
        expected = b"" if success else b"tandem-tasks: private ACI session unavailable or interrupted\n"
        assert diagnostic == expected, diagnostic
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
        d.disconnect("create", CHECK, (CREATE, "created"))


def list_only():
    with session() as d:
        for op in ("create_list", "create_both", "undo_list", "undo_both", "resume_list"):
            d.run(op, "stale")
        d.run("search", "ok", *REVIEW)
        d.run("create_list", "stale", revision="other")
        d.run("create_list", "stale", task="other")
        assert d.run("create_list", "created", *LIST) == 2
        d.run("create_list", "created", (LIST_CHECK, "created", 2))
        d.run("undo", "stale")
        d.run("undo_both", "stale")
        d.run("resume_list", "stale")
        assert CREATE not in d.calls and d.calls.count(LIST_CREATE) == 1
    with session() as d:
        d.run("undo_list", "stale")
        assert d.run("list_status", "created", (LIST_CHECK, "created", 2)) == 2
        d.run("undo_list", "stale", revision="other")
        d.run("undo_list", "undone", *REMOVE_LIST)
        d.run("undo_list", "undone", (LIST_CHECK, "undone"))
        d.run("list_status", "unknown", (LIST_CHECK, "ok"))
        d.run("create_list", "missing", (LIST_CHECK, "missing"))
        assert d.calls.count(LIST_UNDO) == 1 and LIST_CREATE not in d.calls
    with session() as d:
        d.run("search", "ok", *REVIEW)
        d.run("create_list", "cancelled", (LIST_CREATE, "cancelled"))
        d.run("create_list", "missing", (LIST_CHECK, "missing"))
        d.run("list_status", "created", (LIST_CHECK, "created"))
        d.run("undo_list", "changed", (LIST_UNDO, "changed"))
        d.run("undo_list", "changed", (LIST_CHECK, "changed"))
    print("PASS independent list, restart, per-object status, cancellation and guarded undo")


def both_objects():
    with session() as d:
        d.run("search", "ok", *REVIEW)
        d.run("create_both", "stale", task="another")
        assert d.run("create_both", "created", *NOTE, *LIST) == 2
        d.run("create_both", "stale")
        d.run("undo_both", "stale")  # Only the last list verification is current.
        d.run("status", "created", (CHECK, "created", 2))
        d.run("undo_both", "stale", revision="other")
        d.run("undo_both", "undone", *PRE_UNDO, *REMOVE_LIST, (CHECK, "created"), *REMOVE_NOTE)
        d.run("undo_both", "stale")
        assert [a for a in d.calls if a in (CREATE, LIST_CREATE, UNDO, LIST_UNDO)] == [
            CREATE, LIST_CREATE, LIST_UNDO, UNDO]
    with session() as d:
        # The note was taken over between saving and checking: no list write.
        d.run("search", "ok", *REVIEW)
        d.run("create_both", "changed", (CREATE, "created"), (CHECK, "changed"))
        d.run("resume_list", "stale")
        d.run("search", "ok", *REVIEW, task="new")
        d.run("create_both", "denied", (CREATE, "denied"), task="new")
        assert LIST_CREATE not in d.calls
    print("PASS joint creation, note verification before list creation and reverse undo with rechecks")


def partial_failure():
    with session() as d:
        d.run("search", "ok", *REVIEW)
        d.run("create_both", "failed", *NOTE, (LIST_CREATE, "failed"))
        d.run("create_both", "stale")
        d.run("resume_list", "stale")
        d.run("list_status", "missing", (LIST_CHECK, "missing"))
        assert UNDO not in d.calls and d.calls.count(CREATE) == 1
    # Restart both controller and manager. The Qt peer supplies durable status.
    with session() as d:
        d.run("resume_list", "stale")
        d.run("status", "created", (CHECK, "created", 2))
        d.run("resume_list", "stale", task="other")
        assert d.run("resume_list", "created", *RESUME, *LIST) == 2
        d.run("resume_list", "stale")
        d.run("status", "created", (CHECK, "created", 2))
        d.run("resume_list", "created", (LIST_CHECK, "created", 2))
        assert CREATE not in d.calls and d.calls.count(LIST_CREATE) == 1
    with session() as d:
        # Every guard should stop immediately, including a final host-side edit.
        for state in ("unknown", "changed", "denied", "undone"):
            d.run("status", "created", (CHECK, "created"))
            d.run("resume_list", state, (LIST_CHECK, state))
        d.run("status", "created", (CHECK, "created"))
        d.run("resume_list", "changed", (LIST_CHECK, "missing"), (CHECK, "changed"))
        d.run("status", "created", (CHECK, "created"))
        d.run("resume_list", "cancelled", *RESUME, (LIST_CREATE, "cancelled"))
        assert d.calls.count(LIST_CREATE) == 1 and CREATE not in d.calls
    print("PASS partial failure, restart, guarded list-only continuation and no duplicate note")


def undo_takeover():
    # Each script ends exactly where the user's change must stop compensation.
    cases = (
        ("changed", (LIST_CHECK, "changed")),
        ("changed", (LIST_CHECK, "undone")),
        ("missing", (LIST_CHECK, "missing")),
        ("changed", (LIST_CHECK, "created"), (CHECK, "changed")),
        ("changed", (LIST_CHECK, "created"), (CHECK, "undone")),
        ("denied", *PRE_UNDO, (LIST_UNDO, "denied")),
        ("changed", *PRE_UNDO, (LIST_UNDO, "changed")),
        ("unknown", *PRE_UNDO, (LIST_UNDO, "undone"), (LIST_CHECK, "created")),
        ("changed", *PRE_UNDO, *REMOVE_LIST, (CHECK, "changed")),
        ("changed", *PRE_UNDO, *REMOVE_LIST, (CHECK, "created"), (UNDO, "changed")),
    )
    with session() as d:
        for status, *actions in cases:
            d.run("status", "created", (CHECK, "created"))
            d.run("undo_both", status, *actions)
        assert d.calls.count(UNDO) == 1
    print("PASS list and note takeover before, during and after the first compensation")


def list_interruptions():
    with session(False) as d:
        d.run("search", "ok", *REVIEW)
        d.disconnect("create_list", LIST_CHECK, (LIST_CREATE, "created"))
    with session(False) as d:
        d.run("search", "ok", *REVIEW)
        d.disconnect("create_both", LIST_CREATE, *NOTE)
    with session(False) as d:
        d.run("status", "created", (CHECK, "created"))
        d.disconnect("resume_list", LIST_CHECK, *RESUME, (LIST_CREATE, "created"))
    with session(False) as d:
        d.run("list_status", "created", (LIST_CHECK, "created"))
        d.disconnect("undo_list", LIST_CHECK, (LIST_UNDO, "undone"))
    with session(False) as d:
        d.run("status", "created", (CHECK, "created"))
        d.disconnect("undo_both", CHECK, *PRE_UNDO, *REMOVE_LIST)
    with session() as d:
        # The list has already been archived. Repeating undo_both is not success.
        d.run("status", "created", (CHECK, "created"))
        d.run("undo_both", "changed", (LIST_CHECK, "undone"))
        d.run("status", "created", (CHECK, "created"))
        d.run("undo", "undone", *REMOVE_NOTE)
        assert LIST_UNDO not in d.calls
    print("PASS interrupted writes report unknown, partial undo requires a separate confirmation")


def calendar_tasks():
    with session() as d:
        d.run("search", "ok", *REVIEW)
        for op in ("preview_reminder", "create_reminder", "reminder_status", "undo_reminder"):
            d.run(op, "stale")
    with session(calendar=True) as d:
        for op in ("search", "review", "create", "status", "undo", "create_list", "list_status",
                   "undo_list", "create_both", "undo_both", "resume_list", "create_reminder", "undo_reminder"):
            assert d.run(op, "stale") == 0
        assert d.run("preview_reminder", "ok", (PREVIEW, "ok", 1)) == 1
        d.run("create_reminder", "stale", task="t2")
        d.run("create_reminder", "stale", revision="r2")
        d.run("undo_reminder", "stale")
        assert d.run("create_reminder", "created", (ADD, "created", 1), (VERIFY, "created", 1)) == 1
        d.run("create_reminder", "stale")
        d.run("preview_reminder", "stale")
        d.run("undo_reminder", "stale", revision="r2")
        d.run("undo_reminder", "stale", task="t2")
        assert d.run("undo_reminder", "undone", (REMOVE, "undone"), (VERIFY, "undone")) == 0
        d.run("undo_reminder", "stale")
    with session(calendar=True) as d:
        for state, count in (("missing", 0), ("changed", 1), ("undone", 0)):
            assert d.run("reminder_status", state, (VERIFY, state, count)) == count
            d.run("undo_reminder", "stale")
        d.run("reminder_status", "created", (VERIFY, "created", 1))
        d.run("create_reminder", "stale")
        d.run("undo_reminder", "undone", (REMOVE, "undone"), (VERIFY, "undone"))
    print("PASS separate calendar policy, registrations, action effects, review, write checks and restart")


def calendar_interruptions():
    with session(calendar=True) as d:
        for state in ("denied", "stale"):
            d.run("preview_reminder", state, (PREVIEW, state), task="preview-" + state)
            d.run("create_reminder", "stale", task="preview-" + state)
            d.run("preview_reminder", "ok", (PREVIEW, "ok", 1), task=state)
            d.run("create_reminder", state, (ADD, state), task=state)
            d.run("create_reminder", "stale", task=state)
            d.run("reminder_status", "created", (VERIFY, "created", 1))
            d.run("undo_reminder", state, (REMOVE, state))
            d.run("undo_reminder", "stale")
    with session(calendar=True) as d:
        d.run("preview_reminder", "unknown", (PREVIEW, "ok"))
        d.run("create_reminder", "stale")
        d.run("reminder_status", "unknown", (VERIFY, "created"))
        d.run("undo_reminder", "stale")
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1), task="new")
        assert d.run("create_reminder", "changed", (ADD, "created", 1),
                     (VERIFY, "changed", 1), task="new") == 1
        d.run("undo_reminder", "stale", task="new")
        d.run("reminder_status", "created", (VERIFY, "created", 1))
        assert d.run("undo_reminder", "unknown", (REMOVE, "undone"), (VERIFY, "created", 1)) == 0
        d.run("undo_reminder", "stale")
    for outcome in (("missing", 0), ("undone", 0), ("created", 0), ("unknown", 0)):
        with session(calendar=True) as d:
            d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
            assert d.run("create_reminder", "unknown", (ADD, "created", 1), (VERIFY, *outcome)) == 0
            d.run("create_reminder", "stale")
            d.run("undo_reminder", "stale")
    with session(calendar=True) as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.run("create_reminder", "created", (ADD, "unknown"), (VERIFY, "created", 1))
        d.run("undo_reminder", "changed", (REMOVE, "changed", 1))
        d.run("undo_reminder", "stale")
    with session(False, calendar=True) as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.disconnect("create_reminder", ADD)
    with session(False, calendar=True) as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.disconnect("create_reminder", VERIFY, (ADD, "created", 1))
    with session(False, calendar=True) as d:
        d.run("reminder_status", "created", (VERIFY, "created", 1))
        d.disconnect("undo_reminder", VERIFY, (REMOVE, "undone"))
    print("PASS reminder refusal, takeover, inconsistent confirmations and interrupted writes without replay")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("This test needs assertions")
    happy_path()
    interruptions()
    print("PASS private ACI task discovery, search, review, creation, verification, cancellation and undo")
    list_only()
    both_objects()
    partial_failure()
    undo_takeover()
    list_interruptions()
    calendar_tasks()
    calendar_interruptions()
