"""Protocol tests use hand-written observations, independent of any reindeer."""

import json
import sys
import unittest
from argparse import Namespace

import messages
import run
from protocol import static_error


class Protocol(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cases = {c["id"]: c for c in run.validate()}

    def check(self, key, data, status=0):
        run.compare(self.cases[key], status, json.dumps(data))

    def test_typed_display(self):
        data = {
            "type": "script",
            "status": "complete",
            "value": "3",
            "console": [],
            "duration_ms": 0,
        }
        self.check("runner.script", data)
        for value in (3, "3.0", None, '"3"'):
            with self.assertRaises(ValueError):
                self.check("runner.script", dict(data, value=value))

    def test_grapheme_size(self):
        data = {
            "type": "script",
            "status": "complete",
            "value": "7",
            "console": [],
            "duration_ms": 0,
        }
        self.check("text.family", dict(data, value="1"))
        with self.assertRaises(ValueError):
            self.check("text.family", data)

    def test_errors(self):
        diagnostic = {
            "type": "error",
            "code": "ZeroDivision",
            "message": "Cannot divide by zero.",
            "stack": [{"line": 1, "column": 3, "function": "<top-level>"}],
            "location": {"line": 1, "column": 3},
        }
        self.check("num.div0", diagnostic, 2)
        for status in (0, 1, 3, -9):
            with self.assertRaises(ValueError):
                self.check("num.div0", diagnostic, status)
        with self.assertRaises(ValueError):
            self.check("num.div0", dict(diagnostic, code="Syntax"), 2)
        diagnostic.pop("code")
        with self.assertRaisesRegex(ValueError, "unclassified"):
            self.check("num.div0", diagnostic, 2)

    def wording(self, key, message, *names, at=None):
        """Check an invented diagnostic, by default at the expected position."""
        case = self.cases[key]
        line, column, *path = at or case["location"]
        place = {"line": line, "column": column, **({"file": path[0]} if path else {})}
        code = case["expect"]["error"]
        static = static_error(case)
        stack = [] if static else [dict(place, function=n) for n in (*names, "<top-level>")]
        messages.check(case, dict(code=code, message=message, location=place, stack=stack))

    def test_wording(self):
        for key, message in [
            ("messages.tokenLines", 'Did not expect `"ab` here.'),
            ("messages.wordAfterNumber", "Did not expect `a` here."),
            ("messages.unknownFirst", "Unknown name `hat`. Did you mean `cat`?"),
            ("messages.importedName", "Unknown name `totl`. Did you mean `total`?"),
            ("messages.argumentUnion",
             "`sum` needs a List, Set, Dictionary, range or lazy sequence, but got a String."),
            ("messages.requireHash", "A `require` check failed."),
        ]:
            self.wording(key, message)
        for key, message in [
            ("messages.tokenLines", "Did not expect `ab` here."),
            ("messages.wordAfterNumber", "Did not expect `ab` here."),
            ("messages.unknownFirst", "Unknown name `hat`. Did you mean `bat`?"),
            ("messages.unknownFirst", "Unknown name `hat`."),
            ("messages.immutable", "Cannot change `y`. Declare it with `let mut` to allow that."),
            ("messages.argumentUnion", "`sum` needs a List, but got nil."),
            ("messages.item", "`fold` got a value of the wrong type."),
            ("messages.hash", "A `require` check failed."),
            ("messages.zero", "Cannot divide by zero"),
        ]:
            with self.subTest(case=key, message=message), self.assertRaises(ValueError):
                self.wording(key, message)

    def test_valid_templates_for_the_wrong_operation(self):
        for key, wrong in [
            ("invalid.id", "`id` takes 7 arguments, but got 99."),
            ("invalid.ints", "Cannot call a String."),
            ("invalid.ints", "`ints` needs a String, but got an Integer."),
            ("num.str", "Cannot use `+` on a String and an Integer."),
            ("audit.capMemoPartial", "`unfold` takes 2 arguments, but got 3."),
        ]:
            case = self.cases[key]
            line, column = case["location"]
            point = {"line": line, "column": column}
            error = {
                "type": "error",
                "code": case["expect"]["error"],
                "message": case["message"],
                "location": point,
                "stack": [dict(point, function="<top-level>")],
            }
            with self.subTest(case=key, wrong=wrong):
                self.check(key, error, 2)
                messages.check(case, error)
                error["message"] = wrong
                with self.assertRaises(ValueError):
                    self.check(key, error, 2)
                with self.assertRaises(ValueError):
                    messages.check(case, error)

    def test_every_error_is_worded(self):
        for key, case in self.cases.items():
            code = case["expect"].get("error")
            if code in (None, "Resource") or case.get("invalid_utf8"):
                continue
            with self.subTest(case=key), self.assertRaises(ValueError):
                self.wording(key, "Something went wrong.", at=case.get("location", [1, 1]))

    def test_frames_name_program_functions(self):
        message = "`sum` got a value of the wrong type."
        self.wording("messages.item", message)
        self.wording("messages.item", message, "<lambda>")
        with self.assertRaisesRegex(ValueError, "no program function"):
            self.wording("messages.item", message, "sum")

    def test_library_argument_types(self):
        types = [case for key, case in self.cases.items() if key.startswith("types.")]
        self.assertGreater(len(types), 900)
        for case in types:
            point = {"line": 1, "column": 1}
            diagnostic = {
                "type": "error",
                "code": "Type",
                "message": case["message"],
                "location": point,
                "stack": [dict(point, function="<top-level>")],
            }
            self.assertEqual(run.compare(case, 2, json.dumps(diagnostic)), diagnostic)
            messages.check(case, diagnostic)
            for wrong in (
                dict(diagnostic, message=case["message"].replace("needs", "wants")),
                dict(diagnostic, stack=[dict(point, function="sum"), *diagnostic["stack"]]),
            ):
                with self.assertRaises(ValueError):
                    run.compare(case, 2, json.dumps(wrong))
        self.assertEqual(
            {c["id"]: c["message"] for c in types}["types.sum_xs_String"],
            "`sum` needs a List, Set, Dictionary, range or lazy sequence, but got a String.",
        )

    def test_assertions(self):
        data = {
            "type": "test",
            "status": "complete",
            "console": [],
            "success": False,
            "summary": {"total": 1, "passed": 0, "failed": 1, "skipped": 0},
            "tests": [
                {
                    "index": 1,
                    "slow": False,
                    "status": "complete",
                    "part_one": {"actual": "42", "expected": "5", "passed": False},
                }
            ],
        }
        self.check("runner.testfail", data, 3)
        with self.assertRaises(ValueError):
            self.check("runner.testfail", data, 0)
        data["tests"][0]["part_one"]["passed"] = 0
        with self.assertRaises(ValueError):
            self.check("runner.testfail", data, 3)

    def test_parts(self):
        part = {"status": "complete", "value": "42", "duration_ms": 0}
        data = {
            "type": "solution",
            "status": "complete",
            "console": [],
            "part_one": part,
        }
        self.check("runner.single", data)
        with self.assertRaises(ValueError):
            self.check("runner.single", dict(data, part_two=part))

    def test_jsonl(self):
        text = (run.ROOT.parent / "language/specification.md").read_text(encoding="utf-8")
        stream = text.split("```jsonl\n")[1].split("```")[0]
        c = self.cases["runner.stream"]
        run.compare(c, 0, stream)
        for bad in [
            stream.rstrip(),
            stream.replace('"running"', '"complete"'),
            stream.replace("/value", "/other"),
            stream + "[]\n",
        ]:
            with self.assertRaises(ValueError):
                run.compare(c, 0, bad)

    def test_reject_invalid_json(self):
        for src in ['{"a":1,"a":2}', "null\n{}", "NaN"]:
            with self.assertRaises(ValueError):
                run.decode(src)

    def test_subprocess(self):
        command = [
            sys.executable,
            "-c",
            """
import sys, json, pathlib
assert sys.argv[1:3]==['-o','json']
assert pathlib.Path(sys.argv[3]).read_text()=='1+2'
print(json.dumps(dict(type='script',status='complete',value='3',duration_ms=0,console=[])))
""",
        ]
        opts = Namespace(command=command, timeout=5)
        self.assertIsNone(run.execute(self.cases["runner.script"], opts))
        opts.command = [sys.executable, "-c", "import sys; sys.exit(2)"]
        self.assertTrue(run.execute(self.cases["num.div0"], opts))
        opts.command = [sys.executable, "-c", "import time; time.sleep(5)"]
        opts.timeout = 0.1
        self.assertEqual(run.execute(self.cases["runner.script"], opts), "timeout")
