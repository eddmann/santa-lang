"""Protocol tests use hand-written observations, independent of any reindeer."""

import json
import sys
import unittest
from argparse import Namespace

import run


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
            "message": "division by zero",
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
