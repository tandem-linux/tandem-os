"""Offline guest-side checks. No real sessions, VM ports or power commands."""
from concurrent.futures import ThreadPoolExecutor
import importlib.util
import os
from pathlib import Path
import socket
import stat
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch


path = Path(__file__).resolve().parents[1] / "guest" / "vm-pause.py"
spec = importlib.util.spec_from_file_location("guest_pause", path)
guest = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guest)


class GuestPause(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.multiple(guest, PORT=str(root / "port"), PROC=root / "proc",
                                         CGROUP=root / "user.slice", AWAKE=root / "awake"))
        self.props = ("Name=tandem\nUser=1000\nSeat=seat0\nClass=user\nType=wayland\n"
                      "Service=sddm\nActive=yes\nRemote=no\nScope=session-4.scope")
        self.query = self.enterContext(patch.object(guest, "query"))
        self.query.side_effect = ["4", "b true", self.props, "4"]
        self.members = guest.CGROUP / "user-1000.slice/session-4.scope/cgroup.procs"
        self.members.parent.mkdir(parents=True)
        self.members.write_text("21\n22\n")
        self.lock = guest.PROC / "22"
        for pid, exe in [("21", guest.DESKTOP), ("22", guest.LOCK)]:
            proc = guest.PROC / pid
            (proc / "fd").mkdir(parents=True)
            (proc / "exe").symlink_to(exe)
        (self.lock / "cmdline").write_bytes(os.fsencode(guest.LOCK) + b"\0--ready-fd\0" + b"1\0")
        (self.lock / "status").write_text("State:\tS (sleeping)\nPPid:\t21\n")
        # The synthetic processes are owned by the guest account whatever
        # UID was used to create the private test directory.
        real_stat = Path.stat
        self.enterContext(patch.object(Path, "stat", lambda p, **kw:
            SimpleNamespace(st_uid=1000) if p.parent == guest.PROC else real_stat(p, **kw)))
        self.device = SimpleNamespace(st_mode=stat.S_IFCHR | 0o600, st_uid=0, st_gid=0)
        host, port = socket.socketpair()
        self.host = self.enterContext(host)
        self.port = self.enterContext(port)
        host.settimeout(1)
        port.setblocking(False)

    def run_guest(self):
        def open_device(path, flags):
            self.assertEqual(path, str(self.lock.parents[1] / "port"))
            self.assertTrue(flags & os.O_NONBLOCK)
            return os.dup(self.port.fileno())

        with patch.object(os, "open", open_device), patch.object(os, "fstat", return_value=self.device):
            guest.pause()

    def test_request_and_refresh_after_ready(self):
        guest.AWAKE.touch()
        os.utime(guest.AWAKE, (1, 1))
        with ThreadPoolExecutor(1) as worker:
            task = worker.submit(self.run_guest)
            self.assertEqual(self.host.recv(128), b"TANDEM_PAUSE_1\n")
            self.assertEqual(guest.AWAKE.stat().st_mtime, 1)
            self.host.sendall(b"TANDEM_READY_1\n")
            task.result(timeout=2)
        self.assertGreater(guest.AWAKE.stat().st_mtime, 1)
        self.assertEqual(guest.AWAKE.read_bytes(), b"")
        self.host.setblocking(False)
        with self.assertRaises(BlockingIOError):
            self.host.recv(1)

    def test_no_port_or_nonprivate_device(self):
        with self.assertRaises(FileNotFoundError):
            guest.pause()
        for mode, uid in [(stat.S_IFREG | 0o600, 0), (stat.S_IFCHR | 0o660, 0), (stat.S_IFCHR | 0o600, 1000)]:
            self.device.st_mode, self.device.st_uid = mode, uid
            with self.assertRaisesRegex(RuntimeError, "private root"):
                self.run_guest()
        self.query.assert_not_called()

    def test_unlocked_or_different_session(self):
        for props in [self.props.replace("yes", "no"), self.props.replace("no", "yes"),
                      self.props.replace("user", "greeter"), self.props.replace("session-4", "session-6")]:
            self.query.side_effect = ["4", "b true", props]
            with self.assertRaisesRegex(RuntimeError, "locked desktop"):
                self.run_guest()
        self.query.side_effect = ["4", "b false"]
        with self.assertRaisesRegex(RuntimeError, "logind"):
            self.run_guest()
        self.query.side_effect = ["4", "b true", self.props, "5"]
        with self.assertRaisesRegex(RuntimeError, "locked desktop"):
            self.run_guest()
        self.assertFalse(guest.AWAKE.exists())
        self.host.setblocking(False)
        with self.assertRaises(BlockingIOError):
            self.host.recv(1)

    def test_locker_must_be_ready_and_in_desktop_scope(self):
        self.query.side_effect = None
        self.query.return_value = self.props
        self.assertTrue(guest.locked_desktop("4"))
        ready = self.lock / "fd/1"
        ready.touch()
        self.assertFalse(guest.locked_desktop("4"))
        ready.unlink()
        self.members.write_text("22\n")
        self.assertFalse(guest.locked_desktop("4"))
        self.members.write_text("21\n22\n")
        (self.lock / "status").write_text("State:\tT (stopped)\nPPid:\t21\n")
        self.assertFalse(guest.locked_desktop("4"))
        (self.lock / "status").write_text("State:\tS (sleeping)\nPPid:\t21\n")
        (self.lock / "exe").unlink()
        (self.lock / "exe").symlink_to("/usr/bin/swaylock")
        self.assertFalse(guest.locked_desktop("4"))

    def test_old_reply_or_disconnect(self):
        self.host.sendall(guest.READY)
        with self.assertRaisesRegex(RuntimeError, "channel"):
            self.run_guest()
        self.host.close()
        with self.assertRaisesRegex(RuntimeError, "channel"):
            guest.exchange(self.port.fileno())
        self.assertFalse(guest.AWAKE.exists())

    def test_short_poll_timeout_and_last_read(self):
        # Simulate poll expiring during stop/cont. No clock or real wait.
        with patch.object(guest.select, "poll") as poll:
            poll.return_value.poll.return_value = []
            with self.assertRaisesRegex(RuntimeError, "timed out"):
                self.run_guest()
            self.assertFalse(guest.AWAKE.exists())
            self.assertEqual(self.host.recv(128), guest.REQUEST)
            reads = poll.return_value.poll.call_count - 1
            self.assertTrue(1 < reads <= 100)
            blocks = [BlockingIOError()] * (reads - 2) + [b"TANDEM_", b"READY_1\n"]
            with patch.object(os, "read", side_effect=blocks):
                guest.exchange(self.port.fileno())
            self.assertEqual(self.host.recv(128), guest.REQUEST)
            for invalid in [b"", b"unexpected", guest.READY + b"!"]:
                with patch.object(os, "read", return_value=invalid):
                    with self.assertRaisesRegex(RuntimeError, "invalid"):
                        guest.exchange(self.port.fileno())
                self.assertEqual(self.host.recv(128), guest.REQUEST)


if __name__ == "__main__":
    unittest.main()
