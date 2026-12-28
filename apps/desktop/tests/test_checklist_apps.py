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
SDK = APP / "sdk/python"
if not SDK.is_dir():
    SDK = APP.parents[1] / "services/aci/sdk/python"
sys.path.insert(0, str(APP / "tools"))
import checklist_apps as registry

# Only this test harness substitutes a temporary, user-owned installation root.
# The executable host never consumes a registry path from the environment.
HARNESS = """
import asyncio, select, sys, os, stat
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
if sys.argv[4] == "no-bwrap":
    import checklist_sandbox
    checklist_sandbox.BWRAP = str(root.parent / "missing-bwrap")
audit = sys.argv[3]
if audit:
    # Keep the manager, transport, registration and provider real. Observe
    # calls and inject inconsistent replies only on the client side.
    class Inspect(inbox_host.Session):
        calls = []
        async def list_actions(self, app_id):
            grant = await self.access()
            assert grant["can_read"] and not grant["can_write"]
            rows = await super().list_actions(app_id)
            expected = [("get_status", "read")]
            if audit != "history-v1":
                expected.append(("read_copy", "read"))
            assert sorted((row["id"], row["effect"]) for row in rows) == expected
            return rows

        async def call_action(self, detail, args, **options):
            name = detail["action_id"]
            self.calls.append(name)
            if audit.startswith("history-"):
                assert self.calls == ["get_status"]
            else:
                assert self.calls == ["get_status", "read_copy", "get_status"][:len(self.calls)]
            assert detail["effect"] == "read"
            if name == "read_copy":
                assert args == dict(op_id=self.before["op_id"], receipt=self.before["receipt"],
                                    expected_version=self.before["version"])
            else:
                assert set(args) == {"op_id"}
            row = await super().call_action(detail, args, **options)
            if audit.startswith("close-") and len(self.calls) == (2 if audit == "close-copy" else 1):
                print('{"paused":true}', flush=True)
                if audit == "close-pending":
                    # The parent closes its end while this await is outstanding.
                    await asyncio.Event().wait()
                else:
                    # Simulate EOF and a reply ready together, before the
                    # event loop can deliver a pipe-readability callback.
                    assert select.select([sys.stdin], [], [], 4)[0]
            if audit == "history-updated":
                (root / detail["app_id"] / "provider.py").write_text("# upgraded")
            if audit == "history-extra":
                row["items"] = ["unexpected"]
            if len(self.calls) == 1:
                self.before = row.copy()
            elif len(self.calls) == 2:
                changes = {
                    "extra": dict(extra=True), "receipt": dict(receipt="0"*32),
                    "op": dict(op_id="0"*36), "count": dict(count=True),
                    "items": dict(items=["only one"]), "version": dict(version=True),
                    "title": dict(title="x"*73), "empty": dict(items=["  ", "second"]),
                    "controls": dict(items=["first", "second"+chr(0x202e)]),
                    "long": dict(items=["first", "x"*91]),
                }
                row.update(changes.get(audit, {}))
            elif audit == "changed":
                row.update(status="changed", version=row["version"]+1)
            elif audit == "archived":
                row.update(status="undone")
            elif audit == "replaced":
                (root / detail["app_id"] / "provider.py").write_text("# upgraded")
            return row
    inbox_host.Session = Inspect
try:
    inbox_host.main()
    if audit == "valid":
        assert len(Inspect.calls) == 3
    if audit.startswith("history-"):
        assert Inspect.calls == ["get_status"]
except AssertionError:
    sys.exit(2)
except EOFError:
    if audit.startswith("close-"):
        assert Inspect.calls == (["get_status", "read_copy"] if audit == "close-copy" else ["get_status"])
except Exception:
    sys.exit(1)
"""
EXTERNAL = "net.example.Travel"

# Run these checks in the installed test provider before it registers.
# The SDK itself and the real, offline example remain byte-for-byte unchanged.
SANDBOX = """
import os, sys
from pathlib import Path
def readonly(path):
    return bool(os.statvfs(path).f_flag & os.ST_RDONLY)
assert sys.argv == ["/app/provider.py", "serve", "/data"]
assert Path(sys.executable).match("/tmp/td-*/app-python")
assert sys.flags.isolated and sys.flags.no_site and sys.flags.dont_write_bytecode
assert os.environ["HOME"] == "/home/user" and os.environ["XDG_RUNTIME_DIR"] == "/r"
assert os.environ["ACI_TRANSPORT"] == "uds" and Path("/r/aci/manager.sock").is_socket()
assert Path.cwd() == Path("/app")
scripts = list(Path("/app").iterdir())
assert {p.name for p in scripts} == {"provider.py", "inbox.py", "tandem_aci.py"}
assert all(p.is_file() and readonly(p) for p in scripts)
assert readonly("/app") and readonly(sys.executable)
assert readonly(f"/usr/lib/python3.{sys.version_info.minor}")
"""
V1_EXAMPLE = """
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent))
import inbox
inbox.APP = 'net.example.Travel'
inbox.MANIFEST.update(id=inbox.APP, name='出行备忘')
inbox.main()
"""
SOURCE = SANDBOX + 'assert not readonly("/data")\n' + V1_EXAMPLE


def checked_provider(example):
    start, main = example.rsplit('if __name__ == "__main__":', 1)
    return SANDBOX + start + """
sdk_execute = _execute
def _execute(directory, action, args):
    assert directory == Path("/data")
    if action in ("create", "undo", "read_copy"):
        assert readonly(directory) == (action == "read_copy")
    return sdk_execute(directory, action, args)

if __name__ == "__main__":""" + main


@contextmanager
def host(home, packages, *, audit="", no_bwrap=False):
    env = {"HOME": str(home), "LANG": "C.UTF-8", "PATH": "/usr/bin:/bin"}
    command = ["/usr/bin/python3", "-IB", "-c", HARNESS, APP/"tools", packages, audit,
               "no-bwrap" if no_bwrap else ""]
    with subprocess.Popen(command,
                          env=env, cwd="/", text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        def call(message, *, rejected=False):
            print(message if isinstance(message, str) else json.dumps(message), file=proc.stdin, flush=True)
            assert select.select([proc.stdout], [], [], 18)[0], "checklist host timed out"
            line = proc.stdout.readline()
            if rejected:
                assert not line and proc.wait(timeout=4) == 1
                return
            assert line, "checklist host closed without a response"
            reply = json.loads(line)
            if isinstance(message, dict) and message.get("status_only"):
                assert proc.wait(timeout=4) == 0
            if reply.get("status") == "copy":
                assert line == json.dumps(reply, ensure_ascii=False, separators=(",", ":"))+"\n"
                assert proc.wait(timeout=4) == 0
            return reply

        try:
            yield call
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise
            if audit.startswith("close-"):
                assert proc.returncode == 0
            assert not proc.stdout.read() and not proc.stderr.read()


def history(home, packages, pin, op, state, count, *, v2=False):
    name = registry.BUILTINS[pin["target"]][0] if pin["target"] in registry.BUILTINS else "出行备忘"
    app = dict(id=pin["target"], name=name, binding=pin["binding"])
    query = dict(pin, name=name, op_id=op, status_only=True)
    with host(home, packages, audit="history-v2" if v2 else "history-v1") as request:
        assert request(query) == dict(op_id=op, app=app, status=state, count=count)
    return query


def test_history(home, packages, pins):
    home.mkdir()
    op = str(uuid.uuid4())
    for pin in pins.values():
        history(home, packages, pin, op, "missing", 0)
    assert not list(home.iterdir())
    for pin in pins.values():
        key = pin["target"]
        identity = dict(id=key, name=registry.BUILTINS[key][0], binding=pin["binding"])
        # The default Inbox starts without a preceding discovery.
        selection = {} if key == registry.INBOX else pin
        with host(home, packages) as request:
            assert request(dict(selection, op_id=op, title="出行", items=["车票"],
                                delivery_info=True))["status"] == "draft"
            row = request(dict(selection, op_id=op, confirm="create"))
            assert row["app"] == identity and row["status"] == "created"
        query = history(home, packages, pin, op, "created", 1)
        for change in (dict(binding="a"*64), dict(name="另一个应用"), dict(target="net.example.Absent"),
                       dict(confirm="undo"), dict(items=[]), dict(title="extra"), dict(read_copy=True),
                       dict(delivery_info=True), dict(status_only=1)):
            with host(home, packages) as request:
                request(dict(query, **change), rejected=True)
    # A hand-edited Markdown file and an archived Inbox are independent.
    folder = home / "Documents/Tandem"
    (folder / (op + ".md")).write_text("# 已编辑")
    before = {p: (p.read_bytes(), p.stat().st_mtime_ns) for p in folder.rglob("*") if p.is_file()}
    history(home, packages, pins[registry.MARKDOWN], op, "changed", 1)
    assert before == {p: (p.read_bytes(), p.stat().st_mtime_ns) for p in folder.rglob("*") if p.is_file()}
    with host(home, packages) as request:
        row = request(dict(op_id=op, title="新版", items=[], delivery_info=True))
        assert row["status"] == "created" and row["app"]["binding"] == pins[registry.INBOX]["binding"]
        assert request(dict(op_id=op, confirm="undo"))["status"] == "undone"
    history(home, packages, pins[registry.INBOX], op, "undone", 1)
    print("PASS two bound targets, delivery identities, one-shot status, no initialization or Markdown writes")


def test(root):
    home = root / "home"
    home.mkdir()
    packages = root / "packages"
    pkg = packages / EXTERNAL
    pkg.mkdir(parents=True)
    program = pkg / "provider.py"
    meta = pkg / "app.json"

    def install(source=SOURCE, name="出行备忘", profile=registry.V1):
        program.write_text(source)
        meta.write_text(json.dumps(dict(profile=profile, name=name, id=EXTERNAL,
                                        sha256=hashlib.sha256(program.read_bytes()).hexdigest())))

    def catalog(*, no_bwrap=False):
        with host(home, packages, no_bwrap=no_bwrap) as request:
            apps = request({"discover": True})["apps"]
        assert [a["id"] for a in apps[:2]] == [registry.INBOX, registry.MARKDOWN]
        for row in apps:
            key = row["id"]
            external = key == EXTERNAL
            v2 = external and json.loads(meta.read_text())["profile"] == registry.V2
            assert set(row) == {"id", "name", "binding"} | ({"read_copy"} if v2 else set())
            if v2:
                assert row["read_copy"] is True
            provider = program if external else SDK / registry.BUILTINS[key][1]
            files = {"provider.py": provider, "inbox.py": SDK/"inbox.py", "tandem_aci.py": SDK/"tandem_aci.py"}
            hashes = {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in files.items()}
            fields = [key, row["name"], *(["tandem.checklist.v2"] if v2 else []), hashes]
            assert row["binding"] == hashlib.sha256(json.dumps(fields, sort_keys=True).encode()).hexdigest()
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
    # A plain v1 example would register even outside a sandbox. Missing
    # bubblewrap must omit it without affecting either built-in provider.
    install(V1_EXAMPLE)
    builtins = catalog(no_bwrap=True)
    assert list(builtins) == [registry.INBOX, registry.MARKDOWN]
    test_history(root/"history", packages, builtins)
    fallback = root/"builtins"
    fallback.mkdir()
    for selection in builtins.values():
        key = str(uuid.uuid4())
        with host(fallback, packages, no_bwrap=True) as request:
            assert request(dict(selection, op_id=key, title="出行", items=["车票"]))["status"] == "draft"
            assert request(dict(selection, op_id=key, confirm="create"))["status"] == "created"
            assert request(dict(selection, op_id=key, confirm="undo"))["status"] == "undone"
    print("PASS missing bubblewrap preserves built-in discovery, create and undo")
    install()
    apps = catalog()
    assert len(apps) == 3 and not list(home.iterdir())
    print("PASS private live discovery, invalid package, metadata, manifest and contract exclusions")

    op = str(uuid.uuid4())
    doc = dict(op_id=op, title="出行", items=["火车", "住宿"])
    target = apps[EXTERNAL]
    for selection in apps.values():
        with host(home, packages) as request:
            request(dict(selection, op_id=op, read_copy=True), rejected=True)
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
    # A provider requiring writable storage may not run in a history session.
    with host(home, packages) as request:
        request(dict(updated, name="出行备忘", op_id=op, status_only=True), rejected=True)
    # The real directory now contains an archived row. A fresh discovery
    # still sees an empty disposable /data before the SDK starts serving.
    existing = data.read_bytes()
    install('from pathlib import Path\nassert not any(Path("/data").iterdir())\n' + SOURCE)
    assert EXTERNAL in catalog() and data.read_bytes() == existing
    print("PASS isolated v1 registration, empty discovery, create, status across restart and independent undo")
    install(SANDBOX + V1_EXAMPLE)
    history(home, packages, catalog()[EXTERNAL], op, "undone", 2)

    example = SDK/"reviewable_inbox.py"
    install(example.read_text())  # V1 must not expose an unapproved fourth action.
    assert EXTERNAL not in catalog()
    install(profile=registry.V2)
    assert EXTERNAL not in catalog()
    install(example.read_text(), profile=registry.V2)
    assert EXTERNAL in catalog()
    provider = checked_provider(example.read_text())
    for bad in ("MANIFEST['actions'][-1]['effect']='write'",
                "MANIFEST['actions'][-1]['version']=2",
                "MANIFEST['actions'][-1]['name']='不同操作'",
                "MANIFEST['actions'][-1]['input']=_actions['get_status']['input']",
                "MANIFEST['actions'][-1]['output']=inbox.OUTPUT",
                "MANIFEST['actions'].append(dict(_actions['get_status'], id='other'))"):
        start, main = provider.rsplit('if __name__ == "__main__":', 1)
        install(start + bad + '\nif __name__ == "__main__":' + main, profile=registry.V2)
        assert EXTERNAL not in catalog()
    install(provider, profile=registry.V2)
    target = catalog()[EXTERNAL]
    new_op = str(uuid.uuid4())
    source = dict(doc, op_id=new_op, **target)
    read = dict(target, op_id=new_op, read_copy=True)
    blank = root/"blank"
    blank.mkdir()
    for bad in (dict(read, read_copy=1), dict(read, read_copy=False), dict(read, title="extra"),
                dict(read, items=[]), dict(read, confirm="create"), dict(read, binding=updated["binding"]),
                dict(read, target=registry.INBOX), dict(op_id=new_op, read_copy=True),
                dict(read, receipt="0"*32), dict(read, expected_version=1),
                json.dumps(read)[:-1]+',"read_copy":true}'):
        with host(blank, packages) as request:
            request(bad, rejected=True)
    with host(blank, packages, audit="missing") as request:
        request(read, rejected=True)
    assert not list(blank.iterdir())
    with host(home, packages, audit="undone") as request:
        request(dict(read, op_id=op), rejected=True)
    print("PASS exact V1/V2 bindings and catalog schemas, missing and archived copies, strict read requests")

    with host(home, packages) as request:
        assert request(source) == dict(op_id=new_op, status="draft", count=2, target=EXTERNAL)
        assert request(dict(target, op_id=new_op, confirm="create")) == dict(
            op_id=new_op, status="created", count=2, target=EXTERNAL)
    expected = dict(op_id=new_op, target=EXTERNAL, status="copy", count=2,
                    title=doc["title"], items=doc["items"])
    def snapshot():
        return (data.read_bytes(), data.stat().st_mtime_ns)

    initial = snapshot()
    query = history(home, packages, target, new_op, "created", 2, v2=True)
    with host(home, packages, audit="history-extra") as request:
        request(query, rejected=True)
    with host(home, packages, audit="history-updated") as request:
        request(query, rejected=True)
    with host(home, packages) as request:
        request(query, rejected=True)
    install(provider, profile=registry.V2)
    assert snapshot() == initial
    print("PASS status-only v2 checks, no body or stale binding after package change")
    for pause in ("close-status", "close-pending", "close-copy"):
        with host(home, packages, audit=pause) as request:
            assert request(read) == {"paused": True}
            # Match QProcess::closeWriteChannel on dismissal or focus loss.
    assert snapshot() == initial
    print("PASS pipe closure cancels a pending read and prevents later dispatch or copy output")
    with host(home, packages, audit="valid") as request:
        assert request(read) == expected
    for problem in ("extra", "op", "receipt", "version", "count", "items", "title", "empty",
                    "controls", "long", "changed", "archived", "replaced"):
        with host(home, packages, audit=problem) as request:
            request(read, rejected=True)
    assert snapshot() == initial
    install(provider, profile=registry.V2)
    print("PASS read-only grant, status/copy/status, exact private response, invalid data and mid-read changes")

    # The ordinary example CLI shares the provider's persistent, app-specific
    # directory. It needs no manager or desktop grant for a user's own edits.
    def offline(action, *args, update=None):
        result = subprocess.run(
            ["/usr/bin/python3", "-ISB", example, action, data.parent, *args],
            cwd="/", env={"HOME": str(home), "LANG": "C.UTF-8", "PATH": "/usr/bin:/bin"},
            input=json.dumps(update) if update else "", text=True, capture_output=True, timeout=8)
        assert result.returncode == 0 and not result.stderr
        return [json.loads(line) for line in result.stdout.splitlines()]

    assert offline("list") == [dict(doc, op_id=new_op, count=2, version=1, status="created")]
    assert snapshot() == initial
    revised = {"title": "出行计划", "items": [" 新增 ⛵ ", "火车", "住宿"]}
    edited = dict(op_id=new_op, count=3, version=2, status="changed")
    assert offline("edit", new_op, "--if-version", "1", update=revised) == [edited]
    assert offline("list") == [dict(edited, **revised)]
    changed = snapshot()
    with host(home, packages, audit="valid") as request:
        assert request(read) == dict(expected, count=3, **revised)
    with host(home, packages) as request:
        assert request(source) == dict(op_id=new_op, target=EXTERNAL, status="changed", count=3)
    assert snapshot() == changed
    with host(home, packages) as request:
        second = str(uuid.uuid4())
        assert request(dict(source, op_id=second))["status"] == "draft"
        assert request(dict(target, op_id=second, confirm="create"))["status"] == "created"
        assert request(dict(target, op_id=second, confirm="undo"))["status"] == "undone"
    with host(home, packages, audit="undone") as request:
        request(dict(read, op_id=second), rejected=True)
    assert offline("list") == [dict(edited, **revised)]
    print("PASS v2 read-only copy, offline list/edit round trip, original spacing and independent undo")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="td-checklist-test-") as root:
        test(Path(root))
