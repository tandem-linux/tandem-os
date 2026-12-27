"""Offline tests. Pass an aci-manager binary directory for the live UDS checks."""
import asyncio
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
from uuid import uuid4

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import inbox
import reviewable_inbox as app
from tandem_aci import CallError, PublicError, Session


def request(status):
    return dict(op_id=status["op_id"], receipt=status["receipt"], expected_version=status["version"])


class CopyTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-copy-")
        self.addCleanup(tmp.cleanup)
        self.store = Path(tmp.name) / "store"
        self.lookup = dict(op_id=str(uuid4()))
        self.draft = dict(self.lookup, title="旅行清单", items=[" 车票 ", "带相机"])

    def call(self, action, args):
        return app._execute(self.store, action, args)

    def reject(self, args, code):
        with self.assertRaises(PublicError) as raised:
            self.call("read_copy", args)
        self.assertEqual(raised.exception.detail, {"code": code})

    def test_contract_and_missing(self):
        actions = app.MANIFEST["actions"]
        self.assertEqual(actions[:3], inbox.MANIFEST["actions"])
        self.assertEqual(len(actions), 4)
        self.assertEqual(actions[3]["input"], actions[2]["input"])
        self.assertEqual(actions[3]["output"]["required"], [*inbox.OUTPUT["required"], "title", "items"])
        for exists in (False, True):
            if exists:
                self.store.mkdir(mode=0o700)
            self.assertEqual(self.call("get_status", self.lookup)["status"], "missing")
            self.reject(dict(self.lookup, receipt="a" * 32, expected_version=1), "NotActive")
            for action in ("create", "edit"):
                with self.assertRaises(PublicError):
                    self.call(action, dict(self.draft, items=[]))
            self.assertEqual(self.store.exists(), exists)
            if exists:
                self.assertEqual(list(self.store.iterdir()), [])

    def test_snapshot_and_takeover(self):
        created = self.call("create", self.draft)
        self.assertEqual(self.call("create", self.draft), created)
        approved = request(created)
        db = self.store / "inbox.sqlite3"
        before = db.read_bytes(), db.stat().st_mtime_ns
        self.assertEqual(self.call("read_copy", approved), created | self.draft)
        self.reject(dict(approved, op_id=str(uuid4())), "NotActive")
        self.reject(dict(approved, receipt="bad"), "ReceiptMismatch")
        for version in (True, 1.0, 0, 2):
            self.reject(dict(approved, expected_version=version), "VersionMismatch")
        self.assertEqual((db.read_bytes(), db.stat().st_mtime_ns), before)
        self.assertEqual(list(self.store.iterdir()), [db])
        edit = dict(self.draft, items=[" 车票 ", "<改签>"])
        changed = inbox._execute(self.store, "edit", edit)
        self.reject(approved, "VersionMismatch")
        self.assertEqual(changed["count"], created["count"])
        self.assertEqual(self.call("read_copy", request(changed)), changed | edit)
        self.assertEqual(self.call("undo", approved), changed)

    def test_maximum_unicode_and_empty_existing_file(self):
        self.draft.update(title="🚆" * 72, items=["📃" * 90] * 150)
        created = self.call("create", self.draft)
        self.assertEqual(self.call("read_copy", request(created)), created | self.draft)
        empty = self.store.parent / "empty"
        empty.mkdir(mode=0o700)
        target = empty / "inbox.sqlite3"
        target.touch(mode=0o600)
        before = target.stat()
        with self.assertRaises(PublicError):
            app._execute(empty, "read_copy", request(created))
        self.assertEqual(target.read_bytes(), b"")
        self.assertEqual(target.stat().st_ino, before.st_ino)
        self.assertEqual(target.stat().st_mtime_ns, before.st_mtime_ns)

    def test_foreign_receipt_and_archive(self):
        created = self.call("create", self.draft)
        other = self.call("create", dict(self.draft, op_id=str(uuid4())))
        self.reject(dict(request(created), receipt=other["receipt"]), "ReceiptMismatch")
        archived = self.call("undo", request(created))
        self.assertEqual(archived["status"], "undone")
        self.reject(request(created), "NotActive")
        self.reject(request(archived), "NotActive")

    def test_corrupt_content(self):
        approved = request(self.call("create", self.draft))
        for content, code in [
            ("{", "InvalidCopy"), ('{"title":"x","items":["y"],"extra":"hidden"}', "InvalidCopy"),
            ('{"title":"x","items":["y"]}', "InvalidCopy"),  # original hash mismatch
            ('{"title":"x","items":["a\\nb"]}', "InvalidItems"),
        ]:
            with inbox._store(self.store, write=True) as db:
                db.execute("UPDATE lists SET content=?", (content,))
            self.reject(approved, code)
        changed = inbox._execute(self.store, "edit", self.draft)
        with inbox._store(self.store, write=True) as db:
            db.execute("UPDATE lists SET content=?", ('{"title":"x","items":[]}',))
        self.reject(request(changed), "InvalidItems")


async def exercise(provider, directory, write_token, read_token):
    async with Session() as writer, Session() as reader:
        await writer.authenticate(write_token)
        await reader.authenticate(read_token)
        async with asyncio.timeout(5):
            while not await reader.search_apps(app.APP):
                assert provider.poll() is None
                await asyncio.sleep(.02)
        assert {a["id"] for a in await reader.list_actions(app.APP)} == {"get_status", "read_copy"}
        actions = {}
        for spec in app.MANIFEST["actions"]:
            detail = await writer.describe_action(app.APP, spec["id"])
            assert all(detail[k] == spec[k] for k in ("input", "output", "scope", "version", "effect"))
            actions[spec["id"]] = detail
        assert len({d["generation"] for d in actions.values()}) == 1
        read = await reader.describe_action(app.APP, "read_copy")
        draft = dict(op_id=str(uuid4()), title="离线出行", items=["synthetic-copy-text"])
        lookup = {"op_id": draft["op_id"]}
        assert (await reader.call_action(actions["get_status"], lookup))["status"] == "missing"
        try:
            await reader.call_action(actions["create"], draft)
        except CallError as error:
            assert error.code == "AccessDenied"
        else:
            raise AssertionError("Read-only client could write")
        assert not directory.exists()
        created = await writer.call_action(actions["create"], draft)
        assert await reader.call_action(read, request(created)) == created | draft
        edit = dict(title="计划有变", items=["synthetic-new-text"])
        subprocess.run([sys.executable, "-IB", directory.parent / "provider.py", "edit", directory,
                        draft["op_id"], "--if-version", "1"], input=json.dumps(edit).encode(),
                       check=True, stdout=subprocess.DEVNULL, timeout=5)
        try:
            await reader.call_action(read, request(created))
        except CallError as error:
            assert error.code == "ProviderFailed" and error.suberr == {"code": "VersionMismatch"}
        else:
            raise AssertionError("A stale approval revealed changed contents")
        changed = await reader.call_action(actions["get_status"], lookup)
        assert changed["status"] == "changed" and changed["version"] == 2
        assert await reader.call_action(read, request(changed)) == changed | edit
        assert await writer.call_action(actions["undo"], request(created)) == changed


def live(root, manager):
    env = dict(LANG="C.UTF-8", PATH=os.defpath, ACI_TRANSPORT="uds")
    for key in ("HOME", "XDG_RUNTIME_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME"):
        (root/key).mkdir(mode=0o700)
        env[key] = str(root/key)
    for name in ("tandem_aci.py", "inbox.py"):
        shutil.copyfile(HERE/name, root/name)
    shutil.copyfile(HERE/"reviewable_inbox.py", root/"provider.py")
    runner = root / "app-python"
    shutil.copyfile(Path(sys.executable).resolve(), runner)
    runner.chmod(0o700)
    write, read = secrets.token_hex(32), secrets.token_hex(32)
    policy = root / "XDG_CONFIG_HOME/aci/config.toml"
    policy.parent.mkdir(mode=0o700)
    policy.touch(mode=0o600)
    policy.write_text(f'[[providers]]\nid="{app.APP}"\nexecutable="{runner}"\n'
                      f'sha256="{hashlib.sha256(runner.read_bytes()).hexdigest()}"\n'
                      f'[[clients]]\nname="writer"\naccess=["read","write"]\ntoken="{write}"\n'
                      f'[[clients]]\nname="reader"\naccess=["read"]\ntoken="{read}"\n')
    diagnostic = root / "diagnostic.log"
    with ExitStack() as stack, patch.dict(os.environ, env, clear=True):
        output = stack.enter_context(diagnostic.open("xb"))

        def start(*argv):
            child = stack.enter_context(subprocess.Popen(argv, cwd=root, env=env, stdin=subprocess.DEVNULL,
                                                        stdout=output, stderr=subprocess.STDOUT))
            stack.callback(child.kill)
            return child

        service = start(manager, "--uds-only")
        socket = root / "XDG_RUNTIME_DIR/aci/manager.sock"
        deadline = time.monotonic() + 5
        while not socket.is_socket() or socket.stat().st_mode & 0o777 != 0o600:
            assert service.poll() is None and time.monotonic() < deadline, "No private ACI manager"
            time.sleep(.02)
        directory = root / "travel"
        provider = start(runner, "-IB", root/"provider.py", "serve", directory)
        asyncio.run(exercise(provider, directory, write, read))
    logs = [diagnostic, *(root / "XDG_STATE_HOME/aci/logs").glob("*.jsonl")]
    assert any(b"capability.invoke" in log.read_bytes() for log in logs)
    for log in logs:
        data = log.read_bytes()
        assert all(secret not in data for secret in (b"synthetic-", read.encode(), write.encode()))
    print("PASS private ACI manager, staged provider, read-only grant, user edit and stale version")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) > 2:
        sys.exit("Run with assertions enabled and an optional aci-manager binary directory")
    tests = unittest.main(argv=sys.argv[:1], exit=False)
    if not tests.result.wasSuccessful():
        sys.exit(1)
    if len(sys.argv) == 2:
        with tempfile.TemporaryDirectory(dir="/tmp", prefix="aci-travel-") as tmp:
            live(Path(tmp), Path(sys.argv[1]).resolve() / "aci-manager")
