"""Offline parser regression for the Qt 5.15 drag benchmark."""
from pathlib import Path
import runpy
import unittest

summarize = runpy.run_path(str(Path(__file__).with_name("render-budget.py")))["summarize"]


def rows(loop, count):
    polish = "" if loop == "threaded" else "polish=4, "
    return "".join(
        f"qt.scenegraph.time.renderloop: Frame rendered with '{loop}' renderloop in {index+10}ms, "
        f"{polish}sync=1, render=2, swap={index}, frameDelta=60\n" for index in range(count)
    ).encode()


class Timing(unittest.TestCase):
    def test_percentile(self):
        for loop in ("basic", "threaded", "software"):
            with self.subTest(loop=loop):
                result = summarize(b"unrelated\n"+rows(loop, 100))
                self.assertEqual(result["loop"], loop)
                self.assertEqual(result["samples"], 100)
                self.assertEqual(result["loop_ms"], {"p50": 59, "p95": 104, "p99": 108})
                self.assertEqual(result["swap_ms"]["p50"], 49)
                self.assertEqual(result["render_ms"]["p99"], 2)

    def test_rejects_ambiguous_or_short_log(self):
        for data in (b"", rows("basic", 11), rows("threaded", 20)+rows("software", 1)):
            with self.assertRaises(RuntimeError):
                summarize(data)


if __name__ == "__main__":
    unittest.main()
