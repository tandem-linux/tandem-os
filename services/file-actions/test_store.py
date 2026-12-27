#!/usr/bin/env python3
"""Real Linux filesystem checks. Every test owns a new, disposable home."""
from contextlib import contextmanager
import os
from pathlib import Path
import select
import signal
import sys
import tempfile
import unittest
from unittest.mock import patch
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "apps/desktop/tools"))
import rename_store
from rename_store import RenameStore


def reference(path):
    file, folder = path.lstat(), path.parent.stat()
    stamp = (file.st_dev, file.st_ino, file.st_size, file.st_mtime_ns, file.st_ctime_ns,
             folder.st_dev, folder.st_ino)
    return {"path": str(path), "version": ":".join(map(str, stamp))}


class Transactions(unittest.TestCase):
    def setUp(self):
        sandbox = tempfile.TemporaryDirectory(prefix="td-rename-", dir="/tmp")
        self.addCleanup(sandbox.cleanup)
        self.home = Path(sandbox.name)
        env = patch.dict(os.environ, {"HOME": str(self.home)})
        env.start()
        self.addCleanup(env.stop)
        self.data = self.home / ".local/state/test-rename"
        self.folder = self.home / "出行"
        self.folder.mkdir(mode=0o700)
        self.a = self.seed("车票.txt")
        self.b = self.seed("酒店.txt")
        self.store = self.reopen()

    def seed(self, name):
        path = self.folder / name
        path.write_text(name)
        path.chmod(0o600)
        return path

    def reopen(self):
        return RenameStore(self.data, self.home)

    def preview(self, *paths, prefix="差旅-"):
        return self.store.preview([reference(p) for p in paths], prefix)

    def apply(self, *paths, prefix="差旅-"):
        draft = self.preview(*paths, prefix=prefix)
        self.assertEqual(draft["status"], "draft")
        return self.store.apply(draft["op_id"])

    def test_bound_preview_and_two_undo_levels(self):
        before = [reference(p) for p in (self.a, self.b)]
        proposal = self.store.preview(before, "差旅-")
        op = proposal["op_id"]
        self.assertEqual(uuid.UUID(op).version, 4)
        self.assertEqual(proposal, {
            "op_id": op, "folder": str(self.folder), "count": 0, "status": "draft",
            "items": [{"before": p.name, "after": "差旅-" + p.name} for p in (self.a, self.b)]})
        self.assertEqual(before, [reference(p) for p in (self.a, self.b)])
        self.assertEqual(self.reopen().latest()["status"], "empty")
        proposal["items"][0]["after"] = "unapproved"
        result = self.store.apply(op)
        self.assertEqual((result["status"], result["count"]), ("applied", 2))
        for fn in (self.store.apply, self.store.undo, self.reopen().apply, self.reopen().undo):
            with self.assertRaises(ValueError):
                fn(op)
        current = self.folder / "差旅-车票.txt"
        self.assertEqual(current.read_text(), self.a.name)
        second = self.apply(current, prefix="2026_")
        self.assertEqual(second["status"], "applied")
        self.store = self.reopen()
        self.assertEqual(self.store.latest()["op_id"], second["op_id"])
        with self.assertRaises(ValueError):
            self.store.undo(op)
        for expected in (second["op_id"], op):
            store = self.reopen()
            self.assertEqual(store.latest()["op_id"], expected)
            undone = store.undo(expected)
            self.assertEqual((undone["status"], undone["count"]), ("undone", 0))
        self.assertEqual(self.store.latest()["status"], "empty")
        for path in self.a, self.b:
            self.assertEqual(path.read_text(), path.name)

    def test_rejections(self):
        def reject(refs, prefix="x"):
            try:
                result = self.store.preview(refs, prefix)
            except (ValueError, OSError):
                return
            self.assertIn(result["status"], ("changed", "conflict"))
            with self.assertRaises(ValueError):
                self.store.apply(result["op_id"])

        a = reference(self.a)
        for prefix in ("", ".x", "xx/", "x y", "\n", "a\\b", "字" * 25, "\u202e", "a+b"):
            reject([a], prefix)
        for refs in ([], [a, a], [a] * 33, [dict(a, extra=True)], [dict(a, version="bad")],
                     [dict(a, path="/outside-test-home")], [dict(a, path=str(self.folder) + "/../file")]):
            reject(refs)
        clash = self.seed("x" + self.a.name)
        reject([a, reference(clash)])
        reject([reference(self.seed(".hidden"))])
        reject([reference(self.seed("y" * 255))])
        bad = self.home / ".hidden"
        bad.mkdir()
        hidden = bad / "document"
        hidden.touch()
        reject([reference(hidden)])
        link = self.home / "linked"
        link.symlink_to(self.folder)
        reject([reference(link / self.b.name)])
        symbolic = self.folder / "symbolic"
        symbolic.symlink_to(self.b)
        reject([reference(symbolic)])
        fifo = self.folder / "fifo"
        os.mkfifo(fifo)
        reject([reference(fifo)])
        hard = self.folder / "hard"
        os.link(self.b, hard)
        reject([reference(self.b)])
        reject([reference(hard)])
        self.assertEqual(hard.read_text(), self.b.name)
        self.assertEqual(self.store.latest()["status"], "empty")

    def test_batch_bounds(self):
        files = [self.seed(f"check{i}") for i in range(33)]
        with self.assertRaises(ValueError):
            self.preview(*files)
        self.assertEqual(self.apply(*files[:32], prefix="字" * 24)["count"], 32)
        self.assertTrue(files[-1].exists())
        self.assertEqual(self.store.undo(self.store.latest()["op_id"])["status"], "undone")
        self.assertEqual([p.read_text() for p in files], [p.name for p in files])

    def test_replacement_and_moved_parent(self):
        op = self.preview(self.a, self.b)["op_id"]
        replacement = self.seed("other")
        replacement.replace(self.b)
        self.assertEqual(self.store.apply(op)["status"], "changed")
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(self.b.read_text(), "other")
        op = self.preview(self.a)["op_id"]
        detached = self.home / "moved"

        def detach():
            self.folder.rename(detached)
            self.folder.mkdir()
            self.seed(self.a.name)
            return True

        self.store.active = detach
        self.assertEqual(self.store.apply(op)["status"], "changed")
        self.assertTrue(self.a.is_file() and (detached / self.a.name).is_file())

    def test_conflict_and_user_takeover(self):
        after = self.folder / ("差旅-" + self.a.name)
        after.symlink_to(self.folder / "missing")
        self.assertEqual(self.preview(self.a)["status"], "conflict")
        after.unlink()
        op = self.preview(self.a)["op_id"]
        move = rename_store._move

        def collide(fd, old, new):
            # A new file appears after the last target check, before renameat2.
            after.write_text("other")
            move(fd, old, new)

        with patch.object(rename_store, "_move", collide):
            self.assertEqual(self.store.apply(op)["status"], "conflict")
        self.assertEqual(after.read_text(), "other")
        self.assertTrue(self.a.exists())
        after.unlink()
        result = self.apply(self.a, self.b)
        self.assertEqual(self.store.latest()["status"], "applied")
        self.a.write_text("user")
        self.assertEqual(self.store.undo(result["op_id"])["status"], "conflict")
        self.assertEqual(self.a.read_text(), "user")
        self.assertFalse(self.b.exists())
        self.a.unlink()
        self.assertEqual(self.store.latest()["status"], "applied")
        after.write_text("edited")
        self.assertEqual(self.store.undo(result["op_id"])["status"], "changed")
        self.assertEqual(self.reopen().latest()["status"], "changed")
        self.assertEqual(after.read_text(), "edited")

    def test_expiry_replacement_and_revocation(self):
        first = self.preview(self.a)
        second = self.preview(self.b)
        with self.assertRaises(ValueError):
            self.store.apply(first["op_id"])
        with self.assertRaises(ValueError):
            self.store.apply(second["op_id"])
        with patch.object(rename_store, "_clock", return_value=10):
            op = self.preview(self.a)["op_id"]
        with patch.object(rename_store, "_clock", return_value=71):
            with self.assertRaises(ValueError):
                self.store.apply(op)
        self.store.active = lambda: False
        self.assertEqual(self.apply(self.a)["status"], "changed")
        self.assertTrue(self.a.exists())
        self.assertEqual(self.reopen().latest()["status"], "empty")

    def test_partial_forward_and_reverse(self):
        third = self.seed("third")
        self.store.active = iter((True, True, False)).__next__
        result = self.apply(self.a, self.b, third)
        self.assertEqual((result["status"], result["count"]), ("partial", 2))
        self.assertTrue(third.exists())
        self.store = self.reopen()
        self.assertEqual(len(self.store.latest()["items"]), 2)
        self.store.active = iter((True, False)).__next__
        partial = self.store.undo(result["op_id"])
        self.assertEqual((partial["status"], partial["count"]), ("partial", 1))
        self.assertTrue(self.b.exists() and not self.a.exists())
        self.store = self.reopen()
        self.assertEqual(self.store.latest()["count"], 1)
        final = self.store.undo(result["op_id"])
        self.assertEqual((final["status"], len(final["items"])), ("undone", 1))
        self.assertTrue(self.a.exists())

    def test_approval_does_not_survive_permissions_or_file_changes(self):
        op = self.preview(self.a)["op_id"]
        self.folder.chmod(0o777)
        self.assertEqual(self.store.apply(op)["status"], "changed")
        self.folder.chmod(0o700)
        op = self.preview(self.a)["op_id"]
        alias = self.folder / "alias"
        os.link(self.a, alias)
        self.assertEqual(self.store.apply(op)["status"], "changed")
        alias.unlink()
        op = self.preview(self.a)["op_id"]
        self.a.chmod(0o666)
        self.assertEqual(self.store.apply(op)["status"], "changed")
        self.a.chmod(0o600)
        link = self.home / "journal-link"
        link.symlink_to(self.data)
        with self.assertRaises((ValueError, OSError)):
            RenameStore(link, self.home)
        self.assertEqual(self.a.read_text(), self.a.name)

    @contextmanager
    def paused(self, *, after, reverse=False, second=False):
        read, write = os.pipe()
        pid = os.fork()
        if pid == 0:
            os.close(read)

            def hold():
                os.write(write, b"!")
                signal.pause()

            try:
                store = self.reopen()
                paths = [self.a, self.b] if second else [self.a]
                operation = store.latest() if reverse else store.preview([reference(p) for p in paths], "x")
                move = rename_store._move

                def paused_move(fd, old, new):
                    if second and old == self.a.name:
                        return move(fd, old, new)
                    if after:
                        move(fd, old, new)
                    hold()

                rename_store._move = paused_move
                (store.undo if reverse else store.apply)(operation["op_id"])
            finally:
                os._exit(2)
        os.close(write)
        try:
            self.assertTrue(select.select([read], [], [], 8)[0], "child timed out")
            self.assertEqual(os.read(read, 1), b"!")
            with self.assertRaises(BlockingIOError):
                self.reopen().latest()
            yield
        finally:
            os.close(read)
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)

    def test_kill_before_rename_no_replay(self):
        with self.paused(after=False):
            self.assertTrue(self.a.exists())
        self.assertEqual(self.reopen().latest()["status"], "empty")
        result = self.apply(self.a)
        with self.paused(after=False, reverse=True):
            self.assertFalse(self.a.exists())
        self.assertEqual(self.reopen().latest()["op_id"], result["op_id"])
        self.assertFalse(self.a.exists())

    def test_kill_after_rename_needs_review(self):
        with self.paused(after=True):
            self.assertFalse(self.a.exists())
        self.assertEqual(self.reopen().latest()["status"], "review")
        self.assertEqual(self.preview(self.b)["status"], "review")
        self.assertEqual((self.folder / ("x" + self.a.name)).read_text(), self.a.name)
        self.assertTrue(self.b.exists())

    def test_kill_during_undo_needs_review(self):
        original = self.apply(self.a)
        with self.paused(after=True, reverse=True):
            self.assertTrue(self.a.exists())
        state = self.reopen().latest()
        self.assertEqual((state["op_id"], state["status"]), (original["op_id"], "review"))
        self.assertEqual(self.a.read_text(), self.a.name)

    def test_kill_before_second_rename_preserves_first_receipt(self):
        with self.paused(after=False, second=True):
            self.assertFalse(self.a.exists())
            self.assertTrue(self.b.exists())
        store = self.reopen()
        head = store.latest()
        self.assertEqual((head["status"], head["count"], len(head["items"])), ("partial", 1, 1))
        self.assertEqual(store.undo(head["op_id"])["status"], "undone")
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(self.b.read_text(), self.b.name)

    def test_concurrent_stale_preview_and_tampered_history(self):
        draft = self.preview(self.a)
        other = self.reopen()
        other.apply(other.preview([reference(self.b)], "x")["op_id"])
        with self.assertRaises(ValueError):
            self.store.apply(draft["op_id"])
        self.assertTrue(self.a.exists())
        ledger = self.data / "rename-v1/history"
        raw = ledger.read_bytes()
        ledger.write_bytes(raw[:-3] + b"bad")
        with self.assertRaises(ValueError):
            self.reopen().latest()
        self.assertEqual((self.folder / ("x" + self.b.name)).read_text(), self.b.name)


if __name__ == "__main__":
    unittest.main(verbosity=2)
