"""Regression checks for selective PR runs and complete release verification."""
import re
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
        self.assert_checks(["CONTRIBUTING.md"])
        for path in ("README.md", "conformance/README.md", "conformance/host-coverage.md",
                     "reference/README.md", "reference/lean/README.md"):
            with self.subTest(path=path):
                self.assert_checks([path], ["spec"])
        self.assert_checks(["website/src/start.md"], ["website"])
        self.assert_checks(["language/writing.md"], ["spec", "tinsel", "website"])
        self.assert_checks(["benchmarks/results/puzzles.csv"], ["spec", "website"])

    def test_tests_follow_the_job_that_executes_them(self):
        self.assert_checks(["conformance/test_host.py", "tooling/test_ci.py"], ["spec"])
        self.assert_checks(["implementations/dancer/tests/web.mjs"], ["website"])
        self.assert_checks(["implementations/dancer/tests/memory.rs"], engines=["dancer"])

    def test_engine_dependencies(self):
        self.assert_checks(["implementations/donner/tools/test-jar"], ["website"], ["donner"])
        self.assert_checks(["implementations/cupid/parser.ml"], ["tinsel", "website"], ["cupid"])
        self.assert_checks(["implementations/rudolph/src/parse.rs"], ["tinsel", "website"], ["rudolph"])
        self.assert_checks(["implementations/dancer/src/vm.rs"],
                           ["prancer", "lean", "website"], ["dancer"])
        self.assert_checks(["implementations/prancer/interpreter.santa"],
                           ["prancer", "lean", "website"])
        self.assert_checks(["reference/lean/Eval.lean"], ["lean", "website"])

    def test_every_excerpt_selects_the_site_that_quotes_it(self):
        # Read the chapters independently of the selector.
        chapters = [ci.ROOT / "website/src/inside" / (name + ".md") for name in ci.ENGINES]
        for chapter in chapters:
            sources = [line.removeprefix("@source ").split("|")[0]
                       for line in chapter.read_text().splitlines() if line.startswith("@source ")]
            self.assertEqual(len(sources), 12, chapter)
            for source in set(sources):
                path = f"implementations/{chapter.stem}/{source}"
                with self.subTest(path=path):
                    self.assertTrue((ci.ROOT / path).is_file())
                    self.assertTrue(ci.plan([path])["website"])
        with patch.object(ci, "QUOTED", {"implementations/olive/tests/quoted.erl"}):
            self.assertTrue(ci.plan(["implementations/olive/tests/quoted.erl"])["website"])
            self.assertFalse(ci.plan(["implementations/olive/tests/other.erl"])["website"])

    def test_removed_guides_check_links_from_the_site(self):
        guide = "implementations/prancer/README.md"
        self.assert_checks([guide])
        # Both sides of a rename reach the selector. The old side is gone.
        self.assert_checks([guide.replace("README", "OLD"), guide], ["website"])

    def test_recorded_exercises_run_on_every_engine(self):
        self.assert_checks(["website/src/inside/labs.json"], ["website"], examples=ci.ENGINES)
        self.assert_checks(["website/capture.py"], ["website"], examples=ci.ENGINES)
        self.assert_checks(["website/src/inside/olive.md"], ["website"])
        for path in ci.RECORDED:
            self.assertTrue((ci.ROOT / path).is_file(), path)

    def test_required_check_covers_every_job(self):
        workflow = (ci.ROOT / ".github/workflows/deploy.yml").read_text()
        jobs = re.findall(r"^  (\w+):$", workflow.partition("\njobs:\n")[2], re.MULTILINE)
        needs = re.search(r"^  required:\n.*?needs: \[(.*?)\]\n    if: always\(\)", workflow,
                          re.MULTILINE | re.DOTALL)
        self.assertEqual(set(needs[1].split(", ")), set(jobs) - {"required", "publish"})

    def test_only_a_requested_run_on_main_publishes(self):
        workflow = (ci.ROOT / ".github/workflows/deploy.yml").read_text()
        rule = workflow.partition("\n  publish:\n")[2].partition("runs-on:")[0]
        for condition in ("success()", "inputs.publish", "refs/heads/main", "outputs.full"):
            self.assertIn(condition, rule)
        self.assertIn("default: false", workflow.partition("\npermissions:")[0])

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
