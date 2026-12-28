#!/usr/bin/env python3
"""Real Linux filesystem checks. Every test owns a new, disposable home."""
from contextlib import contextmanager
import errno
import hmac
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import time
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


def destination(path):
    st = path.stat()
    return {"path": str(path), "version": f"{st.st_dev}:{st.st_ino}:{st.st_ctime_ns}"}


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
        self.out = self.home / "归档"
        self.out.mkdir(mode=0o700)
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

    def prepare_move(self, *paths):
        draft = self.store.preview_move([reference(p) for p in paths], destination(self.out))
        self.assertEqual(draft["status"], "draft")
        return draft["op_id"]

    def test_move_roundtrip(self):
        paths = (self.a, self.b)
        refs = [reference(p) for p in paths]
        draft = self.store.preview_move(refs, destination(self.out))
        op = draft["op_id"]
        self.assertEqual(draft, {
            "op_id": op, "status": "draft", "count": 0, "folder": str(self.folder),
            "target": str(self.out), "items": [{"before": p.name, "after": p.name} for p in paths]})
        self.assertEqual([reference(p) for p in paths], refs)
        self.assertEqual(list(self.out.iterdir()), [])
        self.assertEqual(self.reopen().latest("move")["status"], "empty")
        draft["target"] = str(self.home)
        sync, synced = os.fsync, []

        def observe(fd):
            synced.append(os.fstat(fd).st_ino)
            sync(fd)

        with patch.object(os, "fsync", observe):
            result = self.store.apply(op)
        for parent in (self.folder, self.out):
            self.assertEqual(synced.count(parent.stat().st_ino), 2)
        self.assertEqual((result["status"], result["count"], result["target"]),
                         ("applied", 2, str(self.out)))
        for path, ref in zip(paths, refs):
            self.assertFalse(path.exists())
            moved = self.out / path.name
            self.assertEqual(moved.read_text(), path.name)
            self.assertEqual(str(moved.stat().st_ino), ref["version"].split(":")[1])
        store = self.reopen()
        self.assertEqual(store.latest(), {"op_id": "", "status": "other", "count": 0,
                                          "folder": "", "items": []})
        with self.assertRaises(ValueError):
            store.undo(op)
        self.assertEqual(store.latest("move"), result)
        self.assertEqual(store.undo(op), dict(result, status="undone", count=0))
        self.assertEqual(store.latest("move"), {"op_id": "", "status": "empty", "count": 0,
                                                "folder": "", "target": "", "items": []})
        self.assertEqual(list(self.out.iterdir()), [])
        for path in paths:
            self.assertEqual(path.read_text(), path.name)

    def test_interleaved_rename_move_rename_lifo(self):
        paths = (self.a, self.b)
        first = self.apply(*paths)
        names = [row["after"] for row in first["items"]]
        move = self.store.apply(self.prepare_move(*(self.folder / name for name in names)))
        last = self.apply(*(self.out / name for name in names), prefix="2026-")
        for batch, kind, other in ((last, "rename", "move"), (move, "move", "rename"),
                                   (first, "rename", "move")):
            store = self.reopen()
            wrong = store.latest(other)
            self.assertEqual((wrong["status"], wrong["items"], wrong["folder"]), ("other", [], ""))
            self.assertEqual(wrong.get("target", ""), "")
            with self.assertRaises(ValueError):
                store.undo(batch["op_id"])
            self.assertEqual(store.latest(kind), batch)
            self.assertEqual(store.undo(batch["op_id"])["status"], "undone")
        self.assertEqual(self.reopen().latest()["status"], "empty")
        for path in paths:
            self.assertEqual(path.read_text(), path.name)

    def test_legacy_v1_history_below_new_move(self):
        # Build an independent legacy batch with no destination fields.
        self.store.latest()
        ledger = self.data / "rename-v1/history"
        key = ledger.with_name("key").read_bytes()
        state = json.loads(ledger.read_bytes()[32:])
        version = reference(self.a)["version"]
        renamed = self.a.rename(self.folder / ("x" + self.a.name))
        op = str(uuid.uuid4())
        row = {"before": self.a.name, "after": renamed.name, "version": version,
               "result": reference(renamed)["version"]}
        state.update(serial=2, stack=[{"op_id": op, "folder": str(self.folder),
                                      "items": [row], "count": 1}])
        body = json.dumps(state, separators=(",", ":"), ensure_ascii=False).encode()
        ledger.write_bytes(hmac.digest(key, body, "sha256") + body)
        self.store = self.reopen()
        self.assertEqual(self.store.latest("move")["status"], "other")
        self.store.apply(self.prepare_move(renamed))
        for kind in ("move", "rename"):
            store = self.reopen()
            current = store.latest(kind)
            self.assertEqual(current["status"], "applied")
            if kind == "rename":
                self.assertEqual(current["op_id"], op)
            self.assertEqual(store.undo(current["op_id"])["status"], "undone")
        self.assertEqual(self.a.read_text(), self.a.name)

    def test_move_rejections(self):
        a, dst = reference(self.a), destination(self.out)
        alias = self.home / "alias"
        alias.symlink_to(self.out)
        hidden = self.home / ".hidden"
        hidden.mkdir()
        for bad in (self.folder, alias, hidden):
            result = self.store.preview_move([a], destination(bad))
            self.assertEqual(result["status"], "changed")
            with self.assertRaises(ValueError):
                self.store.apply(result["op_id"])
        for bad in (dict(dst, version="1:2"), dict(dst, path="/outside-test-home"),
                    dict(dst, path=str(self.out) + "/../alias"), dict(dst, extra=True)):
            with self.assertRaises(ValueError):
                self.store.preview_move([a], bad)
        mixed = self.home / "mixed"
        mixed.touch()
        for refs in ([], [a, a], [a, reference(mixed)], [a] * 33):
            with self.assertRaises(ValueError):
                self.store.preview_move(refs, dst)
        with self.assertRaises(ValueError):
            self.store.latest("unknown")
        self.out.chmod(0o500)
        self.assertEqual(self.store.preview_move([a], destination(self.out))["status"], "changed")
        self.out.chmod(0o700)
        os.link(self.a, self.folder / "alias")
        self.assertEqual(self.store.preview_move([reference(self.a)], destination(self.out))["status"],
                         "changed")

    def test_move_target_version_and_permissions(self):
        dst = destination(self.out)
        stale = dict(dst, version=dst["version"].rsplit(":", 1)[0] + ":0")
        self.assertEqual(self.store.preview_move([reference(self.a)], stale)["status"], "changed")
        op = self.prepare_move(self.a)
        time.sleep(0.02)  # Allow a tick on filesystems using coarse timestamps.
        (self.out / "unrelated").touch()
        self.assertNotEqual(destination(self.out), dst)
        self.assertEqual(self.store.apply(op)["status"], "changed")
        for side in (self.folder, self.out):
            op = self.prepare_move(self.a)
            side.chmod(0o755)
            self.assertEqual(self.store.apply(op)["status"], "changed")
            side.chmod(0o700)
        self.assertEqual(self.a.read_text(), self.a.name)

    def test_move_directory_replaced_before_syscall_and_undo(self):
        for side in (self.folder, self.out):
            op = self.prepare_move(self.a)
            detached = self.home / "detached"

            def swap():
                side.rename(detached)
                side.mkdir(mode=0o700)
                return True

            self.store.active = swap
            self.assertEqual(self.store.apply(op)["status"], "changed")
            side.rmdir()
            detached.rename(side)
            self.assertTrue(self.a.exists())
        self.store = self.reopen()
        op = self.prepare_move(self.a)
        self.assertEqual(self.store.apply(op)["status"], "applied")
        for side in (self.folder, self.out):
            store = self.reopen()
            self.assertEqual(store.latest("move")["status"], "applied")
            side.rename(detached)
            side.mkdir(mode=0o700)
            self.assertEqual(store.undo(op)["status"], "changed")
            self.assertEqual(self.reopen().latest("move")["status"], "changed")
            side.rmdir()
            detached.rename(side)
        self.assertEqual((self.out / self.a.name).read_text(), self.a.name)

    def test_move_conflict_no_replace_and_manual_edit(self):
        moved = self.out / self.a.name
        op = self.prepare_move(self.a)
        moved.symlink_to(self.out / "missing")
        self.assertEqual(self.store.apply(op)["status"], "conflict")
        self.assertTrue(moved.is_symlink())
        moved.unlink()
        op = self.prepare_move(self.a)
        move = rename_store._move

        def collide(fd, old, new, dest):
            moved.write_text("other")
            move(fd, old, new, dest)

        with patch.object(rename_store, "_move", collide):
            self.assertEqual(self.store.apply(op)["status"], "conflict")
        self.assertEqual(moved.read_text(), "other")
        self.assertEqual(self.a.read_text(), self.a.name)
        moved.unlink()
        op = self.prepare_move(self.a, self.b)
        self.assertEqual(self.store.apply(op)["status"], "applied")
        store = self.reopen()
        self.assertEqual(store.latest("move")["op_id"], op)
        self.a.write_text("new occupant")
        self.assertEqual(store.undo(op)["status"], "conflict")
        self.assertEqual(self.a.read_text(), "new occupant")
        self.a.unlink()
        self.assertEqual(store.latest("move")["op_id"], op)
        moved.write_text("edited")
        self.assertEqual(store.undo(op)["status"], "changed")
        self.assertEqual(self.reopen().latest("move")["status"], "changed")
        self.assertEqual(moved.read_text(), "edited")
        self.assertFalse(self.b.exists())

    def test_move_activation_partial_and_reverse_order(self):
        third = self.seed("third")
        op = self.prepare_move(self.a, self.b, third)
        self.store.active = iter((True, True, False)).__next__
        result = self.store.apply(op)
        self.assertEqual((result["status"], result["count"]), ("partial", 2))
        self.assertTrue(third.exists())
        store = self.reopen()
        self.assertEqual(len(store.latest("move")["items"]), 2)
        store.active = iter((True, False)).__next__
        undo = store.undo(op)
        self.assertEqual((undo["status"], undo["count"]), ("partial", 1))
        self.assertTrue(self.b.exists() and not self.a.exists())
        store = self.reopen()
        self.assertEqual(store.latest("move")["count"], 1)
        self.assertEqual(store.undo(op)["status"], "undone")
        self.assertEqual(list(self.out.iterdir()), [])

    def test_move_fresh_interpreter_undo_and_stale_preview(self):
        op = self.prepare_move(self.a)
        self.assertEqual(self.store.apply(op)["status"], "applied")
        draft = self.preview(self.b)
        # Start with neither inherited Python state nor live file descriptors.
        script = """
from pathlib import Path
import json, sys
sys.path.insert(0, sys.argv[1])
from rename_store import RenameStore
store = RenameStore(Path(sys.argv[2]), Path.home())
current = store.latest("move")
print(json.dumps(store.undo(current["op_id"])))
"""
        process = subprocess.run(
            [sys.executable, "-IB", "-c", script, str(Path(rename_store.__file__).parent), str(self.data)],
            check=True, timeout=10, stdout=subprocess.PIPE)
        result = json.loads(process.stdout)
        self.assertEqual((result["op_id"], result["status"]), (op, "undone"))
        self.assertEqual(self.a.read_text(), self.a.name)
        with self.assertRaises(ValueError):
            self.store.apply(draft["op_id"])
        self.assertTrue(self.b.exists())

    def test_move_does_not_reauthorize_older_edited_file(self):
        self.apply(self.a)
        changed = self.folder / ("差旅-" + self.a.name)
        changed.write_text("user took over")
        op = self.prepare_move(changed)
        self.assertEqual(self.store.apply(op)["status"], "applied")
        store = self.reopen()
        self.assertEqual(store.latest("move")["op_id"], op)
        self.assertEqual(store.undo(op)["status"], "undone")
        previous = store.latest()
        self.assertEqual(previous["status"], "changed")
        with self.assertRaises(ValueError):
            store.undo(previous["op_id"])
        self.assertEqual(changed.read_text(), "user took over")

    def test_move_no_copy_on_exdev(self):
        op = self.prepare_move(self.a)
        with patch.object(rename_store, "_move", side_effect=OSError(errno.EXDEV, "cross-device")):
            self.assertEqual(self.store.apply(op)["status"], "changed")
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(list(self.out.iterdir()), [])
        self.assertEqual(self.reopen().latest("move")["status"], "empty")

    def test_move_late_collision_preserves_first_receipt(self):
        op = self.prepare_move(self.a, self.b)
        collision = self.out / self.b.name

        def approve():
            if not self.a.exists():
                collision.write_text("new occupant")
            return True

        self.store.active = approve
        partial = self.store.apply(op)
        self.assertEqual((partial["status"], partial["count"]), ("partial", 1))
        self.assertEqual(self.b.read_text(), self.b.name)
        store = self.reopen()
        self.assertEqual(store.latest("move")["items"], [{"before": self.a.name, "after": self.a.name}])
        self.assertEqual(store.undo(op)["status"], "undone")
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(collision.read_text(), "new occupant")

    def test_move_destination_replaced_after_syscall_requires_review(self):
        op = self.prepare_move(self.a, self.b)
        detached = self.home / "detached"
        move = rename_store._move

        def detach(fd, old, new, dest):
            move(fd, old, new, dest)
            self.out.rename(detached)
            self.out.mkdir(mode=0o700)

        with patch.object(rename_store, "_move", detach):
            self.assertEqual(self.store.apply(op)["status"], "review")
        self.assertEqual(self.reopen().latest("move")["status"], "review")
        self.assertEqual((detached / self.a.name).read_text(), self.a.name)
        self.assertEqual(self.b.read_text(), self.b.name)
        self.assertEqual(list(self.out.iterdir()), [])

    def test_cross_device_directory_pair(self):
        # A second disposable, empty directory tests real device IDs without
        # mounting anything or issuing an out-of-home move.
        if not os.access("/dev/shm", os.W_OK | os.X_OK):
            self.skipTest("no writable tmpfs")
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="td-device-") as other:
            if self.folder.stat().st_dev == os.stat(other).st_dev:
                self.skipTest("no second filesystem")
            with rename_store._directory(self.folder) as src, rename_store._directory(Path(other)) as dst:
                with self.assertRaisesRegex(ValueError, "same-device"):
                    rename_store._check_pair(src, dst)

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
        self.assertEqual(self.store.apply(self.prepare_move(*files[:32]))["count"], 32)
        self.assertEqual(self.store.undo(self.store.latest("move")["op_id"])["status"], "undone")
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
    def paused(self, *, after, reverse=False, second=False, moving=False):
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
                if reverse:
                    operation = store.latest("move" if moving else "rename")
                else:
                    refs = [reference(p) for p in paths]
                    operation = (store.preview_move(refs, destination(self.out)) if moving
                                 else store.preview(refs, "x"))
                move = rename_store._move

                def paused_move(fd, old, new, dest=None):
                    if second and old == self.a.name:
                        return move(fd, old, new, dest)
                    if after:
                        move(fd, old, new, dest)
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

    def test_move_kill_before_first_and_second_no_replay(self):
        with self.paused(after=False, moving=True):
            self.assertTrue(self.a.exists())
        self.assertEqual(self.reopen().latest("move")["status"], "empty")
        self.assertEqual(list(self.out.iterdir()), [])
        with self.paused(after=False, moving=True, second=True):
            self.assertFalse(self.a.exists())
            self.assertTrue(self.b.exists())
        store = self.reopen()
        head = store.latest("move")
        self.assertEqual((head["status"], head["count"], len(head["items"])), ("partial", 1, 1))
        self.assertEqual(store.undo(head["op_id"])["status"], "undone")
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(self.b.read_text(), self.b.name)

    def test_move_kill_after_syscall_blocks_both_kinds(self):
        with self.paused(after=True, moving=True):
            self.assertFalse(self.a.exists())
        store = self.reopen()
        self.assertEqual(store.latest("move")["status"], "review")
        other = {"op_id": "", "status": "other", "count": 0, "folder": "", "items": []}
        self.assertEqual(store.latest(), other)
        self.assertEqual(self.preview(self.b), other)
        blocked = store.preview_move([reference(self.b)], destination(self.out))
        self.assertEqual(blocked["status"], "review")
        with self.assertRaises(ValueError):
            store.undo(blocked["op_id"])
        self.assertEqual((self.out / self.a.name).read_text(), self.a.name)
        self.assertTrue(self.b.exists())

    def test_move_kill_before_and_after_undo(self):
        op = self.prepare_move(self.a)
        self.assertEqual(self.store.apply(op)["status"], "applied")
        with self.paused(after=False, moving=True, reverse=True):
            self.assertFalse(self.a.exists())
        self.assertEqual(self.reopen().latest("move")["status"], "applied")
        with self.paused(after=True, moving=True, reverse=True):
            self.assertTrue(self.a.exists())
        state = self.reopen().latest("move")
        self.assertEqual((state["op_id"], state["status"]), (op, "review"))
        self.assertEqual(self.a.read_text(), self.a.name)
        self.assertEqual(list(self.out.iterdir()), [])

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
