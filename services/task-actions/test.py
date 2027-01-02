#!/usr/bin/env python3
"""Exercise the real ACI client, manager and resident providers with a scripted desktop peer."""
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
VOLUME_PREVIEW, VOLUME_APPLY = "audio.preview_volume", "audio.apply_volume"
VOLUME_CHECK, VOLUME_UNDO = "audio.get_status", "audio.undo_volume"
FOLLOW_TASK = "88888888-1234-4aaa-8aaa-000000000001"
FOLLOW_REV = "88888888-1234-4aaa-baaa-000000000002"
FOLLOW_NEW = "88888888-1234-4aaa-9aaa-000000000003"
ABSENT = (LIST_CHECK, "missing")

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

    def disconnect(self, op, pending, *actions, task="t1", revision="r1"):
        ids = self.dispatch(op, actions, task, revision)
        assert self.read() == {"type": "call", "seq": self.seq + 1, "action": pending, **ids}
        self.proc.stdin.close()
        assert self.read() == {"type": "result", "op": op, "status": "unknown", "count": 0, **ids}

    def verify_log(self, mode):
        # The manager must account for every completed callback, in the same order.
        logs = sorted(self.runtime.glob("td-*/aci/logs/*.jsonl"))
        events = [json.loads(line) for log in logs for line in log.read_text().splitlines()]
        providers = {"tasks": {"Index": 1, "Review": 1, "Notes": 3, "Lists": 3},
                     "calendar": {"Calendar": 4}, "followup": {"Lists": 2},
                     "audio": {"Audio": 4}}[mode]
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
        reads = (SEARCH, CHECK, LIST_CHECK, PREVIEW, VERIFY, VOLUME_PREVIEW, VOLUME_CHECK)
        assert all(e["effect"] == ("read" if action in reads else "write")
                   for e, action in zip(invocations, self.calls))


@contextmanager
def session(success=True, *, mode="tasks"):
    with tempfile.TemporaryDirectory(prefix="td-test-") as runtime:
        env = {"XDG_RUNTIME_DIR": runtime}
        command = [BINDIR / "tandem-tasks"] + ([] if mode == "tasks" else ["--" + mode])
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=env, bufsize=0) as proc:
            try:
                desktop = Desktop(proc, runtime)
                assert not list(Path(runtime).rglob("manager.sock"))
                yield desktop
                if success:
                    desktop.verify_log(mode)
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
        # Desktop approves two out of five rows, without exposing their contents.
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
    # Restart both controller and manager. The desktop peer supplies durable status.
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
    with session(mode="calendar") as d:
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
    with session(mode="calendar") as d:
        for state, count in (("missing", 0), ("changed", 1), ("undone", 0)):
            assert d.run("reminder_status", state, (VERIFY, state, count)) == count
            d.run("undo_reminder", "stale")
        d.run("reminder_status", "created", (VERIFY, "created", 1))
        d.run("create_reminder", "stale")
        d.run("undo_reminder", "undone", (REMOVE, "undone"), (VERIFY, "undone"))
    print("PASS separate calendar policy, registrations, action effects, review, write checks and restart")


def calendar_interruptions():
    with session(mode="calendar") as d:
        for state in ("denied", "stale"):
            d.run("preview_reminder", state, (PREVIEW, state), task="preview-" + state)
            d.run("create_reminder", "stale", task="preview-" + state)
            d.run("preview_reminder", "ok", (PREVIEW, "ok", 1), task=state)
            d.run("create_reminder", state, (ADD, state), task=state)
            d.run("create_reminder", "stale", task=state)
            d.run("reminder_status", "created", (VERIFY, "created", 1))
            d.run("undo_reminder", state, (REMOVE, state))
            d.run("undo_reminder", "stale")
    with session(mode="calendar") as d:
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
        with session(mode="calendar") as d:
            d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
            assert d.run("create_reminder", "unknown", (ADD, "created", 1), (VERIFY, *outcome)) == 0
            d.run("create_reminder", "stale")
            d.run("undo_reminder", "stale")
    with session(mode="calendar") as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.run("create_reminder", "created", (ADD, "unknown"), (VERIFY, "created", 1))
        d.run("undo_reminder", "changed", (REMOVE, "changed", 1))
        d.run("undo_reminder", "stale")
    with session(False, mode="calendar") as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.disconnect("create_reminder", ADD)
    with session(False, mode="calendar") as d:
        d.run("preview_reminder", "ok", (PREVIEW, "ok", 1))
        d.disconnect("create_reminder", VERIFY, (ADD, "created", 1))
    with session(False, mode="calendar") as d:
        d.run("reminder_status", "created", (VERIFY, "created", 1))
        d.disconnect("undo_reminder", VERIFY, (REMOVE, "undone"))
    print("PASS reminder refusal, takeover, inconsistent confirmations and interrupted writes without replay")


def volume_preview(d):
    assert d.run("preview_volume", "ok", (VOLUME_PREVIEW, "ok", 1)) == 1


def volume_apply(d):
    assert d.run("apply_volume", "created", (VOLUME_APPLY, "created", 1),
                 (VOLUME_CHECK, "created", 1)) == 1


def volume_terminal(d, *, applied=False):
    # Check the former next operation first. A wrong command also consumes it.
    writes = ("undo_volume", "apply_volume") if applied else ("apply_volume", "undo_volume")
    for op in (*writes, "preview_volume"):
        assert d.run(op, "stale") == 0
    assert d.run("preview_volume", "stale", task="new") == 0


def audio_tasks():
    for mode in ("tasks", "calendar", "followup"):
        with session(mode=mode) as d:
            for op in ("preview_volume", "apply_volume", "undo_volume"):
                assert d.run(op, "stale") == 0
    with session(mode="audio") as d:
        for op in ("search", "status", "list_status", "preview_reminder", "reminder_status",
                   "preview_followup", "apply_volume", "undo_volume"):
            assert d.run(op, "stale") == 0
        volume_preview(d)
        volume_apply(d)
        assert d.run("undo_volume", "undone", (VOLUME_UNDO, "undone"), (VOLUME_CHECK, "undone")) == 0
        volume_terminal(d)
    # Restarting with the same IDs restores neither a preview nor an undo.
    with session(mode="audio") as d:
        assert d.run("apply_volume", "stale") == 0
        assert d.run("undo_volume", "stale") == 0
    for command in (dict(op="preview_volume", volume=15), dict(op="volume_status")):
        with session(False, mode="audio") as d:
            d.send(**command, task="t1", revision="r1")
            assert d.proc.wait(timeout=5) != 0 and not d.proc.stdout.read()
    for applied, op, change in (
            (False, "apply_volume", {"task": "other"}), (False, "apply_volume", {"revision": "r2"}),
            (False, "undo_volume", {}), (False, "preview_volume", {}), (False, "cancel", {}),
            (True, "undo_volume", {"revision": "r2"}), (True, "undo_volume", {"task": "other"}),
            (True, "apply_volume", {}), (True, "reminder_status", {})):
        with session(mode="audio") as d:
            volume_preview(d)
            if applied:
                volume_apply(d)
            assert d.run(op, "stale", **change) == 0
            volume_terminal(d, applied=applied)
    print("PASS private audio policy, ordered verification, task binding and no recovery or replay")


def audio_interruptions():
    for state, count in (("changed", 1), ("stale", 0), ("denied", 0), ("unknown", 0)):
        with session(mode="audio") as d:
            assert d.run("preview_volume", state, (VOLUME_PREVIEW, state, count)) == count
            volume_terminal(d)
        for undo in (False, True):
            op = "undo_volume" if undo else "apply_volume"
            action = VOLUME_UNDO if undo else VOLUME_APPLY
            expected = (action, "undone") if undo else (action, "created", 1)
            for answers in (((action, state, count),), (expected, (VOLUME_CHECK, state, count))):
                with session(mode="audio") as d:
                    volume_preview(d)
                    if undo:
                        volume_apply(d)
                    assert d.run(op, state, *answers) == count
                    volume_terminal(d, applied=undo)
    for undo in (False, True):
        op = "undo_volume" if undo else "apply_volume"
        action = VOLUME_UNDO if undo else VOLUME_APPLY
        expected = (action, "undone") if undo else (action, "created", 1)
        contrary = (VOLUME_CHECK, "created", 1) if undo else (VOLUME_CHECK, "undone")
        with session(mode="audio") as d:
            volume_preview(d)
            if undo:
                volume_apply(d)
            assert d.run(op, "unknown", expected, contrary) == 0
            volume_terminal(d, applied=True)
        for pending, completed in ((action, ()), (VOLUME_CHECK, (expected,))):
            with session(False, mode="audio") as d:
                volume_preview(d)
                if undo:
                    volume_apply(d)
                d.disconnect(op, pending, *completed)
    with session(mode="audio") as d:
        volume_preview(d)
        assert d.run("apply_volume", "unknown", (VOLUME_APPLY, "created")) == 0
        volume_terminal(d)
    with session(False, mode="audio") as d:
        volume_preview(d)
        ids = d.dispatch("apply_volume", (), "t1", "r1")
        assert d.read() == {"type": "call", "seq": 2, "action": VOLUME_APPLY, **ids}
        d.send(seq=1, status="created", count=1)
        assert d.read() == {"type": "result", "op": "apply_volume", "status": "unknown", "count": 0, **ids}
    print("PASS audio takeover, refusal, uncertain confirmations and disconnected callbacks")


def follow(d, op, expected, *actions, task=FOLLOW_TASK, revision=FOLLOW_REV):
    assert d.run(op, expected, *actions, task=task, revision=revision) == 0


def followup_tasks():
    with tempfile.TemporaryDirectory(prefix="td-test-") as runtime:
        for modes in (("--followup", "--calendar"), ("--calendar", "--followup"),
                      ("--audio", "--calendar"), ("--followup", "--audio")):
            rejected = subprocess.run([BINDIR / "tandem-tasks", *modes], input=b"", capture_output=True,
                                      env={"XDG_RUNTIME_DIR": runtime}, timeout=5)
            assert rejected.returncode != 0 and not rejected.stdout
    with session(False, mode="followup") as d:
        d.send(op="preview_followup", task=FOLLOW_TASK, revision=FOLLOW_REV, items=["test"])
        assert d.proc.wait(timeout=5) != 0 and not d.proc.stdout.read()
    for mode in ("tasks", "calendar"):
        with session(mode=mode) as d:
            follow(d, "preview_followup", "stale")
            follow(d, "create_followup", "stale")
    with session(mode="followup") as d:
        for op in ("search", "review", "create", "status", "undo", "create_list", "list_status",
                   "undo_list", "create_both", "undo_both", "resume_list", "cancel",
                   "preview_reminder", "create_reminder", "reminder_status", "undo_reminder",
                   "create_followup"):
            follow(d, op, "stale")
        for bad in ("a", FOLLOW_TASK.upper(), FOLLOW_TASK.replace("-", ""),
                    FOLLOW_TASK.replace("-4aaa-", "-5aaa-"), FOLLOW_TASK.replace("-8aaa-", "-7aaa-")):
            follow(d, "preview_followup", "stale", task=bad)
            follow(d, "preview_followup", "stale", revision=bad)
        follow(d, "preview_followup", "ok", ABSENT)
        assert d.calls == [LIST_CHECK]
        follow(d, "create_followup", "created", ABSENT, (LIST_CREATE, "created"), (LIST_CHECK, "created"))
        follow(d, "create_followup", "stale")
        follow(d, "preview_followup", "stale", task=FOLLOW_NEW)
        follow(d, "undo_list", "stale")
        assert d.calls == [LIST_CHECK, LIST_CHECK, LIST_CREATE, LIST_CHECK]
    # A new follow-up process may not create over a durable receipt. Normal
    # task-center status plus explicit undo remain available independently.
    with session(mode="followup") as d:
        follow(d, "preview_followup", "stale", (LIST_CHECK, "created"))
        follow(d, "create_followup", "stale")
    with session() as d:
        follow(d, "list_status", "created", (LIST_CHECK, "created"))
        follow(d, "undo_list", "undone", *REMOVE_LIST)
    for op, change in (("preview_followup", {}), ("preview_followup", {"task": FOLLOW_NEW}),
                       ("create_followup", {"revision": FOLLOW_NEW}), ("create_followup", {"task": FOLLOW_NEW}),
                       ("undo_list", {}), ("cancel", {})):
        with session(mode="followup") as d:
            follow(d, "preview_followup", "ok", ABSENT)
            follow(d, op, "stale", **change)
            follow(d, "create_followup", "stale")
            follow(d, "preview_followup", "stale")
    print("PASS isolated follow-up policy, UUID binding, single-use confirmation and separate task-center undo")


def followup_interruptions():
    with session(mode="followup") as d:
        follow(d, "preview_followup", "cancelled", (LIST_CHECK, "cancelled"))
        follow(d, "preview_followup", "stale", task=FOLLOW_NEW)
        follow(d, "create_followup", "stale")
    for status, count, expected in (("created", 0, "stale"), ("changed", 0, "stale"), ("undone", 0, "stale"),
                                    ("denied", 0, "denied"), ("cancelled", 0, "cancelled"),
                                    ("ok", 0, "unknown"), ("missing", 1, "unknown")):
        with session(mode="followup") as d:
            follow(d, "preview_followup", "ok", ABSENT)
            follow(d, "create_followup", expected, (LIST_CHECK, status, count))
            follow(d, "create_followup", "stale")
            assert LIST_CREATE not in d.calls
    for refusal in ("denied", "cancelled", "stale", "failed"):
        with session(mode="followup") as d:
            follow(d, "preview_followup", "ok", ABSENT)
            follow(d, "create_followup", refusal, ABSENT, (LIST_CREATE, refusal))
            follow(d, "create_followup", "stale")
    with session(mode="followup") as d:
        follow(d, "preview_followup", "ok", ABSENT)
        follow(d, "create_followup", "unknown", ABSENT, (LIST_CREATE, "created", 1))
        follow(d, "create_followup", "stale")
    for answer, observed, count, expected in (("unknown", "created", 0, "created"),
                                              ("unknown", "missing", 0, "unknown"),
                                              ("created", "created", 1, "unknown"),
                                              ("created", "changed", 0, "unknown"),
                                              ("created", "missing", 0, "unknown")):
        with session(mode="followup") as d:
            follow(d, "preview_followup", "ok", ABSENT)
            follow(d, "create_followup", expected, ABSENT, (LIST_CREATE, answer), (LIST_CHECK, observed, count))
            follow(d, "create_followup", "stale")
            assert d.calls.count(LIST_CREATE) == 1
    for pending, completed in ((LIST_CHECK, ()), (LIST_CREATE, (ABSENT,)),
                               (LIST_CHECK, (ABSENT, (LIST_CREATE, "created")))):
        with session(False, mode="followup") as d:
            follow(d, "preview_followup", "ok", ABSENT)
            d.disconnect("create_followup", pending, *completed, task=FOLLOW_TASK, revision=FOLLOW_REV)
    with session(False, mode="followup") as d:
        follow(d, "preview_followup", "ok", ABSENT)
        ids = d.dispatch("create_followup", (), FOLLOW_TASK, FOLLOW_REV)
        assert d.read() == {"type": "call", "seq": 2, "action": LIST_CHECK, **ids}
        d.send(seq=1, status="missing", count=0)
        assert d.read() == {"type": "result", "op": "create_followup", "status": "unknown", "count": 0, **ids}
    print("PASS follow-up conflicts, cancelled approvals, uncertain writes, stale sequence and pipe closure")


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
    audio_tasks()
    audio_interruptions()
    followup_tasks()
    followup_interruptions()
