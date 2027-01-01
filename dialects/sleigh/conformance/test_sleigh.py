"""Native Sleigh syntax, bootstrap and cross-reader integration tests."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import sys

DIALECT = Path(__file__).resolve().parents[1]
INTERPRETER = DIALECT.parents[1] / "reference/interpreter"
sys.path.insert(0, str(INTERPRETER))

import adapter
import bundle

HERE = INTERPRETER
HOST = os.environ.get("SANTA", "santa")
RUN = HERE / "run"


class Sleigh(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        src = bundle.package("sleighapi") + """
let #{set_diagnostics, use_files} = interpreter_sleighapi
let #{interpret} = interpreter_sleighapi["connect"](nil)
"""
        cls.script = adapter.traced(adapter.driver(src, action="interpret(#{}, program)"))

    def guest(self, source):
        return adapter.execute(HOST, self.script, source.encode(), timeout=60)

    def test_reader_rejections(self):
        cases = [
            "(", ")", "[)", "#{]", "{x}", "()", "(let)", "(let x)",
            "(let mut x)", "(let 1 x)", "(let x 1 2)", "(let mut [x x] [])",
            "(let (Unknown x) 3)", "(let (Integer 1) 3)", "(let [..x ..y] [])",
            "(let #{..xs x} #{})", '(let #{x ["x" y]} #{})',
            "(let #{[7 x]} #{})", "(let #{} #[]", "(if 1)", "(if 1 2 3 4)",
            "(fn x x)", "(fn [x x] x)", "(fn [..x y] y)", "(fn [x [x]] x)",
            "(fn [(List x y)] x)", "(fn [..] 0)", "(fn [1] 1)", "(set! 1 2)",
            "(set! x)", "(set! x 1 2)", "(if-let [x] x)", "(if-let x x)",
            "(match)", "(match 1 [])", "(match 1 ())", "(match x (a :when))",
            "(match x ((Positive n) n))", "(match 1 ((..= 1) 0))",
            "(match 1 ((.. 0 2.5) 0))", "(match x ([a a] a))",
            "(call)", "(import x)", '(import "a" "b")', "(infix 1 2 3)",
            "(return)", "(break 1 2)", "(f (return 1))", "(f .._)", "[.._]",
            "(f .. xs)", "#{..xs}", "#{[1]}", "#{[1 2 3]}", "#{1}",
            "(+ 1)", "(/ 1 2 3)", "(! 1 2)", "(?? 1 2 3)", "(> 1 2 3)",
            "(..)", "(..= 1)", "(.. 1 2 3)", "(|> 1)", "(>> f)",
            "(@ xs)", "(input:)", "(part_one: 1 2)", "(@slow 1)",
            "1_", "1__2", "1.2.3", "_x", "abc??", "1e2", "0x10", ".1",
            '"bad\\q"', '"open', "1,2",
        ]
        for source in cases:
            with self.subTest(source=source):
                result = self.guest(source)
                self.assertEqual(result.get("code"), "Syntax", result)

    def test_embedded_macros(self):
        # The runtime package is also used from stdin and virtual file maps.
        # Its prelude may never depend on an ambient filesystem.
        import runpy
        package = runpy.run_path(str(DIALECT / "stdlib/embed.py"))
        self.assertEqual(package["TARGET"].read_text(), package["embedded"](),
                         "Run python3 dialects/sleigh/stdlib/embed.py")

    def test_reductions(self):
        cases = [
            # A left fold is observable even without effects.
            ('(+ "x" 1 2)', '"x12"'),
            ('(+ 10000000000000000.0 -10000000000000000.0 1.0)', '1.0'),
            ('(let f (+ _ _ _)) (f 10 12 20)', '42'),
            ('(let mut n 0) (let tick (fn [] (set! n (+ n 1)))) '
             '(let f (+ _ (tick) (tick))) [n (f 39) n]', '[0, 42, 2]'),
            ('[(|| false true (/ 1 0)) (&& true false (/ 1 0))]', '[true, false]'),
            ('(let mut v 1) (&& true (set! v 2) (set! v (+ v 1))) v', '3'),
            ('(let solve (|> _ (map (+ _ 1)) (filter (> _ 1)) sum)) (solve [0 41])', '42'),
            ('(let plus (>> + (* _ 2) (+ _ 2))) ((plus 10) 10)', '42'),
            # Neither runtime names nor caller macros can replace a grammar rule.
            ("(macro chain [.._] '0) (macro field [x] 'nil) "
             "(let fold false) (let x 42) [(+ 10 12 20) #{x} (chain) (field 1)]",
             '[42, #{"x": 42}, 0, nil]'),
            ('(let chain +) (let field (fn [x] x)) (field (chain 40 2))', '42'),
            # Generated identifiers must keep their original field spelling.
            ('(macro data [v] `(do (let x ,v) #{x})) (let x 0) (data 42)', '#{"x": 42}'),
            ('(macro read_x [d] `(do (let #{x} ,d) x)) '
             '(let x 1) [(read_x #{["x" 42]}) x]', '[42, 1]'),
            ('(macro m [v] `(match ,v (#{x ..xs} :when x [x xs]))) '
             '(m #{["x" 42] ["z" 7]})', '[42, #{"z": 7}]'),
            ('(let pick (fn [#{x}] x)) (pick #{["x" 42]})', '42'),
            ('(if-let [#{missing} #{}] [true missing] false)', '[true, nil]'),
            # Reductions also work within a transformer or its emitted form.
            ('(macro forty_two [] (syntax_literal (+ 10 12 20))) (forty_two)', '42'),
            ('(macro sum_all [..xs] `(+ ,@xs)) (sum_all 1 2 39)', '42'),
            ('(macro first [] (let x \'42) (let #{x} #{x}) x) (first)', '42'),
        ]
        for text, expected in cases:
            with self.subTest(text=text):
                result = self.guest(text)
                self.assertEqual(result.get("value"), expected, result)

    def test_standard_macro_names(self):
        source = ('(import_macros "./syntax.sleigh") (let x 42) '
                  '[(field x) #{(field x)} (at 42) (chain + 10 12 20)]')
        library = (DIALECT / "stdlib/syntax.sleigh").read_text()
        result = self.project(source, {"syntax.sleigh": library})
        self.assertEqual(result.get("value"), '[["x", 42], #{"x": 42}, 42, 42]', result)

    def test_implicit_expansion_budget(self):
        # The explicit call is the only user macro invocation in this file.
        source = "(macro ok [] 'true) " + "(+ 1 2 3) " * 1024 + "(ok)"
        result = self.guest(source)
        self.assertEqual(result.get("value"), "true", result)

    def test_syntax_identity(self):
        # Opening a non-handle must never execute a user function, including
        # one that would accept a two-argument internal query.
        for value in ['+', '(fn [x y] (/ 1 0))', '(fn [..args] (/ 1 0))',
                      '(memoize (fn [x y] (/ 1 0)))', '(+ 1 _)', '(>> + id)']:
            with self.subTest(value=value):
                result = self.guest(f"(macro bad [] (syntax_items {value})) (bad)")
                self.assertEqual(result.get("code"), "Syntax", result)
        result = self.guest("(macro m [x] (if (== x x) x '0)) (m 42)")
        self.assertEqual(result.get("value"), "42", result)

    def test_regions_and_patterns(self):
        cases = [
            ("(let fn (fn [x] x)) (call fn 42)", "42"),
            ("(let call (* _ 2)) (call call 21)", "42"),
            ("(let minus (call - 7)) [(minus 5) (- 7)]", "[2, -7]"),
            ("(let mut n 0) (let tick (fn [] (set! n (+ n 1)))) "
             "(let a (+ _ (tick))) (let b (call + _ (tick))) "
             "[n (a 10) (b 10) n]", "[1, 12, 11, 2]"),
            ("(let [x ..ys z] [1 2 3 4]) [x ys z]", "[1, [2, 3], 4]"),
            ('(let #{[x (Integer n)] ..d} #{["x" 3] ["y" 7]}) [n d]', '[3, #{"y": 7}]'),
            ("(match -2 ((..= 4 -2) :when true 12) (_ 0))", "12"),
            ("(match (.. 1) ([a b] 0) ([x ..xs] (take 2 xs)))", "[2, 3]"),
            ("(let x 5) [x ..(map (* _ 2) [3 4])]", "[5, 6, 8]"),
            ("(let f (fn [x ..xs] [x xs])) (f 1 ..[2 3])", "[1, [2, 3]]"),
            ("(if-let [x false] x 5)", "false"),
            ("(let true? (fn [x] x)) (true? 0)", "0"),
            ('\ufeff; comment\r\n(+ 1_000 -2.5)', '997.5'),
            ('(let piped (|> _ (map (+ _ 1)) sum)) (piped [1 2])', '5'),
        ]
        for source, want in cases:
            with self.subTest(source=source):
                doc = self.guest(source)
                self.assertEqual(doc.get("value"), want, doc)

    def test_macro_expansion(self):
        portable = (DIALECT / "conformance/macros.sleigh").read_text()
        cases = [
            ("(macro ok [] 'true) (let x 2) (&& false (let x 42)) [x (ok)]", "[2, true]"),
            ("(let mut x 2) (macro m [] 'x) (set! x 3) "
             "(&& false (let x 42)) [x (m)]", "[3, 3]"),
            ("(let mut x 2) (macro m [] 'x) (set! x 3) "
             "(&& true (let x 42)) [x (m)]", "[42, 3]"),
            ("(let mut x 2) (macro set_x [v] `(set! x ,v)) "
             "(let mut x 9) [(set_x 42) x]", "[42, 9]"),
            ("(let helper (fn [x y] (+ x y))) (macro add [n] `(infix 1 helper ,n)) "
             "(let helper (fn [_ _] 0)) (add 41)", "42"),
            ("(let n 42) (macro data [] '#{n}) (let n 0) (data)", '#{"n": 42}'),
            ("(let mut x 1) (macro m [] '(set! x 3)) "
             "(&& false (let x 42)) [(m) x]", "[3, 3]"),
            ("(let mut op +) (macro m [a b] `(infix ,a op ,b)) "
             "(let change (fn [] (set! op -) 2)) (let op *) "
             "[(m 40 (change)) (m 40 2)]", "[42, 38]"),
            (portable, "[false, 1, 7, nil, false, 3, 9, 3, 42]"),
            ("(macro ignore [_] (quote 42)) (ignore (/ 1 0))", "42"),
            ("(macro add [n] (quasiquote (+ 1 (unquote n)))) (add 41)", "42"),
            ("(macro pack [..xs] (quasiquote [(unquote_splicing xs)])) "
             "[(pack) (pack 1 2)]", "[[], [1, 2]]"),
            ("(macro inspect [x] (if (== (syntax_word x) \"ok\") 'true 'false)) "
             "[(inspect ok) (inspect other)]", "[true, false]"),
            ("(macro twice [x] `(* ,x 2)) (let f (twice _)) (f 21)", "42"),
            ("(macro def [[name arg] ..body] `(let ,name (fn [,arg] ,@body))) "
             "(def [inc x] (let n 1) (+ x n)) (inc 41)", "42"),
            ("(macro wrap [x] `(do (let x 1) (+ x ,x))) "
             "(let x 40) (wrap (wrap x))", "42"),
            ("(let helper (fn [x] (+ x 1))) (macro use [x] `(helper ,x)) "
             "(let helper (fn [_] 0)) (use 41)", "42"),
            ("(let help (fn [_] 42)) (macro use [] '(help 0)) "
             "(macro help [_] '0) [(use) (help 1) (call help 1)]", "[42, 0, 42]"),
            ("(macro make [e] `(do (let mut x 0) (set! x 1) [x ,e])) "
             "(let x 42) (make x)", "[1, 42]"),
            ("(macro lookup [e] `(match ,e ((List [a ..r]) :when a [a r]))) "
             "(lookup [1 2 3])", "[1, [2, 3]]"),
            ('(macro field [v] `(do (let #{a} #{["a" ,v]}) #{a})) '
             '(let a 10) (field a)', '#{"a": 10}'),
            ("(macro order [a b] (let mut xs [a b]) "
             "(let take_one (fn [] (let x (first xs)) (set! xs (rest xs)) x)) "
             "`[,(take_one) ,(take_one)]) (order 1 2)", "[1, 2]"),
            ("(macro nested [] (let form ``(,no_such_binding)) "
             "(if (== (syntax_word form) \"`\") '42 '0)) (nested)", "42"),
        ]
        for source, expected in cases:
            with self.subTest(source=source):
                doc = self.guest(source)
                self.assertEqual(doc.get("value"), expected, doc)

    def test_macro_errors(self):
        invalid = [
            "'", "'x", "`[1 2]", ",x", ",@xs", "(do (macro m [] '1))",
            "(macro m [] '1) (let () 1)",
            "(macro m [])", "(macro m [x x] '1)", "(macro m [[x] x] x)",
            "(macro m [..a b] '1)", "(macro m [] '1) (macro m [] '2)",
            "(macro m [] (quote x y))", "(macro m [] ,x)", "(macro m [] `,@x)",
            "(macro m [x] x) (m)", "(macro m [[x y]] x) (m [1])",
            "(macro m [[x]] x) (m (f))", "(macro m [] 42) (m)",
            "(macro m [] `[,42]) (m)", "(macro m [x] `[,@x]) (m [1])",
            "(macro m [] `[,@[1]]) (m)", "(macro m [] (syntax_items 'x)) (m)",
            "(macro m [] '(m)) (m)", "(macro m [] '1) (fn [x x] x)",
            "(macro m [] '(fn [x x] x)) (m)", "(macro m [] '(+ 1)) (m)",
            '(macro m [] (import "./bad.santa"))',
        ]
        missing = [
            "(macro m [] 'secret) (let secret 1) (m)",
            "(macro m [x] `(do (let secret 1) ,x)) (m secret)",
            "(let secret 42) (macro m [] secret) (m)",
            '(macro m [] (read "bad.input")) (m)',
            "(macro m [] (puts 1)) (m)", "(macro m [] input) (m)",
        ]
        immutable = ["(let x 1) (macro m [] '(set! x (/ 1 0))) (let mut x 2) (m)"]
        for code, cases in [("Syntax", invalid), ("Name", missing), ("Immutable", immutable)]:
            for source in cases:
                with self.subTest(source=source):
                    doc = self.guest(source)
                    self.assertEqual(doc.get("code"), code, doc)

    def test_codes_and_sites(self):
        for source, code, line, column in [
            ("(macro m [x] x)\n  (m)", "Syntax", 2, 3),
            ("(macro m [x] x)\n(m missing)", "Name", 2, 4),
            ("(macro m []\n  '(/ 1 0))\n(m)", "ZeroDivision", 2, 5),
            ("(+ 1 2\n   missing)", "Name", 2, 4),
            ('(+ 1 2 "3")', "Type", 1, 2),
            ("(/ 1 2 3)", "Syntax", 1, 2),
            ("(let #{a a} #{})", "Syntax", 1, 10),
            ("(+ 1\n   missing)", "Name", 2, 4),
            ('["🌟" z]', "Name", 1, 6),
            ('(let x 1)\n(set! x 3)', "Immutable", 2, 2),
            ("(let [x x] [])", "Syntax", 1, 9),
            ("(input: 1)", "Section", 1, 2),
            ("(let (Integer n) false)", "Type", 1, 6),
            ("(let [x] 1)", "Pattern", 1, 6),
            ("(call + _ 1 2)", "Arity", 1, 7),
            ("(/ 1 0)", "ZeroDivision", 1, 2),
        ]:
            with self.subTest(source=source):
                doc = self.guest(source)
                self.assertEqual(doc.get("code"), code, doc)
                self.assertEqual(doc["location"], {"line": line, "column": column})

    def project(self, source, files):
        script = adapter.with_files(self.script, "main.sleigh", files)
        return adapter.execute(HOST, script, source.encode(), timeout=60)

    def test_compiler_as_sleigh_modules(self):
        # Resolve the editable source graph, independently of generated modules.
        path = DIALECT / "examples/compiler/inspect.sleigh"
        output = subprocess.check_output([RUN, "--sleigh", path], text=True, timeout=180)
        self.assertEqual(output.splitlines(), [
            "Forms 2",
            'Expanded ["body", [["binary", "+", ["value", 21], ["value", 21]]]]',
            "Santa ((21) + (21))",
            "42",
        ])

    def test_evaluator_as_sleigh_modules(self):
        # The outer Sleigh interpreter loads the editable evaluator. The
        # guest closures it returns outlive their separate inner invocations.
        path = DIALECT / "examples/compiler/evaluate.sleigh"
        output = subprocess.check_output([RUN, "--sleigh", path], text=True, timeout=180)
        self.assertEqual(output.strip(), "[41, 1, 42, 2]")

    def test_evaluator_control_and_capture(self):
        cases = [
            # A prepared function and a general body share the original cell.
            ("""(let mut x 40)
                (let get (fn [] (+ x 1)))
                (let inc (fn [] (set! x (+ x 1)) (get)))
                (let x 0)
                [(get) (inc) (get) x]""", "[41, 42, 42, 0]"),
            # Both closures rely on their reserved cells and explicit returns.
            ("""(let even (fn [n] (if (== n 0) (return true)) (return (odd (- n 1)))))
                (let odd (fn [n] (if (== n 0) (return false)) (return (even (- n 1)))))
                (even 1000)""", "true"),
            # Collection traversal must propagate a break from a guest call.
            ("""(let stop (fn [] (break 42)))
                (breakable (fn [] [1 (stop) (/ 1 0)]))""", "42"),
            # An absent binding still evaluates its condition exactly once.
            ("""(let mut seen 0)
                (let tick (fn [] (set! seen (+ seen 1)) nil))
                (if-let [x (tick)] 0 seen)""", "1"),
        ]
        for source, expected in cases:
            with self.subTest(program=source):
                result = self.guest(source)
                self.assertEqual(result.get("value"), expected, result)

    def test_kernel_and_modules(self):
        for path, expected in [
            ("conformance/runtime.sleigh",
             "[[42, nil, [7, 9]], 0, [nil, nil, 7, 7], 2, 42, 3, [[], nil, 7], false, [1, nil]]"),
            ("examples/modules/main.sleigh", "[2, 4, 42, [3, 2, 1], 2]"),
            ("conformance/kernel.sleigh",
             "[42, 9, 1, 0, 30, 42, 42, 42, 41, false, true, 1, [true, nil], [false], 42, 42]"),
        ]:
            for flags in ([], ["--stdlib"]):
                with self.subTest(path=path, flags=flags):
                    output = subprocess.check_output([RUN, "--sleigh", *flags, DIALECT / path],
                                                     text=True, timeout=60)
                    self.assertEqual(output.strip(), expected)

    def test_syntax_construction(self):
        cases = [
            ("""(macro emit [..args] (syntax_form '[] args))
                (let x 40) (emit x (+ x 2))""", "[40, 42]"),
            ("""(macro data [] (syntax_form '#{} ['["x" 42]])) (data)""", '#{"x": 42}'),
            ("""(macro data [] (syntax_form '#[] ['1 '1])) (data)""", "#[1]"),
            ("""(macro plus [..xs] (syntax_form '() ['+ ..xs])) (plus 40 2)""", "42"),
            ("""(macro constants []
                  (syntax_form '[] (map syntax_literal [nil false -2 1.25 ")(x"])))
                (constants)""", '[nil, false, -2, 1.25, ")(x"]'),
            ("""(macro local [x]
                  (let n (syntax_identifier "x"))
                  `(do (let ,n 40) (+ ,n ,x)))
                (let x 2) (local x)""", "42"),
            ("""(macro line [] (syntax_literal (@ (syntax_location (syntax_site)) 1)))
                (line)""", "2"),
            ("""(macro rebuild [x] (syntax_form x (syntax_items x)))
                (let x 42) (rebuild [x])""", "[42]"),
        ]
        for source, expected in cases:
            with self.subTest(source=source):
                result = self.guest(source)
                self.assertEqual(result.get("value"), expected, result)
        for expr in ["(syntax_form 'x [])", "(syntax_form '[] [42])",
                     "(syntax_form '() nil)", "(syntax_literal [1])", "(syntax_location 7)",
                     '(syntax_identifier "x) (tick")', '(syntax_identifier "let")',
                     '(syntax_identifier "a??b")', '(syntax_identifier "_")',
                     '(syntax_error (syntax_site) 4)']:
            with self.subTest(expr=expr):
                result = self.guest(f"(macro bad [] {expr}) (bad)")
                self.assertEqual(result.get("code"), "Syntax", result)

    def test_macro_visibility(self):
        files = {
            "lib/common.sleigh": "(macro answer [] '42)",
            "lib/one.sleigh": '''(import_macros "./common.sleigh")
                (macro via_one [] '(answer))
                (macro hidden [] 'secret)
                (macro size_of [arg] `(size ,arg))
                (macro origin [] (syntax_literal (@ (syntax_location 'x) 0)))
                (macro caller [x] (syntax_literal (@ (syntax_location x) 0)))''',
            "two.sleigh": '''(import_macros "./lib/./common.sleigh")
                (macro via_two [] '(answer))
                (macro other [] '(via_one))''',
        }
        imports = '(import_macros "./lib/one.sleigh") (import_macros "./two.sleigh") '
        result = self.project(imports + """(let size (fn [_] 0))
            [(answer) (via_one) (via_two) (size_of [1 2]) (origin) (caller 2)]""", files)
        self.assertEqual(result.get("value"), '[42, 42, 42, 2, "lib/one.sleigh", "main.sleigh"]', result)
        for expr in ["(let secret 42) (hidden)", "(other)"]:
            result = self.project(imports + expr, files)
            self.assertEqual(result.get("code"), "Name", result)

    def test_linking(self):
        files = {"x.sleigh": '(import "./sub/y.sleigh")',
                 "sub/y.sleigh": '(import "../z.santa")', "z.santa": "40 + 2"}
        for source, expected in [
            ('(import "./x.sleigh")', "42"),
            ('(if false (import "./fail.sleigh") 42)', "42"),
            ("""(macro load [] '(import "./x.sleigh")) (load)""", "42"),
            ("""(macro ignore [_] '42) (ignore (import "./missing.sleigh"))""", "42"),
        ]:
            result = self.project(source, {**files, "fail.sleigh": "(/ 1 0)"})
            self.assertEqual(result.get("value"), expected, result)

    def test_link_errors(self):
        macros = '(import_macros "./a.sleigh")'
        run = '(import "./a.sleigh")'
        cases = [
            (macros, {}, "Import"),
            ('(import_macros "./a.santa")', {"a.santa": "1"}, "Import"),
            ('(import_macros name)', {}, "Syntax"),
            ('(do ' + macros + ')', {}, "Syntax"),
            ('42 ' + macros, {}, "Syntax"),
            (macros, {"a.sleigh": '(import_macros "./b.sleigh")',
                      "b.sleigh": macros}, "Import"),
            (macros, {"a.sleigh": "(let x 42)"}, "Syntax"),
            (macros, {"a.sleigh": "(macro m [] (import \"./b.sleigh\"))"}, "Syntax"),
            (macros + ' (import_macros "./b.sleigh")',
             {"a.sleigh": "(macro x [] '1)", "b.sleigh": "(macro x [] '2)"}, "Syntax"),
            (macros + " (macro x [] '2)", {"a.sleigh": "(macro x [] '1)"}, "Syntax"),
            (run, {"a.sleigh": '(import "./main.sleigh")'}, "Import"),
            (run, {"a.sleigh": '(import "./b.sleigh")', "b.sleigh": run}, "Import"),
            ('(if false ' + run + ' 42)', {}, "Import"),
            ('(import "a.sleigh")', {"a.sleigh": "42"}, "Import"),
            ('(import "./a.santa")', {"a.santa": 'import "./b.sleigh"', "b.sleigh": "42"}, "Import"),
            (run, {"a.sleigh": "(part_one: 42)"}, "Section"),
        ]
        for source, files, code in cases:
            with self.subTest(source=source, files=files):
                result = self.project(source, files)
                self.assertEqual(result.get("code"), code, result)
        self.assertEqual(self.guest(macros).get("code"), "Import")

    def test_library_surface_and_arity(self):
        catalog = json.loads((DIALECT.parents[1] / "stdlib/catalog.json").read_text())
        services, fast, source = json.loads(subprocess.check_output(
            [HOST, DIALECT / "conformance/arity.santa"], timeout=60))
        self.assertCountEqual(services, [name for name, entry in catalog.items()
                                         if entry["implementation"] == "service"])
        expected = [[name, entry["arity"]["min"],
                     entry["arity"]["max"] if entry["arity"]["max"] is not None else -1]
                    for name, entry in catalog.items()]
        self.assertCountEqual(fast, expected)
        self.assertCountEqual(source, expected)

    def test_library(self):
        source = (HERE.parents[1] / "stdlib/standard.santa").read_bytes()
        translated = adapter.execute(HOST, bundle.package("sleighprint") +
            '\ninterpreter_sleighprint["translate"](read("/dev/stdin"))', source, 60)
        tree = adapter.execute(HOST, bundle.package("sleigh") +
            '\ninterpreter_sleigh["sleigh_tree"](false,read("/dev/stdin"))',
            json.loads(translated["value"]).encode(), 60)
        original = adapter.execute(HOST, bundle.package("parser") +
            '\ninterpreter_parser["parse"](read("/dev/stdin"))', source, 60)
        self.assertEqual(tree["value"], original["value"])
        # The hand-written copy can omit a single-expression lambda block.
        # Compare the whole pre-lifting body, including names, operands and tags.
        script = bundle.package("sleighprint") + r"""
let #{read_santa, read_sleigh} = interpreter_sleighprint
let normalize = |node| match node {
  ["lambda", params, ["body", [x]]] { ["lambda", params, normalize(x)] }
  ["returnable", ["body", [x]]] { ["returnable", normalize(x)] }
  List(xs) { map(normalize, xs) }
  _ { node }
}
let [a, b] = split("\b", read("/dev/stdin"))
let xs = read_santa(a)
let ys = read_sleigh(b)
[size(ys[1]), normalize(xs) == normalize(ys)]
"""
        pair = source + b"\b" + (DIALECT / "stdlib/standard.sleigh").read_bytes()
        self.assertEqual(adapter.execute(HOST, script, pair, 60)["value"], "[72, true]")

    def test_round_trip(self):
        programs = [
            'let macro = |x| x; macro(42)',
            'let x = 2; if x { 1 } else if true { 2 }',
            'let f = |x| if x { 1 } else { if false { 2 } else { 3 } }',
            'let x = #{[1, 2]: [3, 4]}; [..x]',
            'let f = _ |> filter(_ != nil) |> map(_ + 1); f([1])',
            'let a = -(2); let b = (-)(_, 2); [-"a", -true, -nil]',
            'let fn = |x| x; fn(1); let call = fn; call(2)',
            'let import_macros = |x| x; import_macros(42)',
            'let x = 8; x `includes?` 3',
            'test: { input: "a"; part_one: 1 }; part_one: 1',
            'let mut y = 1; let f = || { y = 2 }; f()',
        ]
        for program in programs:
            with self.subTest(source=program):
                self.assertEqual(subprocess.check_output(
                    [HOST, DIALECT / "conformance/compare.santa"],
                    input=program, text=True, timeout=60).strip(), "true")

    def test_portable_without_interpreter(self):
        # Installing a desktop dialect needs neither the hosted evaluator
        # nor its Python adapter, even when the project imports Santa.
        root = DIALECT.parents[1]
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            for name in ("shared/santa", "dialects/sleigh/src", "dialects/sleigh/stdlib"):
                shutil.copytree(root / name, folder / name)
            for name in ("santa", "implementations/engines.json", "dialects/sleigh/standalone.py"):
                target = folder / name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(root / name, target)
            engines = json.loads((folder / "implementations/engines.json").read_text())
            target = folder / "implementations/dancer" / engines["dancer"]["binary"]
            target.parent.mkdir(parents=True)
            target.symlink_to(Path(shutil.which(HOST)).resolve())
            (folder / "value.santa").write_text("6")
            entry = folder / "main.sleigh"
            entry.write_text('(* (import "./value.santa") 7)')
            env = dict(os.environ, SANTA_ENGINE_ROOT=temp, SANTA_IMPL="dancer")
            env.pop("SLEIGH_HOST", None)
            self.assertEqual(subprocess.check_output(
                [folder / "santa", entry], env=env, timeout=60), b"42\n")
            driver = folder / "standalone.santa"
            driver.write_bytes(subprocess.check_output(
                [sys.executable, folder / "dialects/sleigh/standalone.py"], timeout=60))
            self.assertEqual(subprocess.check_output(
                [HOST, driver], input=b"(* 6 7)", timeout=60), b"42\n")

    def test_files_and_snapshots(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / "state.santa").write_text('let mut x = 0; || { x = x + 1 }')
            (folder / "state.sleigh").write_text('(import "./state.santa")')
            entry = folder / "two.sleigh"
            entry.write_text('(let next (import "./state.sleigh"))\n'
                             '(input: (read "numbers.input"))\n'
                             '(part_one: (+ (next) (int input)))\n'
                             '(part_two: ((import "././state.santa")))')
            fixture = folder / "numbers.input"
            fixture.write_text("41")
            result = subprocess.check_output([RUN, "--sleigh", "--stdlib", "--input",
                                              fixture, "--runner", entry], text=True, timeout=60)
            self.assertEqual(result.splitlines(), ["part_one 42", "part_two 1"])

    def test_library_diagnostics(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            entry = folder / "main.sleigh"
            library = folder / "bad.sleigh"
            entry.write_text('(import_macros "./bad.sleigh")\n(nope 7)')
            for operand, expected in [('x', '2:7'), ("'a", 'bad.sleigh:1:32'),
                                      ('(syntax_site)', '2:1')]:
                library.write_text(f'(macro nope [x] (syntax_error {operand} "Rejected."))')
                for mode in ([], ["--emit-santa"]):
                    result = subprocess.run([RUN, *mode, entry], capture_output=True,
                                            text=True, timeout=60)
                    self.assertEqual(result.returncode, 2)
                    self.assertFalse(result.stdout)
                    self.assertEqual(result.stderr.strip(), f"Syntax at {expected}: Rejected.")
            library.write_text("(macro nope [x] '" + "9" * 350 + ".0)")
            result = subprocess.run([RUN, entry], capture_output=True, text=True, timeout=60)
            self.assertIn("Numeric at bad.sleigh:1:", result.stderr)

    def test_explicit_export(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / "project"
            shutil.copytree(DIALECT / "examples/modules", folder)
            for module in ("main.sleigh", "lib/count.sleigh"):
                path = folder / module
                source = subprocess.check_output([RUN, "--emit-santa", path], timeout=60)
                path.with_suffix(".sleigh.santa").write_bytes(source)
            result = subprocess.check_output([HOST, folder / "main.sleigh.santa"],
                                             text=True, timeout=60)
            self.assertEqual(result.strip(), "[2, 4, 42, [3, 2, 1], 2]")

    def test_export(self):
        program = 'let f = |n| if n { 2 } else if false { 0 } else { 42 }; f(0)'
        sleigh = subprocess.check_output([RUN, "--translate", "-e", program], timeout=60)
        self.assertEqual(subprocess.check_output([RUN, "--sleigh"], input=sleigh, timeout=60), b"42\n")
        back = subprocess.check_output([RUN, "--emit-santa"], input=sleigh, timeout=60)
        self.assertEqual(subprocess.check_output([HOST], input=back, timeout=60), b"42\n")


if __name__ == "__main__":
    unittest.main()
