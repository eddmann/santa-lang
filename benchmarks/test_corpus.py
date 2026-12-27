"""Local corpus integrity, timing and answer checks without a Santa toolchain."""
import json
from pathlib import Path
import signal
import sys
import tempfile
from unittest import TestCase, skipUnless

import corpus


class Corpus(TestCase):
    expected = {"part_one": corpus.digest(b"42")}
    doc = {"status": "complete", "part_one": {"status": "complete", "value": "42"}}

    def test_validate_files(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "program.santa").write_bytes(b"part_one: 42")
            (root / "data").write_bytes(b"test")
            case = {"path": "program.santa", "sha": corpus.digest(b"part_one: 42"),
                    "input": "data", "input_sha": corpus.digest(b"test"),
                    "expected": self.expected}
            corpus.validate(root, {"sample": case})
            (root / "data").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "sample: input"):
                corpus.validate(root, {"sample": case})
            (root / "program.santa").write_text("part_one: 0")
            with self.assertRaisesRegex(ValueError, "sample: path"):
                corpus.validate(root, {"sample": case})

    def test_complete_answers_and_budget(self):
        check = corpus.classify
        self.assertEqual(check(self.doc, self.expected, 0, 12, 12), "ok")
        self.assertEqual(check(self.doc, self.expected, 0, 12.01, 12), "over")
        self.assertEqual(check({}, self.expected, 0, 0.1, 12), "error")
        self.assertEqual(check(self.doc, self.expected, 1, 0.1, 12), "error")
        self.assertEqual(check(self.doc, {"part_two": "x"}, 0, 1, 12), "wrong")
        extra = dict(self.doc, part_two=self.doc["part_one"])
        self.assertEqual(check(extra, self.expected, 0, 1, 12), "wrong")
        self.assertEqual(check(self.doc, self.expected, -signal.SIGKILL, 1, 12), "error")
        self.assertEqual(check(None, self.expected, -signal.SIGKILL, 12, 12), "timeout")

    def test_incomplete_trials_have_no_median(self):
        rows = [dict(status="ok", cpu=t, wall=t, rss_kib=t) for t in [1, 20, 3]]
        self.assertEqual(corpus.summarize(rows)["cpu"], 3)
        rows.append(dict(status="timeout"))
        self.assertEqual(corpus.summarize(rows), dict(passed=3, trials=4))

    @skipUnless(sys.platform == "linux", "Linux timing")
    def test_measure_cli(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "example.santa"
            path.write_text(json.dumps(self.doc))
            # Using cat also works when the temporary directory is mounted noexec.
            from unittest.mock import patch
            popen = corpus.subprocess.Popen

            def cli(command, **kwargs):
                self.assertEqual(command[1:3], ["-o", "json"])
                return popen(["cat", command[-1]], **kwargs)

            with patch.object(corpus.subprocess, "Popen", cli):
                row = corpus.measure("santa", path, self.expected, 12)
            self.assertEqual(row["status"], "ok")
            self.assertGreater(row["rss_kib"], 0)
