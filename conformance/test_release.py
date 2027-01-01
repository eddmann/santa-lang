"""Checks for the distributed library and the adapter-facing release tools."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path
from unittest.mock import patch

import catalog
import grammar
import run

ROOT = run.ROOT.parent


class Release(unittest.TestCase):
    def test_damaged_library(self):
        recognizer = grammar.Grammar(
            (ROOT / "language/grammar.ebnf").read_text(encoding="utf-8")
        )
        source = (ROOT / "stdlib/standard.santa").read_text(encoding="utf-8")
        broken = source.replace("let id = |x| x", "let id = |x| )")
        with self.assertRaisesRegex(ValueError, "no complete parse"):
            recognizer.check(broken, "standard.santa")

    def test_signatures(self):
        entries = catalog.check((ROOT / "language/specification.md").read_text(encoding="utf-8"))
        self.assertEqual(entries["unfold"]["arity"], {"min": 2, "max": 2})
        self.assertEqual(entries["min"]["arity"], {"min": 1, "max": None})
        self.assertEqual(entries["get"]["arity"], {"min": 2, "max": 2})
        self.assertEqual(
            {key for key, entry in entries.items() if "break_handler" in entry},
            {"breakable", "reduce", "fold", "each", "scan", "union"},
        )
        for key in ("scan", "union"):
            self.assertEqual(entries[key]["result"], "Value")
            self.assertEqual(entries[key]["break_handler"]["result"], "payload")

    def test_library_adapter(self):
        script = """
import os,sys,pathlib,json
path=os.environ.get('SANTA_CONFORMANCE_LIBRARY')
if sys.argv[1]=="source":
    assert path and "let id = |x| x" in pathlib.Path(path).read_text(encoding="utf8")
else:
    assert path is None
print(json.dumps(dict(type='script',status='complete',value='3',duration_ms=0,console=[])))
"""
        case = next(c for c in run.cases() if c["id"] == "audit.memoPartial")
        with patch.dict(os.environ, {"SANTA_CONFORMANCE_LIBRARY": "ignored"}):
            for mode in ("source", "optimized"):
                opts = Namespace(
                    command=[sys.executable, "-c", script, mode],
                    library_mode=mode,
                    timeout=5,
                )
                self.assertIsNone(run.execute(case, opts))

    def test_core_adapter_inventory(self):
        args = [sys.executable, str(run.ROOT / "run.py"), "--profile", "core", "--dump"]
        core = {c['id'] for c in run.validate() if c.get('profile', 'core') == 'core' and not c.get('core_only')}
        for flags, expected in [([], 0), (["--core-api"], 3)]:
            output = subprocess.check_output(args + flags)
            rows = [json.loads(line) for line in output.splitlines()]
            self.assertEqual({c['id'] for c in rows if not c.get('core_only')}, core)
            self.assertEqual(len(rows), len(core) + expected)
            self.assertEqual(sum(c.get("core_only", False) for c in rows), expected)

    def test_report(self):
        with tempfile.TemporaryDirectory() as folder:
            report = Path(folder) / "result.json"
            script = """print('{"type":"script","status":"complete","value":"3","duration_ms":0,"console":[]}')"""
            subprocess.run(
                [
                    sys.executable,
                    str(run.ROOT / "run.py"),
                    "--profile",
                    "core",
                    "--match",
                    "^audit[.]memoPartial$",
                    "--report",
                    str(report),
                    "--implementation-revision",
                    "rev1",
                    "--limits",
                    "1 GiB",
                    "--reviewed",
                    "memory",
                    "--",
                    sys.executable,
                    "-c",
                    script,
                ],
                check=True,
                capture_output=True,
            )
            obj = json.loads(report.read_text())
            self.assertTrue(obj["filtered"])
            self.assertEqual(obj["results"], {"audit.memoPartial": None})
            self.assertEqual(obj["implementation_revision"], "rev1")
            self.assertEqual(obj["reviewed"], ["memory"])
            self.assertEqual(obj["omitted"], {"core_api": 3, "transport": 0})
            self.assertEqual(len(obj["unavailable"]), 3)
