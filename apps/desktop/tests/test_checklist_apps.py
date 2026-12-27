"""Exercise live registration, package updates and approvals without a system install."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import select
import sqlite3
import subprocess
import sys
import tempfile
import uuid

APP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(APP / "tools"))
import checklist_apps as registry

# Only this test harness substitutes a temporary, user-owned installation root.
# The executable host never consumes a registry path from the environment.
HARNESS = """
import sys, os, stat
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import checklist_apps as registry
import inbox_host
root = Path(sys.argv[2])
def fixture(path, *, directory=False):
    info = path.lstat()
    registry.require(info.st_uid == os.getuid() and not info.st_mode & 0o022)
    registry.require(stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode))
    return info.st_size
registry.trusted = fixture
registry.installed = lambda: sorted(root.iterdir())
try:
    inbox_host.main()
except EOFError:
    pass
except Exception:
    sys.exit(1)
"""
EXTERNAL = "net.example.Travel"
SOURCE = """
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
import inbox
inbox.APP = 'net.example.Travel'
inbox.MANIFEST.update(id=inbox.APP, name='出行备忘')
inbox.main()
"""


@contextmanager
def host(home, packages):
    env = {"HOME": str(home), "LANG": "C.UTF-8", "PATH": "/usr/bin:/bin"}
    with subprocess.Popen(["/usr/bin/python3", "-IB", "-c", HARNESS, APP/"tools", packages],
                          env=env, cwd="/", text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        def call(message, *, rejected=False):
            print(json.dumps(message), file=proc.stdin, flush=True)
            assert select.select([proc.stdout], [], [], 18)[0], "checklist host timed out"
            line = proc.stdout.readline()
            if rejected:
                assert not line and proc.wait(timeout=4) == 1
                return
            assert line, "checklist host closed without a response"
            return json.loads(line)

        try:
            yield call
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise
            assert not proc.stderr.read()


def test(root):
    home = root / "home"
    home.mkdir()
    packages = root / "packages"
    pkg = packages / EXTERNAL
    pkg.mkdir(parents=True)
    program = pkg / "provider.py"
    meta = pkg / "app.json"

    def install(source=SOURCE, name="出行备忘"):
        program.write_text(source)
        meta.write_text(json.dumps(dict(profile="tandem.checklist.v1", name=name, id=EXTERNAL,
                                        sha256=hashlib.sha256(program.read_bytes()).hexdigest())))

    def catalog():
        with host(home, packages) as request:
            apps = request({"discover": True})["apps"]
        assert [a["id"] for a in apps[:2]] == [registry.INBOX, registry.MARKDOWN]
        return {a["id"]: dict(target=a["id"], binding=a["binding"]) for a in apps}

    for bad in ("", "伪装\u202e名称", "本机待办", "<b>test</b>"):
        install(name=bad)
        assert EXTERNAL not in catalog()
    install()
    program.write_text("raise SystemExit(1)")
    assert EXTERNAL not in catalog()
    install()
    program.chmod(0o666)
    assert EXTERNAL not in catalog()
    program.chmod(0o600)
    program.rename(pkg / "other.py")
    program.symlink_to(pkg / "other.py")
    assert EXTERNAL not in catalog()
    program.unlink()
    install(name="错误名称")
    assert EXTERNAL not in catalog()
    install(SOURCE.replace("inbox.main()", "inbox.MANIFEST['actions'].pop()\ninbox.main()"))
    assert EXTERNAL not in catalog()
    install()
    apps = catalog()
    assert len(apps) == 3 and not list(home.iterdir())
    print("PASS private live discovery, invalid package, metadata, manifest and contract exclusions")

    op = str(uuid.uuid4())
    doc = dict(op_id=op, title="出行", items=["火车", "住宿"])
    target = apps[EXTERNAL]
    confirm = dict(target, op_id=op, confirm="create")
    data = home/".local/share"/("tandem-checklist-"+EXTERNAL)/"inbox.sqlite3"
    with host(home, packages) as request:
        request(dict(doc, target=EXTERNAL), rejected=True)
    with host(home, packages) as request:
        request(dict(doc, **dict(target, binding="0"*64)), rejected=True)
    with host(home, packages) as request:
        request(dict(doc, **dict(target, target="net.example.Absent")), rejected=True)
    with host(home, packages) as request:
        request(dict(doc, discover=True), rejected=True)
    assert not list(home.iterdir())
    with host(home, packages) as request:
        assert request(dict(doc, **target)) == dict(op_id=op, status="draft", count=2, target=EXTERNAL)
        request(dict(confirm, **apps[registry.MARKDOWN]), rejected=True)
    with host(home, packages) as request:
        assert request(dict(doc, **target))["status"] == "draft"
        install(SOURCE+"\n# upgraded\n")
        request(confirm, rejected=True)
    with host(home, packages) as request:
        request(dict(doc, **target), rejected=True)
    with sqlite3.connect(data) as db:
        assert not db.execute("SELECT * FROM lists").fetchall()
    print("PASS no cross-provider confirmation or fallback, old package approval invalidated")

    updated = catalog()[EXTERNAL]
    assert updated != target
    with host(home, packages) as request:
        assert request(dict(doc, **updated))["status"] == "draft"
        assert request(dict(confirm, **updated))["status"] == "created"
    with host(home, packages) as request:
        assert request(dict(doc, **updated))["status"] == "created"
        assert request(dict(updated, op_id=op, confirm="undo"))["status"] == "undone"
    with sqlite3.connect(data) as db:
        content, state = db.execute("SELECT content, status FROM lists").fetchone()
        assert state == "undone" and json.loads(content) == dict(title=doc["title"], items=doc["items"])
    assert not (home/"Documents").exists() and not (home/".local/share/tandem-inbox").exists()
    print("PASS third-party create, status across restart and independent undo")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="td-checklist-test-") as root:
        test(Path(root))
