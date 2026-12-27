"""Offline Linux QMP pause tests. All disks and endpoints are temporary fixtures."""
import fcntl
import json
import os
from pathlib import Path
import runpy
import socket
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch


vm_file = Path(__file__).resolve().parents[1] / "vm.py"


class Monitor:
    """A real local peer with simulated replies, including lost acknowledgements."""
    def __init__(self, sock, disk):
        self.s, self.disk = sock, disk
        self.status = "running"
        self.commands = []
        self.lose = ""
        self.hold = False

    def call(self, name, *, _deadline):
        self.commands.append(name)
        if name == "query-block":
            return [{"inserted": {"file": str(self.disk), "drv": "qcow2", "ro": False}}]
        if name == "query-chardev":
            return [{"label": "tpause", "frontend-open": False}]
        if name == "query-status":
            return {"status": self.status}
        target = {"stop": "paused", "cont": "running"}[name]
        if not self.hold:
            self.status = target
        if self.lose == name:
            raise ConnectionError("No monitor reply")
        return {}


class PauseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(temp.cleanup)
        self.state = Path(temp.name)
        self.path = self.state / "path"
        self.disk = self.state / "run" / "session.qcow2"
        self.disk.parent.mkdir()
        self.disk.touch()
        self.path.write_text(str(self.disk.parent)+"\n")
        self.marker = self.state / "pause.json"
        with patch.object(sys, "argv", ["vm.py", str(self.state), "test"]):
            self.vm = runpy.run_path(str(vm_file))
        self.api = self.vm["vm_pause"]
        left, right = socket.socketpair()
        self.addCleanup(left.close)
        self.addCleanup(right.close)
        self.qmp = Monitor(left, self.disk)

    def pause(self):
        self.assertIsNone(self.api.pause(self.qmp, self.state))
        self.assertEqual(self.qmp.status, "paused")
        self.assertTrue(self.api.managed(self.state))
        self.assertEqual(stat.S_IMODE(self.marker.stat().st_mode), 0o600)
        self.assertEqual(json.loads(self.marker.read_text())["pid"], os.getpid())

    def test_pause_and_wake_from_new_controller(self):
        self.pause()
        # The CLI connects over a new socket to this same test process.
        with socket.socket(socket.AF_UNIX) as listener:
            listener.bind(str(self.state / "qmp.sock"))
            listener.listen()
            listener.settimeout(3)
            with subprocess.Popen([sys.executable, "-IB", vm_file, self.state, "wake"], cwd=self.state,
                                  text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
                try:
                    conn, _ = listener.accept()
                    conn.settimeout(3)
                    with conn, conn.makefile("rb") as stream:
                        conn.sendall(b'{"QMP":{}}\n')
                        for line in stream:
                            req = json.loads(line)
                            cmd = req["execute"]
                            self.assertNotIn("arguments", req)
                            reply = {} if cmd == "qmp_capabilities" else self.qmp.call(cmd, _deadline=None)
                            conn.sendall(json.dumps({"return": reply, "id": req["id"]}).encode()+b"\n")
                    out, err = child.communicate(timeout=2)
                    self.assertEqual(child.returncode, 0, err)
                    self.assertIn("resumed", out)
                finally:
                    if child.poll() is None:
                        child.kill()
        self.assertFalse(self.api.managed(self.state))
        self.assertEqual(self.qmp.status, "running")
        self.assertEqual(self.qmp.commands.count("cont"), 1)

    def test_unmanaged_state_is_never_continued(self):
        self.assertFalse(self.api.resume(self.qmp, self.state))
        for status in ("paused", "shutdown", "suspended", "unknown"):
            self.qmp.status = status
            with self.assertRaises(RuntimeError):
                self.api.pause(self.qmp, self.state)
            with self.assertRaises(RuntimeError):
                self.api.resume(self.qmp, self.state)
        self.assertFalse(self.api.managed(self.state))
        self.assertFalse({"stop", "cont"} & set(self.qmp.commands))

    def test_lost_stop_and_cont_replies(self):
        self.qmp.lose = "stop"
        with self.assertRaises(ConnectionError):
            self.api.pause(self.qmp, self.state)
        self.assertTrue(self.api.managed(self.state))
        self.qmp.lose = "cont"
        with self.assertRaises(ConnectionError):
            self.vm["wake"](self.qmp)
        self.assertTrue(self.api.managed(self.state))
        self.assertFalse(self.vm["wake"](self.qmp))
        self.assertFalse(self.api.managed(self.state))
        self.assertEqual(self.qmp.commands.count("cont"), 1)

    def test_stop_dispatch_after_pause_or_lost_reply(self):
        for status in ("paused", "running"):
            self.pause()
            self.qmp.status = status
            self.qmp.commands.clear()
            agent = MagicMock()
            def connect(name, *args):
                return {"qmp": self.qmp, "qga": agent}[name]
            def execute(argv, *, user):
                self.assertFalse(user)
                self.assertEqual(argv[-1], "poweroff")
                self.assertEqual(self.qmp.status, "running")
                self.assertFalse(self.api.managed(self.state))
                return 0, b"", b""
            with patch.dict(self.vm["main"].__globals__, action="stop", Channel=connect, execute=execute):
                self.vm["main"]()
            self.assertEqual(self.qmp.commands.count("cont"), int(status == "paused"))
            self.assertEqual(agent.call.call_count, int(status == "paused"))

    def test_detached_serial_reply_requires_the_viewer_slot(self):
        with socket.socket(socket.AF_UNIX) as listener:
            listener.bind(str(self.state / "pause.sock"))
            listener.listen()
            listener.settimeout(.3)
            self.pause()
            with (self.state / "viewer.lock").open("w") as other:
                fcntl.flock(other, fcntl.LOCK_EX)
                self.assertTrue(self.vm["wake"](self.qmp))
                with self.assertRaises(TimeoutError):
                    listener.accept()
            self.pause()
            self.assertTrue(self.vm["wake"](self.qmp))
            conn, _ = listener.accept()
            with conn:
                conn.settimeout(.3)
                self.assertEqual(conn.recv(64), self.api.READY)
                self.assertEqual(conn.recv(1), b"")
            self.assertEqual(self.qmp.commands.count("query-chardev"), 1)

    def test_invalid_serial_port_or_viewer_slot(self):
        self.pause()
        path = self.state / "pause.sock"
        path.symlink_to(self.path)
        self.refused()
        path.unlink()
        with socket.socket(socket.AF_UNIX) as listener:
            listener.bind(str(path))
            listener.listen()
            (self.state / "viewer.lock").symlink_to(self.path)
            self.refused()

    def test_nonblocking_lock_and_timeout(self):
        with self.path.open() as other:
            fcntl.flock(other, fcntl.LOCK_EX)
            with self.assertRaisesRegex(RuntimeError, "in progress"):
                self.api.pause(self.qmp, self.state)
        self.pause()
        with self.path.open() as other:
            fcntl.flock(other, fcntl.LOCK_EX)
            with self.assertRaisesRegex(RuntimeError, "in progress"):
                self.vm["wake"](self.qmp)
        self.qmp.hold = True
        with self.assertRaises(TimeoutError):
            self.vm["wake"](self.qmp, timeout=.03)
        self.assertTrue(self.api.managed(self.state))
        self.assertEqual(self.qmp.commands.count("cont"), 1)

    def refused(self):
        self.assertTrue(self.api.managed(self.state))
        with self.assertRaises((RuntimeError, OSError)):
            self.vm["wake"](self.qmp)
        self.assertTrue(self.api.managed(self.state))
        self.assertNotIn("cont", self.qmp.commands)

    def test_replacement_and_wrong_monitor(self):
        self.qmp.disk = self.state / "other.qcow2"
        with self.assertRaises(RuntimeError):
            self.api.pause(self.qmp, self.state)
        self.assertNotIn("stop", self.qmp.commands)
        self.qmp.disk = self.disk
        self.pause()
        with self.assertRaises(RuntimeError):
            self.api.pause(self.qmp, self.state)
        self.assertEqual(self.qmp.commands.count("stop"), 1)
        self.qmp.disk = self.state / "other.qcow2"
        self.refused()
        self.qmp.disk = self.disk
        self.disk.rename(self.disk.with_suffix(".old"))
        self.disk.touch()
        self.refused()

    def test_invalid_receipts(self):
        self.pause()
        valid = self.marker.read_bytes()
        for field in ("pid", "start", "boot", "state", "overlay"):
            data = json.loads(valid)
            data[field] = 0
            self.marker.write_text(json.dumps(data, sort_keys=True)+"\n")
            self.refused()
        self.marker.write_bytes(b"{")
        self.refused()
        self.marker.write_bytes(valid)
        self.marker.chmod(0o644)
        self.refused()
        self.marker.chmod(0o600)
        os.link(self.marker, self.state / "alias")
        self.refused()
        self.marker.unlink()
        self.marker.symlink_to("alias")
        self.refused()
        self.qmp.status = "running"
        self.refused()


if __name__ == "__main__":
    unittest.main()
