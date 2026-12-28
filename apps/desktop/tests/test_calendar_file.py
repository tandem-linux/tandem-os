"""File-format and interruption checks using only disposable calendar data."""
import datetime
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import uuid

DESKTOP = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(DESKTOP/"tools"))
import calendar_file as provider


class CalendarFileTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="td-test-ical-", dir="/tmp")
        self.addCleanup(self.tmp.cleanup)
        self.home = Path(self.tmp.name)
        self.event = {"source": "7"*64, "date": "2032-02-29", "time": "09:15", "text": "讨论, 行程; 路线\\A"}
        self.store = self.fresh()
        self.path = self.store.base/(self.store.op+".ics")

    def fresh(self):
        return provider.CalendarFile(self.home, self.event, lambda: True)

    def test_format(self):
        title = self.event["text"]+"核对火车票🚄"*16
        data = provider.icalendar(dict(self.event, text=title), self.store.op)
        self.assertTrue(data.endswith(b"END:VEVENT\r\nEND:VCALENDAR\r\n"))
        self.assertNotIn(self.event["source"].encode(), data)
        physical = data.split(b"\r\n")
        self.assertTrue(all(len(line) <= 75 and b"\n" not in line for line in physical))
        for line in physical:
            line.decode("utf-8")
        lines = data.replace(b"\r\n ", b"").decode().split("\r\n")
        escaped = "讨论\\, 行程\\; 路线\\\\A"+"核对火车票🚄"*16
        self.assertIn("SUMMARY:"+escaped, lines)
        self.assertIn("DESCRIPTION:"+escaped, lines)
        self.assertIn("DTSTART:20320229T091500", lines)
        stamp, = [line for line in lines if line.startswith("DTSTAMP:")]
        datetime.datetime.strptime(stamp, "DTSTAMP:%Y%m%dT%H%M%SZ")
        day = provider.icalendar(dict(self.event, time=""), self.store.op)
        self.assertIn(b"DTSTART;VALUE=DATE:20320229\r\n", day)
        self.assertNotIn(b"VALARM", day)
        for change in [dict(date="2031-02-29"), dict(time="24:30"), dict(text="x\nb"),
                       dict(text="x"*141), dict(path="other"), dict(link={})]:
            with self.assertRaises(ValueError):
                provider.icalendar(dict(self.event, **change), self.store.op)

    def test_readback_and_archive(self):
        self.assertEqual(self.store.run("get_status"), "draft")
        self.assertFalse(self.store.base.exists())
        self.assertEqual(self.store.run("export", self.store.op), "created")
        data = self.path.read_bytes()
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        other = self.fresh()
        self.assertEqual(other.run("get_status"), "created")
        self.assertEqual(other.op, self.store.op)
        with self.assertRaises(ValueError):
            other.run("export", other.op)
        self.assertEqual(other.run("archive", other.op), "undone")
        self.assertEqual(self.fresh().run("get_status"), "undone")
        self.assertFalse(self.path.exists())
        self.assertEqual((other.base/"archive"/self.path.name).read_bytes(), data)

    def test_concurrent_and_changed(self):
        other = self.fresh()
        self.assertEqual(other.run("get_status"), "draft")
        self.store.run("export", self.store.op)
        with self.assertRaises(ValueError):
            other.run("export", other.op)
        self.assertEqual(list(self.store.base.glob("*.ics")), [self.path])
        self.path.write_bytes(b"user edit")
        self.assertEqual(self.fresh().run("get_status"), "changed")
        with self.assertRaises(ValueError):
            self.store.run("archive", self.store.op)
        self.assertEqual(self.path.read_bytes(), b"user edit")

    def test_no_replace(self):
        self.path.parent.mkdir(parents=True, mode=0o700)
        self.path.write_bytes(b"pre-existing")
        with self.assertRaises(ValueError):
            self.store.run("export", self.store.op)
        self.assertEqual(self.path.read_bytes(), b"pre-existing")

    def test_replaced_or_linked(self):
        self.store.run("export", self.store.op)
        sibling = self.path.with_suffix(".copy")
        sibling.write_bytes(self.path.read_bytes())
        sibling.chmod(0o600)
        sibling.replace(self.path)
        self.assertEqual(self.fresh().run("get_status"), "changed")
        self.path.rename(sibling)
        self.path.symlink_to(sibling)
        self.assertEqual(self.fresh().run("get_status"), "changed")

    def test_interrupted_publish(self):
        original = provider.publish_meta

        def interrupt(state, name, value):
            if name.endswith(".published"):
                raise OSError("simulated interruption")
            original(state, name, value)

        with patch.object(provider, "publish_meta", interrupt), self.assertRaises(OSError):
            self.store.run("export", self.store.op)
        data = self.path.read_bytes()
        self.assertEqual(self.fresh().run("get_status"), "interrupted")
        for action in ["archive", "export"]:
            with self.assertRaises(ValueError):
                self.store.run(action, self.store.op)
        self.assertEqual(self.path.read_bytes(), data)

    def test_revoked_before_publish(self):
        original = provider.publish_meta

        def revoke(*args):
            original(*args)
            self.store.active = lambda: False

        with patch.object(provider, "publish_meta", revoke), self.assertRaises(ValueError):
            self.store.run("export", self.store.op)
        self.assertFalse(self.path.exists())
        self.assertEqual(self.fresh().run("get_status"), "interrupted")

    @unittest.skipUnless(os.access(DESKTOP/"aci-manager", os.X_OK), "build the ACI manager for integration")
    def test_private_manager(self):
        def call(action):
            with subprocess.Popen([sys.executable, "-IB", provider.HERE],
                                  env=dict(PATH="/usr/bin:/bin", HOME=str(self.home), LANG="C.UTF-8"),
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  text=True) as proc:
                proc.stdin.write(json.dumps(self.event)+"\n")
                proc.stdin.flush()
                self.assertTrue(select.select([proc.stdout], [], [], 15)[0])
                preview = json.loads(proc.stdout.readline())
                self.assertEqual(set(preview), {"op_id", "status"})
                command = dict(confirm=action, op_id=preview["op_id"] if action else str(uuid.uuid4()))
                if not action:
                    command["confirm"] = "export"
                # The open pipe represents the live desktop selection.
                proc.stdin.write(json.dumps(command)+"\n")
                proc.stdin.flush()
                self.assertTrue(select.select([proc.stdout], [], [], 15)[0])
                reply = proc.stdout.readline()
                proc.wait(timeout=15)
                if not action:
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertFalse(reply)
                else:
                    self.assertEqual(proc.returncode, 0)
                    self.assertEqual(json.loads(reply), {"status": "created" if action == "export" else "undone",
                                                         "op_id": preview["op_id"]})
                return preview

        self.assertEqual(call(None)["status"], "draft")
        self.assertFalse(self.path.parent.exists())
        actual = call("export")
        self.assertEqual(actual["status"], "draft")
        self.assertEqual(call("archive"), {"status": "created", "op_id": actual["op_id"]})
        self.assertEqual(self.fresh().run("get_status"), "undone")


if __name__ == "__main__":
    unittest.main()
