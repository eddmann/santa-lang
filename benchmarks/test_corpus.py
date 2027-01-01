"""Local corpus integrity, timing and answer checks without a Santa toolchain."""
import json
from pathlib import Path
import signal
import sys
import tempfile
import time
from types import SimpleNamespace
from unittest import TestCase, skipUnless
from unittest.mock import patch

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
        self.assertEqual(check(None, self.expected, -signal.SIGXCPU, 11.2, 12), "timeout")

    def test_incomplete_trials_have_no_median(self):
        rows = [dict(status="ok", cpu=t, wall=t, rss_kib=t) for t in [1, 20, 3]]
        self.assertEqual(corpus.summarize(rows)["cpu"], 3)
        rows.append(dict(status="timeout"))
        self.assertEqual(corpus.summarize(rows), dict(passed=3, trials=4))

    def measure(self, script, budget=12):
        """Time a stand-in for the CLI, which receives -o json and the program path."""
        with tempfile.TemporaryDirectory() as folder:
            launcher = corpus.build_launcher(folder)
            path = Path(folder) / "example.santa"
            path.write_text(json.dumps(self.doc))
            engine = Path(folder) / "santa"
            engine.write_text("#!/bin/sh\n" + script)
            engine.chmod(0o755)
            return corpus.measure(launcher, engine, path, self.expected, budget)

    @skipUnless(sys.platform == "linux", "Linux timing")
    def test_measure_cli(self):
        row = self.measure('echo noise >&2; [ "$1 $2" = "-o json" ] && cat "$3"')
        self.assertEqual((row["status"], row["exit_code"]), ("ok", 0))
        self.assertGreater(row["rss_kib"], 0)
        failed = self.measure("exit 3")
        self.assertEqual((failed["status"], failed["exit_code"]), ("error", 3))

    @skipUnless(sys.platform == "linux", "Linux memory accounting")
    def test_peak_excludes_the_harness(self):
        ballast = bytearray(b"x") * (64 << 20)
        self.assertLess(self.measure('cat "$3"')["rss_kib"], len(ballast) >> 10)

    @skipUnless(sys.platform == "linux", "Linux timing")
    def test_limits_keep_the_peak(self):
        spin = self.measure("while :; do :; done", budget=1)
        self.assertEqual((spin["status"], spin["exit_code"]), ("timeout", -signal.SIGXCPU))
        self.assertGreater(spin["cpu"], 0.4)
        self.assertGreater(spin["rss_kib"], 0)
        # A command that sleeps never meets the CPU limit, only the wall limit.
        # Start the fast clock at the first measurement, after compiling the
        # launcher. The CPU-bound process above may wait a long time to run.
        start = None

        def hurried():
            nonlocal start
            now = time.monotonic()
            if start is None:
                start = now
            return now + 10000 * (now > start + 1)

        with patch.object(corpus, "time", SimpleNamespace(monotonic=hurried, sleep=time.sleep)):
            idle = self.measure("sleep 30")
        self.assertLess(time.monotonic() - start, 20)
        self.assertEqual(idle["status"], "wall")
        self.assertGreater(idle["rss_kib"], 0)
