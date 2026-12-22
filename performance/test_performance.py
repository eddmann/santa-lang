"""Tests for timing and regression handling. No Santa toolchain required."""

import json
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest import TestCase
from unittest.mock import patch

import run


def report(elapsed):
    return {
        "schema": 1,
        "aot": False,
        "results": [
            {"id": "test", "expected": "1", "source_sha256": "abcd", "cpu_ms": elapsed}
        ],
    }


class Regression(TestCase):
    def test_relative_and_absolute_thresholds(self):
        for current, expected in [(101, []), (150, []), (151, ["test"])]:
            self.assertEqual(
                run.compare(report(current), report(100), 1.5, 25, "cpu_ms"), expected
            )
        self.assertEqual(run.compare(report(15), report(1), 1.5, 25, "cpu_ms"), [])

    def test_reject_changed_workloads(self):
        for key in ["id", "expected", "source_sha256"]:
            baseline = report(30)
            baseline["results"][0][key] = "different"
            with self.assertRaises(ValueError):
                run.compare(report(30), baseline, 1.5, 25, "cpu_ms")

    def test_reject_changed_mode_and_bad_baselines(self):
        for base in (
            dict(report(4), aot=True),
            report(0),
            report(float("nan")),
            dict(report(4), schema=2),
        ):
            with self.assertRaises(ValueError):
                run.compare(report(30), base, 1.5, 25, "cpu_ms")

    def test_result_is_verified(self):
        valid = {"type": "script", "status": "complete", "console": [], "value": "3"}
        run.validate(json.dumps(valid), 3)
        for response in [
            [],
            dict(valid, status="error"),
            dict(valid, value="4"),
            dict(valid, console=["hi"]),
        ]:
            with self.assertRaises(ValueError):
                run.validate(json.dumps(response), 3)

    def test_timeout_and_nonzero_exit(self):
        for code, seconds in [
            ("import time; time.sleep(30)", 0.1),
            ("raise SystemExit(3)", 10),
        ]:
            with self.assertRaises(ValueError):
                run.invoke([sys.executable, "-c", code], seconds)

    def test_matrix_is_unambiguous(self):
        self.assertEqual(len({w.name for w in run.WORKLOADS}), len(run.WORKLOADS))
        for w in run.WORKLOADS:
            self.assertGreater(w.base, 0)
            self.assertNotEqual(w.source(w.base), w.source(4 * w.base))
            self.assertIsInstance(w.answer(w.base), int)

    def test_compile_once_warmup_excluded(self):
        opts = SimpleNamespace(
            command=["compiler"], warmup=1, repeat=3, timeout=60, aot=True
        )

        def result(ms):
            return {
                "wall_ms": 2 * ms,
                "cpu_ms": ms,
            }, b'{"type":"script","status":"complete","console":[],"value":"6"}'

        with (
            tempfile.TemporaryDirectory() as d,
            patch.object(
                run, "invoke", side_effect=map(result, [500, 300, 4, 2, 9])
            ) as call,
        ):
            row = run.measure(run.WORKLOADS[0], 2, opts, Path(d))
            self.assertEqual(call.call_count, 5)
            self.assertEqual(row["compile"]["cpu_ms"], 500)
            self.assertEqual(row["cpu_ms"], 4)
            self.assertEqual(row["wall_ms"], 8)

    def test_wrong_answer_is_never_timed(self):
        opts = SimpleNamespace(
            command=["cli"], warmup=0, repeat=1, timeout=60, aot=False
        )
        with (
            tempfile.TemporaryDirectory() as d,
            patch.object(run, "invoke", return_value=({}, b"{}")),
        ):
            row = run.measure(run.WORKLOADS[0], 3, opts, Path(d))
            self.assertIn("error", row)
            self.assertEqual(row["runs"], [])
