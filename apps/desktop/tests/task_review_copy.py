"""End-to-end v2 checklist review in task-center's disposable Wayland session."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


APP_ID = "net.example.Travel"


def review_bundle(source, base, sdk):
    # Only the throwaway bundle receives the test registry. The production
    # host has no environment override for the system installation directory.
    bundle = base/"review-desktop"
    bundle.mkdir()
    for name in ("run.sh", "run-indexd.sh", "tandem-os", "tandem-indexd",
                 "aci-manager", "tandem-tasks", "aci-cli", "aci-mcp", "tandem-windows"):
        shutil.copy2(source/name, bundle/name)
    for name in ("qml", "assets", "tools"):
        shutil.copytree(source/name, bundle/name)
    shutil.copytree(sdk, bundle/"sdk/python")
    package = bundle/"registry"/APP_ID
    package.mkdir(parents=True)
    content = (sdk/"reviewable_inbox.py").read_bytes()
    (package/"provider.py").write_bytes(content)
    (package/"app.json").write_text(json.dumps(dict(
        id=APP_ID, name="出行备忘", profile="tandem.checklist.v2",
        sha256=hashlib.sha256(content).hexdigest())))
    # Substitute a test-owned registry only in this isolated installation.
    module = bundle/"tools/checklist_apps.py"
    with module.open("a") as fp:
        fp.write("""
import os
REGISTRY = Path(__file__).resolve().parents[1]/"registry"
def installed():
    trusted(REGISTRY, directory=True)
    return sorted(REGISTRY.iterdir())
def trusted(path, *, directory=False):
    info = path.lstat()
    require(info.st_uid == os.getuid() and not info.st_mode & 0o022)
    require(stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode))
    return info.st_size
""")
    return bundle


def _documents(inbox):
    """Read the disposable desktop's synced stores without opening a second Qt writer."""
    settings = inbox.parents[1]/"config/tandem/desktop.ini"
    lines = settings.read_text().splitlines()

    def raw(key):
        value, = [line.partition("=")[2] for line in lines if line.startswith(key+"=")]
        return value

    # Qt 5 INI strings may wrap JSON and escape Chinese characters as \xhhhh.
    value = re.sub(r"(?<!\\)\\x([0-9a-fA-F]{1,4})", lambda m: r"\u"+m[1].zfill(4),
                   raw("tandem.native.wishes.v1"))
    docs = json.loads(value)
    return raw("tandem.files.v1"), json.loads(docs) if isinstance(docs, str) else docs


def _save_copy(tap, find, wait, capture, inbox, before, current, changed, original_inbox):
    notes, original = before
    source, = [doc for doc in original.values() if doc.get("taskId")]
    assert source["taskId"] == changed["op_id"] and source["taskStatus"] == "created"
    label = changed["items"][0]

    def additions():
        saved_notes, saved = _documents(inbox)
        assert saved_notes == notes and all(saved.get(k) == v for k, v in original.items())
        assert current() == changed, "Third-party copy changed"
        assert _local_inbox(inbox) == original_inbox, "Built-in Inbox changed"
        return {k: v for k, v in saved.items() if k not in original}

    def unselected():
        wait(lambda: find("inbox-select-copy-0"))
        assert not find("inbox-select-copy-1") and not find("inbox-save-copy")
        assert not find("followup-confirm") and not additions()

    def preview():
        tap("inbox-select-copy-0")
        wait(lambda: find("inbox-save-copy"))
        assert not find("followup-confirm") and not additions()
        tap("inbox-save-copy")
        wait(lambda: find("followup-confirm") and find("followup-back"))
        assert find("followup-item-0")[1] == label and not find("followup-item-1")
        assert not find("inbox-save-copy") and not additions()
        title = find("followup-title")[1]
        assert title == "跟进 · " + source["title"]
        return title

    unselected()
    tap("inbox-select-copy-0")
    wait(lambda: find("inbox-save-copy"))
    tap("inbox-select-copy-0")
    unselected()
    preview()
    capture("save-copy-preview")
    tap("followup-back")
    unselected()
    capture("save-copy-cancelled")
    title = preview()
    tap("followup-confirm")
    wait(lambda: find("task-open-list") and find("task-undo"), 15)
    assert not find("task-open-note") and not find("task-review-inbox")
    assert find("task-receipt-title")[1] == title and find("task-undo")[1] == "撤销清单"
    (key, created), = additions().items()
    assert created["id"] == key and created["title"] == title and created["taskStatus"] == "created"
    assert created["taskId"] and created["taskId"] != source["taskId"]
    assert "taskInboxRequested" not in created and "taskChecklistTarget" not in created
    check, = [c["component"]["CheckBox"] for c in created["components"] if "CheckBox" in c["component"]]
    assert check["label"]["literalString"] == label and created["data"][check["value"]["path"]] is False
    capture("save-copy-receipt")
    tap("task-undo")
    wait(lambda: find("清单已归档") and not find("task-undo"), 15)
    (archived_key, archived), = additions().items()
    assert archived_key == key and archived == dict(created, taskStatus="undone", modified=archived["modified"])
    capture("save-copy-undone")
    print("PASS copy-only selection, cancel, separate approval, exact receipt and isolated undo", flush=True)


def _local_inbox(inbox):
    # The first status check may have initialized an empty Inbox. Verify
    # that the existing database stays byte-identical through this flow.
    path = inbox/"inbox.sqlite3"
    return path.read_bytes() if path.exists() else None


def check_review_copy(tap, find, wait, capture, inbox, switch, draft, provider):
    db = inbox.parent/("tandem-checklist-"+APP_ID)
    title, items = draft()
    save_copy = os.environ.get("TANDEM_TEST_SAVE_COPY") == "1"
    if save_copy:
        before = _documents(inbox)
        original_inbox = _local_inbox(inbox)
    assert not find("inbox-read-copy")
    switch(APP_ID)
    assert draft() == (title, items) and not find("inbox-read-copy")
    tap("inbox-create")
    wait(lambda: find("inbox-read-copy") and find("inbox-undo"))
    assert not find("inbox-copy-title")
    capture("review-offer")
    cmd = [sys.executable, "-IB", provider.with_name("reviewable_inbox.py")]

    def current():
        args = [*cmd, "list", db]
        if save_copy:
            args.append("--all")
        return json.loads(subprocess.check_output(args, text=True, timeout=6))

    def edit(row, updated):
        result = subprocess.run([*cmd, "edit", db, row["op_id"], "--if-version", str(row["version"])],
                                input=json.dumps(updated), text=True, check=True, capture_output=True, timeout=6)
        assert json.loads(result.stdout)["status"] == "changed"

    original = current()
    assert original["items"] == items and original["title"] == title
    tap("inbox-read-copy")
    wait(lambda: find("inbox-copy-summary") and find("inbox-read-again"))
    assert not find("inbox-undo") and not find("inbox-create")
    assert current() == original
    if save_copy:
        assert not find("inbox-select-copy-0") and not find("inbox-save-copy")
    capture("review-equal")
    update = dict(title="出行报销 · 核对", items=["补交住宿明细", items[1]])
    edit(original, update)
    changed = current()
    assert changed["count"] == original["count"] and changed["version"] > original["version"]
    tap("inbox-read-again")
    wait(lambda: (row := find("inbox-copy-title")) and row[1] == update["title"])
    assert find("inbox-local-title")[1] == title
    assert find("inbox-copy-item-0")[1] == update["items"][0]
    assert find("inbox-local-item-0")[1] == items[0]
    assert not find("inbox-undo") and not find("inbox-create")
    capture("review-different")
    if save_copy:
        return _save_copy(tap, find, wait, capture, inbox, before, current, changed, original_inbox)
    tap("inbox-recheck")
    wait(lambda: find("inbox-read-copy"))
    assert not find("inbox-copy-title") and not find("inbox-undo")
    tap("inbox-read-copy")
    wait(lambda: find("inbox-copy-summary"))
    tap("inbox-close")
    wait(lambda: not find("inbox-copy-summary"))
    tap("wish-inbox")
    assert draft() == (title, items)
    assert not find("inbox-copy-title") and current() == changed
    print("PASS v2 explicit read, equal-length edit, comparison, close, no changes to either list", flush=True)
