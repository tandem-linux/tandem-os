"""Offline Linux tests. All files are synthetic and live in temporary directories."""
from concurrent.futures import ProcessPoolExecutor
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import inbox
import markdown_tasks as app
from tandem_aci import PublicError


def _crash(root, action, args, after):
    """Exit on a precise boundary, without unwinding any context managers."""
    move = app._move

    def cut(*params):
        if after:
            move(*params)
        os._exit(71)

    app._move = cut
    app._execute(root, action, args)


class MarkdownTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name) / "Documents" / "Tandem"
        self.op = str(uuid4())
        self.lookup = {"op_id": self.op}
        self.draft = dict(self.lookup, title="出差安排", items=["车票", "核对发票"])
        self.active = self.base / (self.op + ".md")
        self.archive = self.base / "archive" / self.active.name

    def call(self, action, args=None):
        return app._execute(self.base, action, args if args is not None else self.lookup)

    def create(self):
        return self.call("create", self.draft)

    def undo_args(self, created):
        return dict(self.lookup, receipt=created["receipt"], expected_version=1)

    def rejects(self, action, args, code):
        with self.assertRaises(PublicError) as caught:
            self.call(action, args)
        self.assertEqual(caught.exception.detail, {"code": code})

    def test_schema_and_read_before_confirmation(self):
        self.assertEqual(app.APP, "org.tandem.Markdown")
        self.assertEqual(app.MANIFEST["name"], "Markdown 清单")
        self.assertEqual(app.MANIFEST["actions"], inbox.MANIFEST["actions"])
        missing = dict(self.lookup, status="missing", receipt="", version=0, count=0)
        self.assertEqual(self.call("get_status"), missing)
        self.assertEqual(self.call("undo", self.undo_args({"receipt": "x"})), missing)
        for change, code in [
            ({"op_id": "../outside"}, "InvalidOperationId"), ({"title": "题" * 73}, "InvalidTitle"),
            ({"items": ["改\n行"]}, "InvalidItems"), ({"items": []}, "InvalidItems"),
            ({"items": ["项"] * 151}, "InvalidItems"), ({"items": ["字" * 91]}, "InvalidItems"),
        ]:
            self.rejects("create", self.draft | change, code)
        self.assertFalse(self.base.parent.exists())
        self.base.mkdir(mode=0o700, parents=True)
        self.assertEqual(self.call("get_status"), missing)
        self.assertEqual(list(self.base.iterdir()), [])
        self.rejects("edit", self.draft, "UnknownAction")

    def test_plain_text_markdown(self):
        self.draft.update(title="<img> & 车票", items=["[网页](https://a.b)", "*勾选* #一", "![图]", r"\[x]"])
        created = self.create()
        self.assertEqual(self.active.read_bytes(), (
            "# &lt;img&gt; &amp; 车票\n\n"
            + r"- [ ] \[网页\]\(https\:\/\/a\.b\)" + "\n"
            + r"- [ ] \*勾选\* \#一" + "\n"
            + r"- [ ] \!\[图\]" + "\n"
            + r"- [ ] \\\[x\]" + "\n").encode())
        self.assertEqual(self.base.stat().st_mode & 0o777, 0o700)
        self.assertEqual(self.active.stat().st_mode & 0o777, 0o600)
        self.assertRegex(created["receipt"], "^[a-f0-9]{32}$")
        self.assertEqual(created, dict(self.lookup, status="created", count=4, version=1,
                                       receipt=created["receipt"]))
        self.assertEqual(self.create(), created)
        self.rejects("create", dict(self.draft, title="另一个标题"), "OperationConflict")

    def test_concurrent_processes_create_and_archive_once(self):
        self.draft.update(title="题" * 72, items=["项" * 90] * 150)
        with ProcessPoolExecutor(3) as pool:
            jobs = [pool.submit(app._execute, self.base, "create", self.draft) for _ in range(5)]
            created = jobs[0].result(10)
            self.assertEqual(created["count"], 150)
            self.assertTrue(all(job.result(10) == created for job in jobs))
            data = self.active.read_bytes()
            undo = self.undo_args(created)
            self.rejects("undo", dict(undo, receipt="wrong"), "ReceiptMismatch")
            self.rejects("undo", dict(undo, expected_version=2), "VersionMismatch")
            self.assertEqual(self.call("get_status"), created)
            jobs = [pool.submit(app._execute, self.base, "undo", undo) for _ in range(5)]
            undone = dict(created, status="undone", version=2)
            self.assertTrue(all(job.result(10) == undone for job in jobs))
        self.assertEqual(self.call("get_status"), undone)
        self.assertEqual(self.create(), undone)
        self.assertFalse(self.active.exists())
        self.assertEqual(self.archive.read_bytes(), data)
        self.rejects("undo", dict(undo, expected_version=2), "VersionMismatch")

    def test_human_takeover_survives_retries(self):
        created = self.create()
        original = self.active.read_bytes()
        self.active.write_text("# 自己写的\n", encoding="utf-8")
        changed = dict(created, status="changed", version=2)
        self.assertEqual(self.call("get_status"), changed)
        self.active.write_bytes(original)
        self.assertEqual(self.call("get_status"), changed)
        self.assertEqual(self.call("undo", self.undo_args(created)), changed)
        self.assertEqual(self.create(), changed)
        self.assertEqual(self.active.read_bytes(), original)
        self.assertFalse(self.archive.exists())

    def test_takeover_is_final_even_if_all_file_metadata_matches_again(self):
        # Reproduce a same-tick edit/revert on a coarse clock deterministically.
        created = self.create()
        with patch.object(app, "_inspect", return_value="changed"):
            changed = self.call("get_status")
        self.assertEqual(changed, dict(created, version=2, status="changed"))
        self.assertEqual(self.call("get_status"), changed)
        self.assertEqual(self.call("undo", self.undo_args(created)), changed)
        self.assertTrue(self.active.exists())
        self.assertFalse(self.archive.exists())

    def test_moved_replaced_or_linked_never_recreated(self):
        created = self.create()
        moved = self.active.with_name("新名字.md")
        self.active.rename(moved)
        changed = dict(created, status="changed", version=2)
        self.assertEqual(self.call("get_status"), changed)
        self.assertEqual(self.create(), changed)
        self.assertFalse(self.active.exists())
        self.active.symlink_to(moved)
        self.assertEqual(self.call("undo", self.undo_args(created)), changed)
        self.assertTrue(self.active.is_symlink())
        self.assertTrue(moved.is_file())

    def test_private_directories_and_existing_names(self):
        other = self.base.parent.with_name("elsewhere")
        other.mkdir(mode=0o700)
        self.base.parent.symlink_to(other)
        with self.assertRaises((OSError, PublicError)):
            self.create()
        self.assertEqual(list(other.iterdir()), [])
        self.base.parent.unlink()
        self.base.mkdir(mode=0o755, parents=True)
        self.base.chmod(0o755)
        self.rejects("create", self.draft, "PrivateDirectoryRequired")
        self.base.chmod(0o700)
        self.active.write_bytes(b"unrelated")
        self.rejects("create", self.draft, "FileConflict")
        self.assertEqual(self.active.read_bytes(), b"unrelated")
        self.active.unlink()
        created = self.create()
        self.archive.parent.mkdir(mode=0o700)
        self.archive.write_bytes(b"kept")
        self.rejects("undo", self.undo_args(created), "FileConflict")
        self.assertEqual(self.archive.read_bytes(), b"kept")
        self.assertEqual(self.call("get_status"), created)

    def test_last_moment_edit_is_preserved(self):
        created = self.create()
        move = app._move

        def edit(*params):
            if params[1] == self.active.name and self.active.exists():
                self.active.write_bytes(b"edited")
            move(*params)

        with patch.object(app, "_move", edit):
            result = self.call("undo", self.undo_args(created))
        self.assertEqual(result["status"], "changed")
        self.assertEqual(self.active.read_bytes(), b"edited")
        self.assertFalse(self.archive.exists())

    def test_archive_name_taken_during_rename(self):
        created = self.create()
        approved = self.active.read_bytes()
        move = app._move

        def compete(*params):
            self.archive.write_bytes(b"user-created")
            move(*params)

        with patch.object(app, "_move", compete), self.assertRaises(FileExistsError):
            self.call("undo", self.undo_args(created))
        self.assertEqual(self.archive.read_bytes(), b"user-created")
        self.assertEqual(self.active.read_bytes(), approved)
        self.assertEqual(self.call("get_status"), created)

    def test_new_hard_link_blocks_undo(self):
        created = self.create()
        copy = self.active.with_name("副本.md")
        copy.hardlink_to(self.active)
        self.assertEqual(self.call("undo", self.undo_args(created))["status"], "changed")
        self.assertTrue(copy.samefile(self.active))
        self.assertFalse(self.archive.exists())

    def test_interrupted_publication_and_archive(self):
        import multiprocessing
        context = multiprocessing.get_context("spawn")

        def interrupt(action, args, after):
            child = context.Process(target=_crash, args=(self.base, action, args, after))
            child.start()
            child.join(10)
            if child.is_alive():
                child.kill()
                child.join()
            self.assertEqual(child.exitcode, 71)

        interrupt("create", self.draft, False)
        self.assertEqual(self.call("get_status")["status"], "missing")
        self.assertFalse(self.active.exists())
        interrupt("create", self.draft, True)
        created = self.call("get_status")
        self.assertEqual(created["status"], "created")
        self.assertEqual(self.create(), created)
        undo = self.undo_args(created)
        interrupt("undo", undo, False)
        self.assertEqual(self.call("get_status"), created)
        interrupt("undo", undo, True)
        undone = dict(created, status="undone", version=2)
        self.assertEqual(self.call("get_status"), undone)
        self.assertEqual(self.call("undo", undo), undone)
        self.assertEqual(self.create(), undone)
        self.assertFalse(self.active.exists())
        self.assertTrue(self.archive.exists())


if __name__ == "__main__":
    unittest.main()
