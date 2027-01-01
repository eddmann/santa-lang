"""Test paired timing and validation without requiring Rudolph or a compiler."""

import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest import TestCase
from unittest.mock import patch

import multicore


class Multicore(TestCase):
    def test_cpu_counts(self):
        for quota, expected in [(None, [1, 2, 4]), ("max 100", [1, 2, 4]),
                                ("250 100", [1, 2]), ("50 100", [1])]:
            self.assertEqual(multicore.capacities(range(5), quota), expected)

    def test_extra_cases_are_opt_in(self):
        default = [w.name for w in multicore.selected_cases(None)]
        self.assertEqual(default, [w.name for w in multicore.CASES])
        self.assertFalse(set(default) & {w.name for w in multicore.EXTRA_CASES})
        selected = multicore.selected_cases(["fold", "seeded-fold", "row-count", "row-count"])
        self.assertEqual([w.name for w in selected], ["fold", "seeded-fold", "row-count"])

    def test_range_answers_across_period_boundaries(self):
        cases = {w.name: w for w in multicore.EXTRA_CASES}
        for n in [1, 996, 997, 998, 2990, 2991, 2992, 10103]:
            with self.subTest(n=n):
                self.assertEqual(cases["seeded-fold"].expected(n),
                                 11 + sum(x * 17 % 997 for x in range(1, n + 1) if x % 3))
                self.assertEqual(cases["reduce"].expected(n),
                                 sum(x * 13 % 997 for x in range(n, 0, -1)))

    def test_row_answers_and_repetition(self):
        cases = {w.name: w for w in multicore.EXTRA_CASES}
        # One block contains 16 even indices. Sum F(32), F(34), ..., F(62)
        # by telescoping F(i) = F(i+1) - F(i-1), then add each offset.
        block = 6557470319842 - 1346269 + 16
        for name, expected in [("row-filter-map", block), ("row-count", 21)]:
            case = cases[name]
            self.assertEqual(case.expected(1), expected)
            self.assertEqual(case.expected(case.base), 32 * expected)
            self.assertIn("let rows = (32..64 |> list) * n", case.source(1))

    @patch("multicore.os.sched_getaffinity", create=True, return_value={3})
    @patch("multicore.os.sched_setaffinity", create=True)
    @patch("multicore.run.invoke")
    def test_paired_and_checked(self, invoke, set_affinity, get_affinity):
        opts = SimpleNamespace(engines={"before": "old", "after": "new"},
                               aot=True, batch=0, repeat=2, cpus=[1], timeout=2)
        cost = {"wall_ms": 5}
        valid = b'{"type":"script","status":"complete","console":[],"value":"1"}'
        invoke.return_value = (cost, valid)
        with tempfile.TemporaryDirectory() as td, patch("builtins.print"):
            case = multicore.CASES[0]
            row = multicore.measure(case, opts, Path(td), None, [3, 5])
            self.assertNotIn("error", row)
            self.assertEqual(list(row["compile"]), ["before", "after"])
            self.assertEqual([c.args[0][0].name for c in invoke.call_args_list[2:]],
                             ["startup-before", "startup-after", "startup-after", "startup-before"])
            invoke.return_value = (cost, valid.replace(b'"1"', b'"2"'))
            row = multicore.measure(case, opts, Path(td), None, [3, 5])
            self.assertIn("expected 1", row["error"])
            self.assertEqual(row["samples"][0]["runs"]["before"], [])
            set_affinity.assert_called_with(0, [3, 5])
