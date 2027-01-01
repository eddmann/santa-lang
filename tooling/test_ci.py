"""Regression checks for selective PR runs and complete release verification."""
import re
import subprocess
import unittest
from unittest.mock import patch

import ci


class WorkflowPlan(unittest.TestCase):
    def assert_checks(self, paths, suites=(), engines=(), *, examples=None, dispatch=None, firmware=False):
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
        self.assertEqual(result["firmware"], firmware)

    def test_dialect_and_shared_sources_reach_each_consumer(self):
        dialect = ["interpreter", "website"]
        shared = ["interpreter", "compiler", "lean", "website"]
        cases = {
            "santa": ["interpreter"],
            "dialects/sleigh/src/export.santa": dialect,
            "dialects/sleigh/src/sleighcompile.santa": dialect,
            "dialects/sleigh/compiler/sleighcompile.sleigh": dialect,
            "dialects/sleigh/examples/aoc2022_day01.sleigh": dialect,
            "dialects/sleigh/examples/macros/aoc2021_day02.sleigh": dialect,
            "shared/santa/frontend/parser.santa": shared,
            "shared/santa/syntax/lexer.santa": shared,
            "shared/santa/santa_host.py": shared,
        }
        for path, suites in cases.items():
            with self.subTest(path=path):
                result = ci.plan([path])
                self.assertEqual([k for k in ci.SUITES if result[k]], suites)
                self.assertEqual([r["engine"] for r in result["engines"]], list(ci.ENGINES))
                for row in result["engines"]:
                    self.assertTrue(row["sleigh"])
                    self.assertFalse(row["verify"] or row["examples"] or row["dispatch"])
                self.assertFalse(result["firmware"])

    def test_full_verification(self):
        for event in ("push", "workflow_dispatch"):
            result = ci.select(event, {})
            self.assertTrue(result["full"])
            self.assertTrue(result["firmware"])
            self.assertTrue(result["evidence"])
            self.assertTrue(all(result[k] for k in ci.SUITES))
            self.assertEqual([r["engine"] for r in result["engines"]], list(ci.ENGINES))
            for row in result["engines"]:
                self.assertTrue(all(row[key] for key in ("verify", "dispatch", "examples", "sleigh")))
                self.assertTrue(row["capture"])

    def test_shared_inputs_and_unrecognised_changes(self):
        for path in ("Makefile", ".github/workflows/deploy.yml", "tooling/ci.py",
                     "implementations/engines.json", "stdlib/standard.santa",
                     "conformance/core/example.jsonl", "language/specification.md",
                     "language/grammar.ebnf", "unknown/build.sh"):
            with self.subTest(path=path):
                self.assertEqual(ci.plan(["website/build.py", path]), ci.plan())

    def test_docs_and_site(self):
        self.assert_checks(["AGENTS.md"])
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

    def test_previews(self):
        for name, path in (("dasher", "src/runtime.wat"), ("dasher", "host/bridge.js"), ("blitzen", "main.rkt")):
            files = [f"implementations/{name}/{path}"]
            self.assert_checks(files, ["compiler", "website"] if name == "dasher" else ["website"], engines=[name])
            row, = ci.plan(files)["engines"]
            self.assertTrue(row["sleigh"])
            self.assertTrue(row["capture"])

    def test_compiler_dependencies_and_bootstrap(self):
        self.assert_checks(["shared/wasm/functions.wat"], ["compiler", "website"], ["dasher"])
        self.assert_checks(["reference/compiler/main.santa"], ["compiler", "website"])
        workflow = (ci.ROOT / ".github/workflows/reference.yml").read_text()
        for command in ("make build IMPL=dancer", "make verify-sleigh", "make verify-compiler",
                        "make verify-compiler-transport"):
            self.assertIn(command, workflow)

    def test_preview_toolchains_and_combined_evidence(self):
        workflow = (ci.ROOT / ".github/workflows/implementations.yml").read_text()
        for name, action in (("dasher", "actions/setup-node"), ("dasher", "taiki-e/install-action"),
                             ("blitzen", "Bogdanp/setup-racket")):
            self.assertRegex(workflow, rf"uses: {action}@.*\n +if: matrix.engine == '{name}'")
        self.assertIn("node-version: '24'", workflow)
        self.assertIn("tool: wasm-tools@1.227.1", workflow)
        self.assertIn("--checks build --include-previews", workflow)

    def test_engine_dependencies(self):
        self.assert_checks(["implementations/donner/tools/test-jar"], ["website"], ["donner"])
        self.assert_checks(["implementations/cupid/parser.ml"], ["tinsel", "website"], ["cupid"])
        self.assert_checks(["implementations/rudolph/src/parse.rs"], ["tinsel", "website"], ["rudolph"])
        self.assert_checks(["implementations/dancer/src/vm.rs"],
                           ["interpreter", "compiler", "lean", "website"], ["dancer"])
        self.assert_checks(["reference/interpreter/interpreter.santa"],
                           ["interpreter", "website"])
        self.assert_checks(["reference/lean/Eval.lean"], ["lean", "website"])

    def test_lisp_and_embedded_changes(self):
        self.assert_checks(["implementations/comet/compiler.lisp"], ["website"], ["comet"])
        self.assert_checks(["implementations/vixen/cli.cpp"], ["website"], ["vixen"])
        self.assert_checks(["implementations/vixen/tests/regression.py"], engines=["vixen"])
        for path in ("values.inc", "vixen.cpp", "generate.py"):
            self.assert_checks(["implementations/vixen/" + path], ["website"], ["vixen"], firmware=True)
        self.assert_checks(["implementations/vixen/firmware/probe.py"], firmware=True)
        self.assert_checks(["implementations/vixen/firmware/sdkconfig.defaults",
                            "implementations/comet/calls.lisp"], ["website"], ["comet"], firmware=True)
        for path, engine in ci.CAPTURE_TOOLS.items():
            self.assertTrue((ci.ROOT / path).is_file(), path)
            self.assert_checks([path], ["website"], examples=[engine])

    def test_firmware_verification_is_required_before_publication(self):
        workflow = (ci.ROOT / ".github/workflows/deploy.yml").read_text()
        self.assertIn("needs.plan.outputs.firmware == 'true'", workflow)
        self.assertIn("firmware: ${{ steps.select.outputs.firmware }}", workflow)
        engines = (ci.ROOT / ".github/workflows/implementations.yml").read_text()
        self.assertIn("if: inputs.firmware", engines)
        self.assertIn("make firmware IMPL=vixen", engines)
        self.assertIn("make emulate IMPL=vixen", engines)
        self.assertIn("--match .", engines)
        self.assertIn("--suite runner", engines)

    def test_every_excerpt_selects_the_site_that_quotes_it(self):
        # Read the chapters independently of the selector.
        chapters = [ci.ROOT / "website/src/inside" / (name + ".md") for name in ci.ENGINES]
        for chapter in chapters:
            sources = [line.removeprefix("@source ").split("|")[0]
                       for line in chapter.read_text().splitlines() if line.startswith("@source ")]
            self.assertEqual(len(sources), 12, chapter)
            for source in set(sources):
                path = source if source.startswith("shared/") else f"implementations/{chapter.stem}/{source}"
                with self.subTest(path=path):
                    self.assertTrue((ci.ROOT / path).is_file())
                    self.assertTrue(ci.plan([path])["website"])
        with patch.object(ci, "QUOTED", {"implementations/prancer/tests/quoted.erl"}):
            self.assertTrue(ci.plan(["implementations/prancer/tests/quoted.erl"])["website"])
            self.assertFalse(ci.plan(["implementations/prancer/tests/other.erl"])["website"])

    def test_removed_guides_check_links_from_the_site(self):
        guide = "reference/interpreter/README.md"
        self.assert_checks([guide])
        # Both sides of a rename reach the selector. The old side is gone.
        self.assert_checks([guide.replace("README", "OLD"), guide], ["website"])

    def test_recorded_exercises_run_on_every_engine(self):
        self.assert_checks(["website/src/inside/labs.json"], ["website"], examples=ci.ENGINES)
        self.assert_checks(["website/capture.py"], ["website"], examples=ci.ENGINES)
        self.assert_checks(["website/src/inside/prancer.md"], ["website"])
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
        self.assert_checks(["tooling/tinsel/Cargo.lock"], ["tinsel", "interpreter", "website"],
                           dispatch=ci.ENGINES)
        self.assert_checks(["examples/fundamentals/squares.santa"],
                           ["tinsel", "interpreter", "website"], examples=ci.ENGINES)
        self.assert_checks(["examples/answers.json", "tooling/tinsel/Cargo.toml",
                            "implementations/prancer/src/santa.erl", "implementations/rudolph/src/lib.rs"],
                           ["tinsel", "interpreter", "website"], ["prancer", "rudolph"],
                           examples=ci.ENGINES, dispatch=ci.ENGINES)

    @patch("ci.subprocess.check_output")
    def test_diff_keeps_both_sides_of_renames_and_handles_missing_history(self, diff):
        event = {"pull_request": {"base": {"sha": "base"}, "head": {"sha": "head"}}}
        files = ["implementations/prancer/old\nname", "website/new name"]
        diff.return_value = b"\0".join(s.encode() for s in files) + b"\0"
        self.assertEqual(ci.select("pull_request", event), ci.plan(files))
        args = diff.call_args.args[0]
        for arg in ("--no-renames", "-z", "base...head"):
            self.assertIn(arg, args)
        diff.side_effect = subprocess.CalledProcessError(1, "git diff")
        with patch("sys.stderr"):
            self.assertEqual(ci.select("pull_request", event), ci.plan())
