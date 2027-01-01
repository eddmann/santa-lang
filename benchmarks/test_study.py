import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

import study


class PuzzleStudy(TestCase):
    def test_schedule_has_three_complete_rounds(self):
        rounds = list(study.schedule("ab", "xy"))
        self.assertEqual(rounds, list(study.schedule("ba", "yx")))
        self.assertEqual(len(rounds), 12)
        for trial in (1, 2, 3):
            self.assertEqual({job for job in rounds if job[2] == trial},
                             {(k, e, trial, 12) for k in "ab" for e in "xy"})

    def test_retries_never_change_scored_trials(self):
        calls = []

        def run(tasks):
            calls.append(list(tasks))
            return [dict(case=k, engine=e, trial=t, status="over" if t >= 5 or k == "b" and t == 2 else "timeout")
                    for k, e, t, budget in calls[-1]]

        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            self.assertEqual(study.study(run, folder, "ab", "x", {}), [])
            self.assertEqual(calls[1:], [[("a", "x", 4, 60)], [("a", "x", 5, 120)], []])
            rows = json.loads((folder / "cold.json").read_text())["samples"]
            self.assertEqual(len(rows), 6)
            self.assertEqual(study.outstanding(rows), [("a", "x")])
            self.assertEqual(len((folder / "additional.csv").read_text().splitlines()), 1)

    def test_wrong_answers_never_become_retries(self):
        for status in ("wrong", "error", "wall"):
            with self.assertRaisesRegex(ValueError, status):
                study.outstanding([dict(case="a", engine="x", status=status)])

    def test_scored_only_keeps_unconfirmed_pairs_visible(self):
        def timed_out(tasks):
            return [dict(case=k, engine=e, trial=t, status="timeout") for k, e, t, _ in tasks]

        with TemporaryDirectory() as tmp:
            folder = Path(tmp)
            pending = study.study(timed_out, folder, "a", "x", {}, scored_only=True)
            self.assertEqual(pending, [("a", "x")])
            self.assertEqual(len(json.loads((folder / "cold.json").read_text())["samples"]), 3)
            self.assertFalse(list(folder.glob("*.csv")))
