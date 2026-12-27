"""Regression checks for selective PR runs and complete release verification."""
import subprocess
import unittest
from unittest.mock import patch

import ci


class WorkflowPlan(unittest.TestCase):
    def assert_checks(self, paths, suites=(), engines=(), *, examples=None, dispatch=None):
        result = ci.plan(paths)
        self.assertEqual({k for k in ci.SUITES if result[k]}, set(suites))
        rows = result["engines"]
        expected = {
            "verify": set(engines),
            "examples": set(engines if examples is None else examples),
            "dispatch": set(engines if dispatch is None else dispatch),
        }
        for key, names in expected.items():
            self.assertEqual({r["engine"] for r in rows if r[key]}, names, key)
        self.assertEqual(len(rows), len(set.union(*expected.values())))
        self.assertEqual(result["evidence"], set(engines) == set(ci.ENGINES))

    def test_full_verification(self):
        for event in ("push", "workflow_dispatch"):
            result = ci.select(event, {})
            self.assertTrue(result["full"])
            self.assertTrue(result["evidence"])
            self.assertTrue(all(result[k] for k in ci.SUITES))
            self.assertEqual([r["engine"] for r in result["engines"]], list(ci.ENGINES))
            self.assertTrue(all(all(r.values()) for r in result["engines"]))

    def test_shared_inputs_and_unrecognised_changes(self):
        for path in ("Makefile", ".github/workflows/deploy.yml", "tooling/ci.py",
                     "implementations/engines.json", "stdlib/standard.santa",
                     "conformance/core/example.jsonl", "language/specification.md",
                     "language/grammar.ebnf", "unknown/build.sh"):
            with self.subTest(path=path):
                self.assertEqual(ci.plan(["website/build.py", path]), ci.plan())

    def test_docs_and_site(self):
        self.assert_checks(["README.md", "CONTRIBUTING.md"])
        self.assert_checks(["website/src/start.md"], ["website"])
        self.assert_checks(["language/writing.md"], ["spec", "tinsel", "website"])
        self.assert_checks(["benchmarks/results/puzzles.csv"], ["spec", "website"])

    def test_tests_follow_the_job_that_executes_them(self):
        self.assert_checks(["conformance/test_host.py", "tooling/test_ci.py"], ["spec"])
        self.assert_checks(["implementations/dancer/tests/web.mjs"], ["website"])
        self.assert_checks(["implementations/dancer/tests/memory.rs"], engines=["dancer"])

    def test_engine_dependencies(self):
        self.assert_checks(["implementations/donner/tools/test-jar"], engines=["donner"])
        self.assert_checks(["implementations/cupid/parser.ml"], ["tinsel"], ["cupid"])
        self.assert_checks(["implementations/dancer/src/vm.rs"],
                           ["prancer", "lean", "website"], ["dancer"])
        self.assert_checks(["implementations/prancer/interpreter.santa"],
                           ["prancer", "lean", "website"])
        self.assert_checks(["reference/lean/Eval.lean"], ["lean", "website"])

    def test_lightweight_integration_and_combined_changes(self):
        self.assert_checks(["tooling/tinsel/Cargo.lock"], ["tinsel", "website"],
                           dispatch=ci.ENGINES)
        self.assert_checks(["examples/fundamentals/squares.santa"],
                           ["tinsel", "prancer", "website"], examples=ci.ENGINES)
        self.assert_checks(["examples/answers.json", "tooling/tinsel/Cargo.toml",
                            "implementations/olive/src/santa.erl", "implementations/rudolph/src/lib.rs"],
                           ["tinsel", "website"], ["olive", "rudolph"],
                           examples=ci.ENGINES, dispatch=ci.ENGINES)

    @patch("ci.subprocess.check_output")
    def test_diff_keeps_both_sides_of_renames_and_handles_missing_history(self, diff):
        event = {"pull_request": {"base": {"sha": "base"}, "head": {"sha": "head"}}}
        files = ["implementations/olive/old\nname", "website/new name"]
        diff.return_value = b"\0".join(s.encode() for s in files) + b"\0"
        self.assertEqual(ci.select("pull_request", event), ci.plan(files))
        args = diff.call_args.args[0]
        for arg in ("--no-renames", "-z", "base...head"):
            self.assertIn(arg, args)
        diff.side_effect = subprocess.CalledProcessError(1, "git diff")
        with patch("sys.stderr"):
            self.assertEqual(ci.select("pull_request", event), ci.plan())
