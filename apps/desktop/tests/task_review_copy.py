"""End-to-end v2 checklist review in task-center's disposable Wayland session."""
import hashlib
import json
from pathlib import Path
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


def check_review_copy(tap, find, wait, capture, inbox, switch, draft, provider):
    db = inbox.parent/("tandem-checklist-"+APP_ID)
    title, items = draft()
    assert not find("inbox-read-copy")
    switch(APP_ID)
    assert draft() == (title, items) and not find("inbox-read-copy")
    tap("inbox-create")
    wait(lambda: find("inbox-read-copy") and find("inbox-undo"))
    assert not find("inbox-copy-title")
    capture("review-offer")
    cmd = [sys.executable, "-IB", provider.with_name("reviewable_inbox.py")]

    def current():
        return json.loads(subprocess.check_output([*cmd, "list", db], text=True, timeout=6))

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
