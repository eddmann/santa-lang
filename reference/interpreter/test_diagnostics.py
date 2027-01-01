"""Host-byte and guest-frame checks that decoded virtual file fixtures cannot cover."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


import adapter
import bundle

HERE = Path(__file__).resolve().parent


class Diagnostics(unittest.TestCase):
    def setUp(self):
        project = tempfile.TemporaryDirectory()
        self.addCleanup(project.cleanup)
        self.entry = Path(project.name) / "main.santa"
        self.library = self.entry.with_name("math.santa")

    def failed(self, *args):
        result = subprocess.run(
            [*args, self.entry], capture_output=True, text=True, timeout=60
        )
        self.assertEqual(result.returncode, 2, result)
        return result

    def adapter(self, *args):
        result = self.failed(sys.executable, HERE / "adapter.py", "-o", "json", *args)
        return json.loads(result.stdout)

    def test_console_cannot_replace_diagnostic(self):
        for mode in ([], ["--walk"], ["--runner"]):
            for message in ('Interpreting Santa diagnostic [1,2,3,4]',
                            'before\nInterpreting Santa diagnostic ["Type","wrong",3,4]',
                            '["Import","Cannot import missing.santa",3,4]'):
                with self.subTest(mode=mode, message=message):
                    self.entry.write_text(f'puts({json.dumps(message)}); 1 / 0')
                    result = self.failed(HERE / "run", *mode)
                    self.assertEqual(result.stdout, message + "\n")
                    self.assertIn("ZeroDivision", result.stderr)
                    self.assertNotIn("Interpreting Santa diagnostic", result.stderr)

    def test_bytes(self):
        self.entry.write_text('false && import "./math.santa"')
        for content, code, point in [
            (None, "Import", {"line": 1, "column": 10}),
            (b"\xff", "Syntax", {"line": 1, "column": 1, "file": "math.santa"}),
            ("\ufeff\r\n🔔".encode() + b"\xe2\x82", "Syntax",
             {"line": 2, "column": 2, "file": "math.santa"}),
        ]:
            with self.subTest(content=content):
                if content is not None:
                    self.library.write_bytes(content)
                error = self.adapter()
                self.assertEqual(error["code"], code)
                self.assertEqual(error["stack"], [])
                self.assertEqual(error["location"], point)
                output = self.failed(HERE / "run").stderr
                self.assertIn(code + " at ", output)
                self.assertIn("{line}:{column}: ".format(**point), output)

    def test_rejected_import_never_inspects_a_neighbour(self):
        self.library.write_bytes(b"\xff")
        self.entry.write_text('import "math.santa"')
        for flags in [(), ("--no-trace",), ("--runner",)]:
            with self.subTest(flags=flags):
                error = self.adapter(*flags)
                self.assertEqual(error["code"], "Import")
                self.assertEqual(error["message"], 'Cannot import "math.santa".')
                self.assertEqual(error["location"], {"line": 1, "column": 1})

    def test_failed_read_uses_resolved_file_and_retains_literal(self):
        self.entry.write_text(r'import "./missing/../quoted\"name.santa"')
        error = self.adapter()
        self.assertEqual(error["message"], r'Cannot import "./missing/../quoted\"name.santa".')
        self.entry.with_name('quoted"name.santa').write_bytes(b"\xff")
        for flags in [(), ("--no-trace",)]:
            with self.subTest(flags=flags):
                error = self.adapter(*flags)
                self.assertEqual(error["code"], "Syntax")
                self.assertEqual(error["location"]["file"], 'quoted"name.santa')

    def test_nul_before_normalisation(self):
        self.library.write_text("42")
        self.entry.write_text('import "./bad\0/../math.santa"')
        self.assertEqual(self.adapter()["code"], "Import")
        # All other valid path scalars, including U+0001, remain usable.
        self.entry.write_text('import "./bad\x01/../math.santa"')
        self.assertEqual(subprocess.check_output([HERE / "run", self.entry], text=True), "42\n")

    def test_core_section_names_the_section_at_the_attribute(self):
        self.entry.write_text('@slow test: { part_one: 1 }')
        error = self.adapter()
        self.assertEqual(error["code"], "Section")
        self.assertEqual(error["message"], "`test` cannot go here.")
        self.assertEqual(error["location"], {"line": 1, "column": 1})

    def test_embedded_source_uses_santa_string_escapes(self):
        literal = 'let x = "\x01"\r\n// literal \\u0001 and 🙂'
        self.entry.write_text(bundle.quote(literal))
        output = subprocess.check_output([HERE / "run", self.entry], timeout=60)
        self.assertEqual(json.loads(output, strict=False), literal)

    def test_validation_before_linking(self):
        self.entry.write_text('import "./missing.santa"; part_one: 1; part_one: 2')
        self.assertEqual(self.adapter("--runner")["code"], "Section")
        self.entry.write_text('false && import "./missing.santa"; 5 +')
        self.assertEqual(self.adapter()["code"], "Syntax")

    def test_primitive_callback_and_break_frames(self):
        cases = [
            ("let f = |v| int(v)\nf(#{})", "Type", 1, 13, 2),
            ("let f = |v| 1 / v\nlet delayed = map(f, seq([0]))\nfirst(delayed)",
             "ZeroDivision", 1, 15, 3),
            ("let leave = || { break 42 }\nbreakable(leave)\nlet f = || 1 / 0\nf()",
             "ZeroDivision", 3, 14, 4),
        ]
        for source, code, row, column, caller in cases:
            with self.subTest(source=source):
                self.entry.write_text(source)
                doc = self.adapter()
                self.assertEqual(doc["code"], code)
                self.assertEqual(doc["stack"], [
                    {"function": "f", "line": row, "column": column},
                    {"function": "<top-level>", "line": caller, "column": 1},
                ])

    def test_delayed_library_contracts_and_callbacks(self):
        host = os.environ.get("SANTA", "santa")
        src = bundle.interpreter()
        library = HERE.parents[1] / "stdlib/standard.santa"
        for script in (adapter.driver(src), adapter.prepared(host, src, library)):
            def execute(source):
                return adapter.execute(host, adapter.traced(script), source.encode(), 60)

            for constructor, code, column in [
                ("flat_map(id, 1..)", "Type", 10),
                ("transform(id, 1..)", "Pattern", 10),
                ("map(id, flat_map(id, 1..))", "Type", 18),
            ]:
                doc = execute(f"let xs = {constructor}\nfirst(xs)")
                self.assertEqual(doc["code"], code)
                self.assertEqual(doc["location"], {"line": 1, "column": column})

            callback = execute("let f = |x| 1 / x\nlet xs = map(f, seq([0]))\nfirst(xs)")
            self.assertEqual(callback["stack"], [
                {"function": "f", "line": 1, "column": 15},
                {"function": "<top-level>", "line": 3, "column": 1},
            ])
            # A break unwinds the producer even when a later operation fails.
            later = execute("let f = |x| { break x }\nlet xs = map(f, 1..)\n"
                            "breakable(|| first(xs))\n1 / 0")
            self.assertEqual(later["location"], {"line": 4, "column": 3})
            identity = execute("let xs = map(id, 1..)\n"
                               "[id(xs) == xs, first([xs]) == xs, values(xs) == xs]")
            self.assertEqual(identity["value"], "[true, true, true]")

    def test_uncaught_break_keeps_its_frames(self):
        self.library.write_text("let leave = |x| { break x }\nleave")
        self.entry.write_text(
            'let f = import "./math.santa"\n'
            "breakable(|| f(1))\nlet outer = |v| 1 + f(v)\n[2] |> map(outer)"
        )
        error = self.adapter()
        self.assertEqual(error["code"], "Control")
        self.assertEqual(error["location"], {"line": 1, "column": 19, "file": "math.santa"})
        self.assertEqual(error["stack"], [
            {"function": "leave", "line": 1, "column": 19, "file": "math.santa"},
            {"function": "outer", "line": 3, "column": 21},
            {"function": "<top-level>", "line": 4, "column": 5},
        ])

    def test_inline_source_ends_where_it_ends(self):
        result = subprocess.run([HERE / "run", "-e", "count(id, true"],
                                capture_output=True, text=True, timeout=60)
        self.assertIn("Syntax at 1:15", result.stdout + result.stderr)

    def test_escape_after_newline_and_unicode_scalar(self):
        self.entry.write_text('let x = "ab\r\n🙂\\q"')
        doc = self.adapter()
        self.assertEqual(doc["code"], "Syntax")
        self.assertEqual(doc["location"], {"line": 2, "column": 2})

    def test_syntax_points(self):
        for source, line, column in [
            ("1 + )", 1, 5),
            ("nil ?? let y = 3", 1, 8),
            ("let mut x = 1\nx\n= 5", 3, 1),
            ("1 `if` 2", 1, 4),
            ("[1] |> map |x| if x |> id { 1 }", 1, 21),
            ("f(.._)", 1, 5),
            ("size(..(_))", 1, 9),
            ("let [a, a, 1] = 2", 1, 9),
            ("let [x, 5] = 1", 1, 9),
            ("let [..a, ..b] = 1", 1, 11),
            ("let #{a: b, a: c} = 1", 1, 13),
            ("|x, x| x", 1, 5),
            ("match 1 { Number(n) { n } }", 1, 11),
            ('"ab', 1, 4),
            ('"ab\\', 1, 4),
            ('"a\\"', 1, 5),
            ('"a\\q', 1, 3),
            ('"x\ny', 2, 2),
            ('"\\\u0301"', 1, 2),
            ("{1, 2}", 1, 3),
            ("# [1]", 1, 1),
        ]:
            with self.subTest(source=source):
                self.entry.write_text(source)
                error = self.adapter()
                self.assertEqual(error["code"], "Syntax")
                self.assertEqual(error["location"], {"line": line, "column": column})

    def test_runtime_points(self):
        for source, code, column in [
            ("#[1, (|x| x)]", "Hash", 6),
            ("#{1: 2, id: 3}", "Hash", 9),
            ("(+)([1], 3)", "Type", 2),
            ("1 ` foo ` 2", "Name", 5),
            ("first(unfold(0, |_| [1]))", "Pattern", 7),
            ("first(unfold(0, || nil))", "Arity", 7),
        ]:
            with self.subTest(source=source):
                self.entry.write_text(source)
                error = self.adapter()
                self.assertEqual(error["code"], code)
                self.assertEqual(error["location"], {"line": 1, "column": column})

    def test_earliest_section_error(self):
        for source, column in [
            ("part_one: 1; test: { part_two: 1 }; part_one: 2", 22),
            ("test: { part_one: { x: 1 } }; part_two: 2", 9),
            ("part_one: 1; part_one: 2; test: { 1 }", 14),
            ("part_one: 1; test: { 1 }", 14),
            ("part_one: 3; test: ({part_one: 3})", 14),
            ("part_one: 3; @slow test: ({part_one: 3})", 14),
        ]:
            with self.subTest(source=source):
                self.entry.write_text(source)
                error = self.adapter("--runner")
                self.assertEqual(error["code"], "Section")
                self.assertEqual(error["location"], {"line": 1, "column": column})

    def test_imported_file(self):
        self.entry.write_text('let load = || import "./math.santa"\n[load()]')
        self.library.write_text("let zero = 0\n1 / zero")
        error = self.adapter()
        self.assertEqual(error["location"], {"line": 2, "column": 3, "file": "math.santa"})
        self.assertEqual(error["stack"], [
            {"function": "load", "line": 2, "column": 3, "file": "math.santa"},
            {"function": "<top-level>", "line": 2, "column": 2},
        ])
        self.library.write_text("1 +\n)")
        error = self.adapter()
        self.assertEqual(error["location"], {"line": 2, "column": 1, "file": "math.santa"})
        self.assertIn("math.santa:", self.failed(HERE / "run").stderr)
        self.assertIn("math.santa:", self.failed(HERE / "run", "--self").stderr)
        app = self.entry.with_name("app")
        app.mkdir()
        self.entry = app / "main.santa"
        self.entry.write_text('import "../math.santa"')
        self.assertEqual(self.adapter()["location"]["file"], "../math.santa")

    def test_guest_frames(self):
        self.library.write_text("let inner = |x| 1 / x\ninner")
        self.entry.write_text(
            'let f = import "./math.santa"\nlet outer = |v| 1 + f(v)\n1 + outer(0)'
        )
        error = self.adapter()
        self.assertEqual(error["code"], "ZeroDivision")
        self.assertEqual(error["message"], "Cannot divide by zero.")
        self.assertEqual(error["stack"], [
            {"function": "inner", "line": 1, "column": 19, "file": "math.santa"},
            {"function": "outer", "line": 2, "column": 21},
            {"function": "<top-level>", "line": 3, "column": 5},
        ])


if __name__ == "__main__":
    unittest.main()
