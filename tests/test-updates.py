"""Real small QCOW2 overlays, no guests. Inject interruptions around the commit."""
from contextlib import redirect_stdout
import fcntl
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("updates", ROOT/"updates.py")
updates = importlib.util.module_from_spec(spec)
spec.loader.exec_module(updates)


class UpdateTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="test-td-updates-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.base = self.root/"tandem.qcow2"
        self.state = self.root/"state"
        self.state.mkdir(0o700)
        self.source = self.root/"old"
        self.source.mkdir()
        self.pkg = self.root/"desktop with spaces.deb"
        self.pkg.write_bytes(b"fixture")
        self.digest = updates.sha256(self.pkg)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", self.base, "8M"], check=True)
        self.create(self.source)
        updates.atomic(self.state/"path", f"{self.source}\n")
        self.env = dict(os.environ, TANDEM_VM_STATE_DIR=str(self.state), TANDEM_IMAGE=str(self.base))

    def create(self, folder):
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", self.base,
                        "-F", "qcow2", folder/updates.DISK], check=True)

    def call(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            updates.main(self.state, *args)
        return out.getvalue().strip()

    def stage(self):
        with patch.object(updates, "Trial") as trial:
            trial.return_value.test.return_value = ("1", "2", "boot-a", "boot-b")
            self.call("stage-upgrade", str(self.pkg), self.digest)
            trial.return_value.test.assert_called_once_with(self.pkg, self.digest)
        return updates.current(self.state)

    def test_copy_and_branch_switching(self):
        new = self.stage()
        self.assertNotEqual(new, self.source)
        self.assertFalse((new/updates.DISK).samefile(self.source/updates.DISK))
        self.assertEqual(updates.inspect_disk(new)[0], self.base)
        self.assertEqual(self.call("open-mode"), "resume")
        self.call("rollback")
        self.assertEqual(updates.current(self.state), self.source)
        self.call("rollback")
        self.assertEqual(updates.current(self.state), new)
        third = self.stage()
        self.call("rollback", "2")
        self.call("rollback", "1")
        self.assertEqual(updates.current(self.state), self.source)
        self.call("select-upgrade", "2", "after")
        self.assertEqual(updates.current(self.state), third)
        with self.assertRaises(ValueError):
            self.call("rollback", "1")

    def test_interruption_before_switch(self):
        with patch.object(updates, "switch", side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt):
                self.stage()
        history = json.loads(self.call("history"))
        self.assertEqual(history["pairs"], [])
        self.assertEqual(history["active"], str(self.source))
        self.assertIsNotNone(history["uncommitted"])
        self.assertEqual(self.call("open-mode"), "resume")
        with self.assertRaisesRegex(ValueError, "No matching"):
            self.call("rollback")
        self.stage()
        self.assertEqual(len(json.loads(self.call("history"))["pairs"]), 1)

    def test_interruption_just_after_switch(self):
        switch = updates.switch
        def interrupted(*args):
            switch(*args)
            raise KeyboardInterrupt
        with patch.object(updates, "switch", side_effect=interrupted):
            with self.assertRaises(KeyboardInterrupt):
                self.stage()
        history = json.loads(self.call("history"))
        self.assertEqual(history["active"], history["pairs"][0]["after"]["path"])
        self.call("rollback")
        self.assertEqual(updates.current(self.state), self.source)
        self.call("rollback")
        self.assertEqual(str(updates.current(self.state)), history["active"])

    def test_failed_trial_leaves_first_session_resumable(self):
        with patch.object(updates, "Trial") as trial:
            trial.return_value.test.side_effect = ValueError("cold boot failed")
            with self.assertRaisesRegex(ValueError, "cold boot"):
                self.call("stage-upgrade", str(self.pkg), self.digest)
        self.assertEqual(self.call("open-mode"), "resume")
        self.assertEqual(updates.current(self.state), self.source)
        self.assertEqual(json.loads(self.call("history"))["pairs"], [])

    def test_changed_during_trial(self):
        def write(*args):
            (self.source/updates.DISK).touch()
            with (self.source/updates.DISK).open("ab") as disk:
                disk.write(b"additional data")
            return "1", "2", "a", "b"
        with patch.object(updates, "Trial") as trial:
            trial.return_value.test.side_effect = write
            with self.assertRaisesRegex(ValueError, "changed during trial"):
                self.call("stage-upgrade", str(self.pkg), self.digest)
        self.assertEqual(updates.current(self.state), self.source)

    def test_unbootable_current_disk_does_not_strand_old_release(self):
        new = self.stage()
        (new/updates.DISK).rename(new/"missing")
        self.call("rollback")
        self.assertEqual(updates.current(self.state), self.source)
        self.create(new)
        with self.assertRaisesRegex(ValueError, "replaced"):
            self.call("rollback")
        self.assertEqual(updates.current(self.state), self.source)

    def test_replaced_base(self):
        new = self.stage()
        with self.base.open("ab") as file:
            file.write(b"extra")
        for command in ("rollback", "open-mode"):
            with self.assertRaisesRegex(ValueError, "Base image changed"):
                self.call(command)
        self.assertEqual(updates.current(self.state), new)

    def test_reject_noncanonical_inputs_and_nonfactory_chain(self):
        for name in ("path", "upgrades.json"):
            file = self.state/name
            if file.exists():
                file.rename(self.root/name)
            file.symlink_to(self.root/name)
            with self.assertRaises((ValueError, OSError)):
                self.call("history")
            file.unlink()
            if name == "path":
                (self.root/name).rename(file)
        alias = self.root/"alias.deb"
        alias.symlink_to(self.pkg)
        with self.assertRaises(ValueError):
            self.call("stage-upgrade", str(alias), self.digest)
        third = self.root/"third"
        third.mkdir()
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2",
                        "-b", self.source/updates.DISK, third/updates.DISK], check=True)
        with self.assertRaisesRegex(ValueError, "standalone"):
            updates.inspect_disk(third)

    def test_refuse_live_or_uncertain_and_busy_session(self):
        for name in ("qmp.sock", "qemu.pid", "video.sock", "qga.sock"):
            marker = self.state/name
            marker.symlink_to(self.root/"missing")
            with self.assertRaisesRegex(ValueError, "not confirmed stopped"):
                self.call("stage-upgrade", str(self.pkg), self.digest)
            marker.unlink()
        with updates.locked(self.state, "stage-upgrade"):
            for cmd in ("start", "open-headless", "resume-headless", "stop", "history"):
                result = subprocess.run(["bash", "vm.sh", cmd], cwd=ROOT, env=self.env,
                                        capture_output=True, text=True, timeout=3)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("busy", result.stderr)
        fd = os.open(self.state, os.O_DIRECTORY | os.O_RDONLY)
        try:
            fcntl.flock(fd, fcntl.LOCK_SH)
            with self.assertRaisesRegex(ValueError, "busy"):
                self.call("rollback")
            self.assertEqual(json.loads(self.call("history"))["pairs"], [])
        finally:
            os.close(fd)
        self.assertEqual(updates.current(self.state), self.source)


if __name__ == "__main__":
    unittest.main()
