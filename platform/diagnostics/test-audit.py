"""Synthetic state sequences only. No connection to an existing desktop."""
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("audit", Path(__file__).with_name("audit.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)

FIRST = ((1280, 800, 1, 60000),)
PAIR = FIRST + ((1600, 1000, 2, 60000),)
STATE = {"U": audit.OPEN, "L": audit.LOCKED, "?": audit.UNKNOWN}


def sequence(pattern, *, sleep_at=None, seconds=12, increment=1):
    data = []
    for i, symbol in enumerate(pattern):
        slept = sleep_at is not None and i >= sleep_at
        data.append(audit.Point(i, seconds if slept else 0, increment if slept else 0,
                                (99, 123456789), STATE[symbol], FIRST))
    return data


def seen(points, headless=False):
    report = audit.analyze(points, 1, headless)
    return {k for k, value in report["checks"].items() if value == "observed"}


class Evidence(unittest.TestCase):
    def test_three_stable_states(self):
        self.assertEqual(seen(sequence("UULLUU")), {"active", "lock_cycle"})
        for pattern in ("LLUULL", "UULUU", "UU??LLUU", "UU", "UULLU", "UULL?UU"):
            self.assertNotIn("lock_cycle", seen(sequence(pattern)))

    def test_wayland_greeter_is_not_a_logged_in_user(self):
        # The display stays put. Only logind tells the greeter, the user's
        # own session and a separate lock-screen session apart.
        display = {"protocols_advertised": {"xdg_shell": True}}
        for classes, expected in (
                (["user"] * 6, {"active", "lock_cycle"}),
                (["greeter"] * 6, set()),
                (["user"] * 2 + ["lock-screen"] * 2 + ["user"] * 2, {"active"}),
                (["user"] * 2 + [None] * 2 + ["user"] * 2, {"active"})):
            points = []
            for point, kind in zip(sequence("UULLUU"), classes):
                hint = "yes" if point.state == audit.LOCKED else "no"
                raw = f"Type=wayland\nActive=yes\nRemote=no\nLockedHint={hint}"
                if kind is not None:
                    raw += "\nClass=" + kind
                with patch.object(audit.diag, "query", side_effect=[raw, "b false\nb false"]):
                    state = audit.local_state(audit.diag.login_state(), display)
                points.append(point._replace(state=state))
            with self.subTest(classes=classes):
                self.assertEqual(seen(points), expected)
                report = audit.analyze(points, 1, False)
                if "lock_cycle" not in expected:
                    self.assertIn("missing_login", report["warnings"])
                self.assertFalse(report["hardware_verified"])

    def test_power_transition_or_unknown_does_not_bridge_login_samples(self):
        display = {"protocols_advertised": {"xdg_shell": True}}
        stable = "b false\nb false"
        for fault in ("b true\nb false", "b false\nb true", 's "false"\nb false',
                      'b false\ns "secret"', "b false", ""):
            with self.subTest(fault=fault):
                points = []
                for i, point in enumerate(sequence("UULLLLUU", sleep_at=4)):
                    hint = "yes" if point.state == audit.LOCKED else "no"
                    raw = f"Type=wayland\nClass=user\nActive=yes\nRemote=no\nLockedHint={hint}"
                    with patch.object(audit.diag, "query", side_effect=[raw, fault if i == 4 else stable]):
                        state = audit.local_state(audit.diag.login_state(), display)
                    points.append(point._replace(state=state))
                self.assertEqual(points[4].state, audit.UNKNOWN)
                self.assertEqual(seen(points), {"active", "sleep"})
                report = audit.analyze(points, 1, False)
                self.assertIn("missing_login", report["warnings"])
                self.assertNotIn("secret", json.dumps(report) + audit.readable(report))

    def test_power_must_be_explicitly_idle_even_with_a_stale_summary(self):
        display = {"protocols_advertised": {"xdg_shell": True}}
        login = dict(wayland_login=True, interactive_user=True, active=True, remote=False,
                     locked_hint=False, preparing_for_sleep=False, preparing_for_shutdown=False, power_stable=True)
        self.assertEqual(audit.local_state(login, display), audit.OPEN)
        for key in ("preparing_for_sleep", "preparing_for_shutdown"):
            missing = login.copy()
            del missing[key]
            self.assertEqual(audit.local_state(missing, display), audit.UNKNOWN)
            for value in (0, True, None, "false"):
                self.assertEqual(audit.local_state(login | {key: value}, display), audit.UNKNOWN)

    def test_independent_lock_and_wake_cycles(self):
        points = sequence("UULLUULLLLUU", sleep_at=8)
        statuses = seen(points)
        self.assertEqual(statuses, {"active", "lock_cycle", "sleep", "locked_resume"})
        self.assertNotIn("lock_cycle", seen(sequence("UULLLLUU", sleep_at=4)))
        self.assertFalse(seen(points, headless=True))

    def test_missing_or_weak_sleep_signals(self):
        for gap, count in ((0, 1), (1, 1), (5, 0), (8, 2)):
            points = sequence("UULLLLUU", sleep_at=4, seconds=gap, increment=count)
            self.assertNotIn("sleep", seen(points))
            self.assertNotIn("locked_resume", seen(points))
            self.assertIn("weak_sleep", audit.analyze(points, 1, False)["warnings"])
        points = [p._replace(success=None) for p in sequence("UULLLLUU", sleep_at=4)]
        self.assertNotIn("sleep", seen(points))

    def test_lock_must_bracket_sleep(self):
        for pattern in ("UUUULLUU", "UULL?LUU", "UULLLUU", "UULLLL", "UULLUU"):
            points = sequence(pattern, sleep_at=4)
            self.assertIn("sleep", seen(points))
            self.assertNotIn("locked_resume", seen(points))
        self.assertIn("unlocked_after", audit.analyze(points, 1, False)["warnings"])

    def test_report_never_drops_a_later_ambiguous_resume(self):
        data = sequence("UULLLLUU", sleep_at=4)
        data += [audit.Point(8 + i, 12 if i < 2 else 19, 1 if i < 2 else 2,
                             (99, 123456789), STATE[symbol], FIRST)
                 for i, symbol in enumerate("LLUU")]
        report = audit.analyze(data, 1, False)
        self.assertEqual(sum(e["sleep_confirmed"] for e in report["transitions"]), 2)
        self.assertIn("unlocked_after", report["warnings"])
        self.assertIn("成功计数增加 1", audit.readable(report))

    def test_do_not_merge_sessions(self):
        for change in ({"owner": (1, 42)}, {"awake": 8}):
            data = sequence("UULLUU")
            data[3] = data[3]._replace(**change)
            self.assertNotIn("lock_cycle", seen(data))
            self.assertIn("break", audit.analyze(data, 1, False)["warnings"])

    def test_stable_dual_display_transition(self):
        states = (FIRST, FIRST, PAIR, PAIR, FIRST, FIRST)
        data = [p._replace(outputs=m) for p, m in zip(sequence("??????"), states)]
        self.assertEqual(seen(data), {"multiple", "changed", "restored"})
        data[3] = data[3]._replace(outputs=None)
        self.assertFalse(seen(data))
        self.assertNotIn("123456789", json.dumps(audit.analyze(data, 1, True)))

    def test_only_known_local_session_and_anonymous_modes(self):
        mode = {"width_px": 1280, "height_px": 800, "refresh_hz": None}
        display = {"protocols_advertised": {"xdg_shell": True},
                   "outputs": [{"current_mode": mode, "integer_scale": i, "name": "private"}
                               for i in (1, 2)]}
        original = audit.summarize_outputs(display)
        display["outputs"].reverse()
        self.assertEqual(audit.summarize_outputs(display), original)
        login = dict(wayland_login=True, interactive_user=True, remote=False, active=True, locked_hint=False,
                     preparing_for_sleep=False, preparing_for_shutdown=False)
        for state in ({"active": False}, {"remote": True}, {"locked_hint": None}, {"wayland_login": None}):
            self.assertEqual(audit.local_state(login | state, display), audit.UNKNOWN)
        with patch.object(audit, "socket_identity", return_value=(1, 123456789)), \
             patch.object(audit.diag, "wayland", return_value=display), \
             patch.object(audit.diag, "login_state", return_value=login | {"user": "private"}), \
             patch.object(audit.diag, "read", return_value="123456789"), \
             patch.object(audit, "clock_gap", return_value=0):
            report = audit.analyze([audit.capture(False)], 1, False)
        for secret in ("private", "123456789"):
            self.assertNotIn(secret, json.dumps(report) + audit.readable(report))
        self.assertFalse(report["hardware_verified"])

    def test_empty_or_interrupted(self):
        report = audit.analyze([], 1, False, True)
        self.assertIn("interrupted", report["warnings"])
        self.assertNotIn("已观测", audit.readable(audit.analyze([], 1, False)))
        self.assertEqual(set(report["checks"].values()), {"unverified"})


if __name__ == "__main__":
    unittest.main()
