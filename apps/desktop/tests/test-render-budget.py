"""Offline parser regression for the Qt drag benchmark."""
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
    def test_qt6_threaded(self):
        row = (b"qt.scenegraph.time.renderloop: [window 0x1234][render thread 0xabcd] "
               b"syncAndRender: frame rendered in 27ms, sync=2, render=1, swap=24\n")
        data = row * 12
        result = summarize(data + row.replace(b"frame rendered in", b"start, elapsed"))
        self.assertEqual((result["loop"], result["samples"]), ("threaded", 12))
        self.assertEqual(result["loop_ms"]["p50"], 27)
        self.assertEqual(result["swap_ms"]["p95"], 24)
        for other in (rows("threaded", 12), row.replace(b"0x1234", b"0x9876")):
            with self.assertRaises(RuntimeError):
                summarize(data + other)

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
