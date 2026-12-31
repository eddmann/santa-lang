"""Regression checks for the published data and benchmark importer."""

import csv
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import studies
from site_results import ENGINES, checks, write, required_payload


class SiteMeasurements(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)

    def rows(self, name):
        with (studies.RESULTS / name).open() as stream:
            return list(csv.DictReader(stream))

    def test_workload_drift(self):
        rows = self.rows("cli.csv")
        for column in ("expected", "source_sha256"):
            with self.subTest(column):
                write(self.folder / "cli.csv", [{**rows[0], column: "stale"}, *rows[1:]])
                with self.assertRaisesRegex(ValueError, "changed since measurement"):
                    studies.cli_measurements(ENGINES, self.folder)

    def test_series_coverage(self):
        rows = self.rows("cli.csv")
        for bad in (rows[1:], rows + rows[:1], [r for r in rows if r["mode"] == "cli"]):
            write(self.folder / "cli.csv", bad)
            with self.assertRaises(ValueError):
                studies.cli_measurements(ENGINES, self.folder)

    def test_reversals_use_measured_medians(self):
        def size(first, second):
            return {"series": {"a": {"cpu": {"median": first}}, "b": {"cpu": {"median": second}}}}

        timings = {"example": {2: size(1, 2), 8: size(1, 1)}}
        self.assertEqual(studies.reversals(timings), dict(count=1, total=2))
        timings["example"][8] = size(2, 3)
        self.assertEqual(studies.reversals(timings), dict(count=0, total=2))

    def test_both_measurement_revisions_must_be_full_commit_ids(self):
        revisions = studies.revisions()
        for missing in ("santa", "advent-of-code"):
            partial = revisions.copy()
            del partial[missing]
            for bad in [partial, {**partial, missing: "main"}, {**partial, missing: "0" * 8}]:
                (self.folder / "revisions.json").write_text(json.dumps(bad))
                with self.assertRaisesRegex(ValueError, "commit IDs"):
                    studies.revisions(self.folder)

    def test_retries_do_not_earn_medals(self):
        # Keep this independent of which real workloads needed a retry.
        rows = [dict(case=case, engine=name, trial=t, status="ok", cpu=1, wall=1, rss_kib=128)
                for case in ("aoc2025_day01", "aoc2025_day02") for name in ENGINES for t in (1, 2, 3)]
        (self.folder / "programs.txt").write_text("aoc2025_day01\naoc2025_day02\n")
        for r in rows[:3]:
            r.update(status="timeout", cpu=12, wall=13)
        write(self.folder / "puzzles.csv", rows)
        original = studies.puzzle_study(ENGINES, self.folder)
        for summary in original["summary"].values():
            self.assertEqual(summary["memory"], 128 / 1024)
        retry = dict(rows[0], trial=4, status="ok", cpu=15, wall=16)
        write(self.folder / "puzzles.csv", rows + [retry])
        full = studies.puzzle_study(ENGINES, self.folder)
        self.assertEqual(full["scores"], original["scores"])
        self.assertEqual((original["verified"], full["verified"]), (1, 2))
        retries = [dict(rows[0], trial=i) for i in (4, 5)] + [dict(retry, trial=6)]
        write(self.folder / "puzzles.csv", rows + retries)
        self.assertEqual(studies.puzzle_study(ENGINES, self.folder)["scores"], original["scores"])
        write(self.folder / "puzzles.csv", rows + [retry, retry])
        with self.assertRaisesRegex(ValueError, "follow-up"):
            studies.puzzle_study(ENGINES, self.folder)

    def test_missing_whole_program(self):
        rows = self.rows("puzzles.csv")
        (self.folder / "programs.txt").write_text((studies.RESULTS / "programs.txt").read_text())
        write(self.folder / "puzzles.csv", [r for r in rows if r["case"] != rows[0]["case"]])
        with self.assertRaisesRegex(ValueError, "program inventory"):
            studies.puzzle_study(ENGINES, self.folder)

    def test_invalid_published_receipt(self):
        write(self.folder / "conformance.csv", self.rows("conformance.csv"))
        receipt = (studies.RESULTS / "verification.json").read_text()
        for group, key, value in [("engines", "olive", {}), ("automated", "ids_sha256", "0" * 64)]:
            altered = json.loads(receipt)
            altered[group][key] = value
            (self.folder / "verification.json").write_text(json.dumps(altered))
            with self.subTest(group=group), self.assertRaises(ValueError):
                studies.conformance(ENGINES, self.folder)

    def test_equal_counts_need_current_cases(self):
        revision = "1" * 40
        inventory = [{"core"}, {"core", "transport"}, {"core", "api"}]
        for engine, entry in ENGINES.items():
            runtime = dict.fromkeys(required_payload(engine), "b" * 64)
            for group, name, ids in [
                ("conformance", "cli", inventory[engine == "olive"]),
                ("conformance", "core-api", {"api"}),
                ("conformance", "transport", {"transport"}),
                ("compare-core", "core-optimized", inventory[2]),
                ("compare-core", "core-source", inventory[2]),
            ]:
                target = self.folder / group / engine / (name + ".json")
                target.parent.mkdir(parents=True, exist_ok=True)
                report = dict(inconclusive=[], results=dict.fromkeys(ids), engine=engine,
                              library_mode="source" if name == "core-source" else "optimized",
                              runtime_sha256=runtime, implementation_revision=revision)
                target.write_text(json.dumps(report))
        with patch("site_results.inventory", side_effect=inventory):
            self.assertEqual(len(checks(self.folder, revision=revision)), len(ENGINES))
        # The same old subset everywhere must fail even when all reports agree.
        with patch("site_results.inventory", side_effect=inventory[:2] + [{"core", "api", "new"}]):
            with self.assertRaisesRegex(ValueError, "mismatched"):
                checks(self.folder, revision=revision)


if __name__ == "__main__":
    unittest.main()
