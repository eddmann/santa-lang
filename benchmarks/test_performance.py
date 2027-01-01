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
            dict(report(4), rss=True),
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

    def test_memory_threshold_is_independent_of_time(self):
        before, after = report(100), report(100)
        before["results"][0]["peak_mib"] = 10
        after["results"][0]["peak_mib"] = 17
        self.assertEqual(run.compare(after, before, 1.5, 8, "peak_mib"), [])
        self.assertEqual(run.compare(after, before, 1.5, 5, "peak_mib"), ["test"])
        self.assertEqual(run.compare(after, before, 1.5, 5, "cpu_ms"), [])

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


class PuzzleRegression(TestCase):
    def setUp(self):
        self.puzzles = {w.name: w for w in run.WORKLOADS if w.stress}

    def test_reference_samples(self):
        import puzzles

        # Recipe windows starting at 9, 5 (a leading zero), 18 and 2018.
        for n, expected in [(19, 5158916779), (15, 124515891), (28, 9251071085),
                            (2028, 5941429882)]:
            self.assertEqual(puzzles.recipes(n), expected)
        self.assertEqual(puzzles.memory_game(2020), 436)
        self.assertEqual(puzzles.cups(10), 18)

    def test_stress_matrix(self):
        self.assertEqual(set(self.puzzles), {"aoc-2018-14", "aoc-2020-15", "aoc-2020-23", "constant-fill"})
        for w in run.WORKLOADS:
            self.assertEqual(w.sizes(2, False), [2 * w.base, 8 * w.base])
            if not w.stress:
                self.assertEqual(w.sizes(1, True), [])
                continue
            n, answer = w.stress
            self.assertEqual(w.sizes(1, True), [n])
            self.assertEqual(w.expected(n), answer)
            self.assertNotIn("read(", w.source(n))
            self.assertEqual(w.expected(w.base), w.answer(w.base))

    def test_constant_fill_checks_both_snapshots(self):
        w = self.puzzles["constant-fill"]
        for n in (*w.sizes(1, False), w.stress[0]):
            self.assertEqual(w.expected(n), n + sum(i + 1 for i in range(0, n, 1024)))

    def test_recipe_failure_boundary(self):
        w = self.puzzles["aoc-2018-14"]
        self.assertEqual(w.stress, (258555, w.answer(258555)))
        self.assertIn("scores + [1, total - 10]", w.source(258555))

    def test_stress_rejects_missing_or_ambiguous_sizes(self):
        import contextlib
        import io

        for args in (["--case", "list-walk"], ["--scale", "2"]):
            with patch.object(sys, "argv", ["run.py", "--report", "unused.json", "--stress",
                                           *args, "--", "unused"]):
                with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ex:
                    run.main()
                self.assertEqual(ex.exception.code, 2)
