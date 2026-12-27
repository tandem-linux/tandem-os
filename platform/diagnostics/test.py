"""Only in-memory protocol fixtures and local temporary files."""
import importlib.util
import json
from pathlib import Path
import socket
import struct
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("diag", Path(__file__).with_name("preflight.py"))
diag = importlib.util.module_from_spec(spec)
spec.loader.exec_module(diag)


class Diagnostics(unittest.TestCase):
    def test_session_class_is_categorical_and_private(self):
        for kind, expected in (("user", True), ("user-early", True), ("user-light", True),
                               ("user-early-light", True), ("greeter", False),
                               ("lock-screen", False), ("user-incomplete", False),
                               ("background", False), ("manager", False),
                               ("private-unknown", None), (None, None)):
            with self.subTest(kind=kind):
                text = "Type=wayland\nActive=yes\nRemote=no\nLockedHint=no"
                if kind is not None:
                    text += "\nClass=" + kind
                with patch.object(diag, "query", side_effect=[text, "b false\nb false"]) as query:
                    login = diag.login_state()
                self.assertIn("Class", query.call_args_list[0].args)
                self.assertIs(login["interactive_user"], expected)
                self.assertNotIn("private-unknown", json.dumps(login))

    def test_session_filters_strings(self):
        with patch.object(diag, "query", side_effect=[
                "Type=wayland\nName=secret\nRemote=no\nLockedHint=yes\nActive=yes",
                "b false\nb false", "active", 's "challenge"']), patch.object(Path, "is_file", return_value=False), \
                patch.object(diag.os, "access", return_value=False):
            report = diag.session()
        self.assertNotIn("secret", json.dumps(report))
        self.assertTrue(report["sddm_active"] and report["locked_hint"])
        self.assertIs(report["power_stable"], True)
        self.assertEqual(report["can_suspend"], "challenge")
        with patch.object(diag, "query", return_value=""), patch.object(Path, "is_file", return_value=False), \
                patch.object(diag.os, "access", return_value=False):
            report = diag.session()
        self.assertIsNone(report["locked_hint"])
        self.assertIsNone(report["can_suspend"])
        self.assertIsNone(report["power_stable"])

    def test_power_pair_requires_typed_false_and_never_leaks_raw_data(self):
        for text, sleep, shutdown, stable in (
                ("b false\nb false", False, False, True),
                ("b false\nb true", False, True, False),
                ("b true\nb false", True, False, False),
                ("b true\nb true", True, True, False),
                ('s "false"\nb false', None, False, None),
                ('b false\ns "secret"', False, None, None),
                ("i 0\nb false", None, False, None),
                ("b false\nb 0", False, None, None),
                ("b false", None, None, None),
                ("b false\nb false\nsecret", None, None, None),
                ("", None, None, None)):
            with self.subTest(text=text), patch.object(diag, "query", side_effect=["", text]) as query:
                login = diag.login_state()
                self.assertEqual(query.call_args.args, (
                    "/usr/bin/busctl", "--system", "--auto-start=no", "--allow-interactive-authorization=no",
                    "--timeout=2s", "get-property", "org.freedesktop.login1", "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager", "PreparingForSleep", "PreparingForShutdown"))
                self.assertIs(login["preparing_for_sleep"], sleep)
                self.assertIs(login["preparing_for_shutdown"], shutdown)
                self.assertIs(login["power_stable"], stable)
                self.assertNotIn("secret", json.dumps(login))

    def test_power_command_failure_or_truncation_is_unknown(self):
        success = diag.subprocess.CompletedProcess([], 0, b"b false\nb false")
        for error in (diag.subprocess.TimeoutExpired("secret", 3), OSError("secret"),
                      diag.subprocess.CompletedProcess([], 1, success.stdout),
                      diag.subprocess.CompletedProcess([], 0, success.stdout + b" " * 2048 + b"secret")):
            with patch.object(diag.subprocess, "run", side_effect=[success, error]):
                login = diag.login_state()
                self.assertIsNone(login["power_stable"])
                self.assertNotIn("secret", json.dumps(login))

    def test_gpu_and_power_sources(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "power").mkdir()
            (root / "power/state").write_text("freeze mem disk")
            (root / "power/mem_sleep").write_text("s2idle [deep]")
            card = root / "class/drm/card0/device"
            card.mkdir(parents=True)
            level = card / "gpu_busy_percent"
            level.write_text("42")
            state, counters = diag.devices(root, root)
            self.assertEqual(state["drm_cards"], 1)
            self.assertTrue(state["kernel_suspend_mem"])
            self.assertEqual(state["selected_memory_sleep"], "deep")
            with patch.object(diag, "counters", side_effect=[(100, 90, 128), (110, 98, 128)]):
                info = next(diag.sample(1, 0, counters))
            self.assertEqual(info["cpu_percent"], 20.0)
            self.assertEqual(info["max_reported_gpu_busy_percent"], 42)
            level.write_text("secret")
            with patch.object(diag, "counters", return_value=(None, None, None)):
                info = next(diag.sample(1, 0, counters))
            self.assertIsNone(info["max_reported_gpu_busy_percent"])
            self.assertNotIn("secret", json.dumps(info))

    def test_ignores_private_fields_and_only_binds_output(self):
        def event(obj, op, body):
            return struct.pack("=IHH", obj, op, 8 + len(body)) + body

        def advertise(number, interface):
            raw = interface + b"\0"
            data = struct.pack("=II", number, len(raw)) + raw.ljust((len(raw)+3)//4*4, b"\0")
            return event(2, 0, data + struct.pack("=I", 4))

        client, server = socket.socketpair()
        with client, server:
            server.sendall(advertise(1, b"wl_output") + advertise(2, b"secret") +
                           event(3, 0, bytes(4)) + event(4, 0, b"secret!!") +
                           event(4, 1, struct.pack("=Iiii", 1, 1920, 1080, 59940)) +
                           event(4, 3, struct.pack("=i", 2)) + event(5, 0, bytes(4)))
            result = diag.output_report(client)
            client.shutdown(socket.SHUT_WR)
            requests = server.makefile("rb")
            with requests:
                wire = requests.read()
        self.assertNotIn(b"secret", wire)
        self.assertEqual(wire.count(b"wl_output"), 1)
        self.assertNotIn("secret", json.dumps(result))
        self.assertEqual(result["outputs"][0]["current_mode"]["refresh_hz"], 59.94)
        self.assertEqual(result["outputs"][0]["integer_scale"], 2)


if __name__ == "__main__":
    unittest.main()
