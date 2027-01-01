"""Black-box Santa 2.0 §11 fixtures. argv is an argument vector, never a shell command."""

from itertools import permutations, product


def cli(key, source, expect, **options):
    return dict(id=key, profile="cli", source=source, expect=expect, **options)


def invocation():
    source = "part_one: input; @slow test: { input: 17; part_one: 17 }"
    # Vary spelling, option order, transport and reporting independently.
    for mode, fmt, long_form, slow in product(
        ("file", "stdin", "inline"), ("json", "jsonl"), (False, True), (False, True)
    ):
        eval_flag, test_flag, slow_flag, output = (
            ("--eval", "--test", "--slow", "--output")
            if long_form
            else ("-e", "-t", "-s", "-o")
        )
        options = {"o": [output, fmt], "t": [test_flag]}
        if slow:
            options["s"] = [slow_flag]
        if mode == "inline":
            options["e"] = [eval_flag, "{source}"]
        record = {"slow": True}
        if slow:
            record["part_one"] = ["17", "17", True]
        for order in permutations(options):
            args = [v for k in order for v in options[k]]
            if mode == "file":
                args.append("{file}")
            key = f"options.{mode}_{fmt}_{'long' if long_form else 'short'}_{''.join(order)}"
            yield cli(
                key, source, {"tests": [record]}, mode=mode, format=fmt, argv=args
            )
    for flag, fmt in product(("-v", "--version"), ("text", "json", "jsonl")):
        args = [flag] if fmt == "text" else ["--output", fmt, flag]
        yield cli(
            "options.version_" + flag.lstrip("-") + "_" + fmt,
            "",
            {"version": True},
            format=fmt,
            argv=args,
        )
        yield cli(
            "options.versionFirst_" + flag.lstrip("-") + "_" + fmt,
            "",
            {"version": True},
            format=fmt,
            argv=[flag, "-o", fmt],
        )
    for flag in ("-h", "--help"):
        yield cli(
            "options." + flag.lstrip("-"),
            "",
            {"help": True},
            format="text",
            argv=[flag],
        )
    for mode, argv in [
        ("inline", ["--eval", "{source}", "-o", "json"]),
        ("file", ["-o", "json", "{file}"]),
        ("stdin", ["--output", "json"]),
    ]:
        yield cli("options.empty_" + mode, "", {"value": "nil"}, mode=mode, argv=argv)
    for key, argv in {
        "helpVersion": ["--help", "-v"],
        "helpTest": ["-t", "--help"],
        "helpOutput": ["--help", "-o", "json"],
        "afterFile": ["{file}", "-t"],
        "noPath": ["--"],
        "missingStructured": ["-o", "jsonl", "{missing}"],
        "emptyEval": ["-e"],
        "emptyEvalLong": ["--eval"],
        "emptyOutput": ["-o"],
        "emptyOutputLong": ["--output"],
        "slow": ["-s", "{file}"],
        "slowLong": ["--slow"],
        "badOutput": ["--output", "yaml", "{file}"],
        "unknown": ["--no-such-santa-option"],
        "twoFiles": ["{file}", "{file}"],
        "fileAndEval": ["-e", "1", "{file}"],
        "missingFile": ["{missing}"],
        "directory": ["{directory}"],
        "duplicateOutput": ["-o", "json", "--output", "jsonl", "{file}"],
        "duplicateTest": ["--test", "-t", "{file}"],
        "duplicateSlow": ["-s", "-t", "--slow"],
        "duplicateEval": ["-e", "1", "--eval", "2"],
        "duplicateHelp": ["-h", "--help"],
        "duplicateVersion": ["--version", "-v"],
        "versionEval": ["-v", "-e", "1"],
        "versionTest": ["--version", "--test"],
        "versionFile": ["-v", "{file}"],
        "testAndMissing": ["--test", "{missing}"],
    }.items():
        yield cli("usage." + key, "1/0", {"usage": True}, argv=argv)
    yield cli(
        "invocation.path",
        "42",
        {"value": "42"},
        argv=["-o", "json", "--", "{dashfile}"],
        isolated=True,
    )
    yield cli(
        "invocation.dash",
        "-1",
        {"value": "-1"},
        argv=["-o", "json", "-e", "{source}"],
        mode="inline",
    )
    for key, src, expect, argv in [
        ("string", '"puzzle"', {"value": '"puzzle"'}, ["{file}"]),
        (
            "default",
            'puts("alpha"); puts("beta"); 74519',
            {"value": "74519", "console": ["alpha", "beta"]},
            ["{file}"],
        ),
        (
            "explicit",
            "part_two: 20982; part_one: 31459",
            {"parts": {"part_one": "31459", "part_two": "20982"}},
            ["-o", "text", "{file}"],
        ),
        (
            "failed",
            "part_one: 2; test: { part_one: 1 }",
            {"tests": [{"slow": False, "part_one": ["1", "2", False]}]},
            ["-t", "{file}"],
        ),
        (
            "passed",
            "part_two: 3; test: { part_two: 3 }",
            {"tests": [{"slow": False, "part_two": ["3", "3", True]}]},
            ["--test", "{file}"],
        ),
        (
            "mixed",
            "part_one: input; test: { input: 4; part_one: 4 }; @slow test: { part_one: 1 }; test: { input: 3; part_one: 5 }",
            {
                "tests": [
                    {"slow": False, "part_one": ["4", "4", True]},
                    {"slow": True},
                    {"slow": False, "part_one": ["5", "3", False]},
                ]
            },
            ["--test", "--output", "text", "{file}"],
        ),
        ("error", "1/0", {"error": "ZeroDivision"}, ["--eval", "{source}"]),
    ]:
        yield cli("text." + key, src, expect, format="text", argv=argv)
    yield cli(
        "text.partialError",
        'puts("before"); part_one: 42; part_two: { puts("during"); 1 / 0 }',
        {"error": "ZeroDivision"},
        format="text",
        trace={
            "parts": {"part_one": "42", "part_two": None},
            "finished": 1,
            "active": True,
            "console": ["before"],
        },
    )
    yield cli(
        "text.importError",
        'let #{half} = import "./lib/half.santa"; half(0)',
        {"error": "ZeroDivision"},
        format="text",
        files={"lib/half.santa": "let half = |x| 1 / x\n#{half}"},
        location=[1, 18, "lib/half.santa"],
    )


def files():
    for mode in ("file", "inline", "stdin"):
        for key, filename, content, value in [
            ("plain", "a.txt", "abc", '"abc"'),
            ("empty", "empty.txt", "", '""'),
            ("lines", "lines.txt", "🐧\r\nx\ry\n", '"🐧\\r\\nx\\ry\\n"'),
            ("absent", "absent.txt", None, "nil"),
            ("invalid", "bad.txt", {"hex": "61ff62"}, "nil"),
            ("cached", "aoc2022_day1.input", "8\n", '"8\\n"'),
        ]:
            path = "aoc://2022/01" if key == "cached" else filename
            yield cli(
                f"files.{mode}_{key}",
                f'read("{path}")',
                {"value": value},
                mode=mode,
                files={} if content is None else {filename: content},
                isolated=True,
            )
    for key, uri, filename, expected in [
        ("query", "2022/1?x=1", "aoc2022_day1.input", "nil"),
        ("fragment", "2022/1#x", "aoc2022_day1.input", "nil"),
        ("slash", "2022/1/", "aoc2022_day1.input", "nil"),
        ("signed", "2022/+1", "aoc2022_day1.input", "nil"),
        ("dayDigit", "2022/١", "aoc2022_day1.input", "nil"),
        ("padded", "2022/0001", "aoc2022_day1.input", '"hit"'),
        ("first", "2015/1", "aoc2015_day1.input", '"hit"'),
        ("last", "2024/25", "aoc2024_day25.input", '"hit"'),
        ("old", "2014/1", "aoc2014_day1.input", "nil"),
        ("zero", "2022/0", "aoc2022_day0.input", "nil"),
        ("late", "2022/26", "aoc2022_day26.input", "nil"),
        ("long", "02022/1", "aoc2022_day1.input", "nil"),
        ("short", "222/1", "aoc222_day1.input", "nil"),
        ("suffix", "2022/1/more", "aoc2022_day1.input", "nil"),
        ("letters", "2022/x", "aoc2022_dayx.input", "nil"),
        ("unicode", "２０２２/1", "aoc2022_day1.input", "nil"),
        ("miss", "2022/1", "decoy.txt", "nil"),
    ]:
        yield cli(
            "cache." + key,
            f'read("aoc://{uri}")',
            {"value": expected},
            files={filename: "hit"},
            isolated=True,
        )
    yield cli(
        "cache.emptyToken",
        'read("aoc://2018/4")',
        {"value": "nil"},
        empty_token=True,
        isolated=True,
    )
    for prefix in ("http", "aoc"):
        filename = prefix + ":local.txt"
        yield cli("files." + prefix + "Colon", f'read("{filename}")', {"value": '"local"'},
                  files={filename: "local"}, isolated=True)
    yield cli("files.invalidPath", 'read("http://[")', {"value": "nil"})
    yield cli("files.readType", "read(1)", {"error": "Type"})
    yield cli("files.readArity", 'read("a","b")', {"error": "Arity"})
    yield cli("files.readDirectory", 'read(".")', {"value": "nil"}, isolated=True)


def recursion():
    """§7.2 promises 1,024 nested calls, whatever library code lies between them."""
    for key, body, value in [
        ("direct", "1 + f(n - 1)", 1023),
        ("map", "1 + ([n - 1] |> map(f) |> sum)", 1023),
        ("fold", "fold(1, |a, x| a + f(x), [n - 1])", 1023),
        ("range", "fold(0, |a, x| a + if x == 0 { 1 + f(n - 1) } else { 0 }, 0..70)", 1023),
        ("breakable", "1 + breakable(|| 0 + f(n - 1))", 1023),
        ("update", '1 + update("k", |_| f(n - 1), #{})["k"]', 1023),
        ("find", "1 + find_map(|x| f(x), [n - 1])", 1023),
        ("sort", "1 + (sort(|a, b| { let x = f(n - 1); x - x - 1 }, [n - 1, 0]) |> size) - 2", 1),
        ("iterate", "1 + (iterate(f, n - 1) |> second)", 1023),
        ("zip", "1 + (zip(map(f, seq([n - 1])), 0..) |> first)[0]", 1023),
        ("chunk", "1 + (chunk(2, map(f, seq([n - 1]))) |> first)[0]", 1023),
        ("by", "1 + (by(1, map(f, seq([n - 1]))) |> first)", 1023),
        ("skip", "1 + (map(f, seq([0, n - 1])) |> skip(1) |> first)", 1023),
        ("take", "1 + sum(take(1, filter(number?, map(f, (n - 1)..=(n - 1)))))", 1023),
        ("spread", "1 + [..map(f, seq([n - 1]))][0]", 1023),
        ("pattern", "let [x, .._] = map(f, seq([n - 1])); 1 + x", 1023),
        ("composition", "1 + (f >> id >> id >> id >> id)(n - 1)", 1023),
        (
            "stages",
            "1 + ([n - 1] |> seq |> map(f) |> filter(number?) |> map(id) |> limit(1)"
            " |> by(1) |> scan(0, +) |> second)",
            1023,
        ),
        (
            "body",
            "".join(f"let v{i} = n * {i} + n % 3; " for i in range(200))
            + "1 + f(n - 1) + v199 - v199",
            1023,
        ),
    ]:
        yield cli(
            "recursion." + key,
            f"let f = |n| if n == 0 {{ 0 }} else {{ {body} }}; f(1023)",
            {"value": str(value)},
        )
    # Half of these 1,024 calls are the lambda and one is g.
    yield cli(
        "recursion.lambda",
        "let f = |n| if n == 0 { 0 } else"
        " { 1 + (0..1 |> map(|_| f(n - 1)) |> by(1) |> scan(0, +) |> second) }\n"
        "let g = |n| 0 + f(n); g(511)",
        {"value": "511"},
    )
    yield cli(
        "recursion.memo",
        "let f = memoize(|n| if n < 2 { n } else { f(n - 1) + f(n - 2) }); f(1023) % 1000007",
        {"value": str(fibonacci(1023) % 1000007)},
    )


    # Runaway recursion ends with a diagnostic while memory remains.
    yield cli(
        "recursion.runaway",
        "let f = |n| 1 + f(n + 1); f(0)",
        {"error": "Resource"},
    )
    yield cli(
        "recursion.deepValue",
        "let deep = || fold(nil, |t, x| [x, t], 0..10000); deep() == deep()",
        {"value": "true"},
    )


def large_programs():
    """Puzzle data pasted into a program is ordinary source, however long."""
    yield cli(
        "large.list",
        f"size([{', '.join(map(str, range(10000)))}])",
        {"value": "10000"},
    )
    yield cli(
        "large.groups",
        "size([" + ", ".join(f'[list("a{i}"), upper("b")]' for i in range(1500)) + "])",
        {"value": "1500"},
    )
    yield cli(
        "large.table",
        "let table = ["
        + ",\n".join(
            "[" + ", ".join(str(-(40 * row + n)) for n in range(1, 41)) + "]" for row in range(40)
        )
        + "]\n[size(table), table |> map(sum) |> sum]",
        {"value": "[40, -1280800]"},
    )
    # A puzzle state often holds the same grid as every other state.
    grid = "let grid = 1..=100 |> map(|y| 1..=100 |> map(_ + y) |> list) |> list\n"
    yield cli(
        "large.sharedEqual",
        grid + "let states = || 1..=2000 |> map(|i| [grid, i]) |> list\nstates() == states()",
        {"value": "true"},
    )
    yield cli(
        "large.sharedItems",
        grid + "let states = 1..=20000 |> map(|i| [i, grid]) |> list\n"
        "states |> rotate(1) |> filter(|[i, _]| i % 2 == 0) |> size",
        {"value": "10000"},
    )
    yield cli(
        "large.arms",
        "match 1999 { " + " ".join(f"{i} {{ {i} + 1 }}" for i in range(2000)) + " }",
        {"value": "2000"},
    )
    yield cli(
        "large.bindings",
        "\n".join(f"let v{i} = {i}" for i in range(3000)) + "\nv2999 + v0",
        {"value": "2999"},
    )


def fibonacci(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


def reports():
    for fmt in ("json", "jsonl"):

        def case(key, src, expect, fmt=fmt, **opts):
            if fmt == "jsonl":
                if key == "solution":
                    opts["events"] = [0, 0, 1, 2]
                if key == "testEvents":
                    opts["events"] = [1] * 7 + [3] * 2
                if key == "partial":
                    opts["events"] = [1, 2]
            return cli("protocol." + fmt + "_" + key, src, expect, format=fmt, **opts)

        yield case(
            "events",
            'puts(); puts(""); puts("α",1,nil,false,["x"]); puts("a\\nb"); puts("last")',
            {"value": "nil", "console": ["", 'α 1 nil false ["x"]', "a\nb", "last"]},
        )
        yield case(
            "script",
            'puts("setup"); input: 1/0; [1, 1.0, "1", nil]',
            {"value": '[1, 1.0, "1", nil]', "console": ["setup"]},
        )
        yield case(
            "solution",
            """part_two: { puts("two"); input + 2 }
input: { puts("input"); 1 }
part_one: { puts("one"); input + 1 }
puts("setup")
test: { puts("never"); part_one: 0 }""",
            {
                "parts": {"part_one": "2", "part_two": "3"},
                "console": ["setup", "input", "one", "two"],
            },
        )
        yield case("oneOnly", "part_one: nil", {"parts": {"part_one": "nil"}})
        yield case("twoOnly", 'part_two: "x"', {"parts": {"part_two": '"x"'}})
        yield case("empty", "1/0", {"tests": []}, flags=["-t"])
        yield case(
            "testEvents",
            """puts("setup")
input: puts("never")
part_two: { puts("two",input); input }
part_one: { puts("one",input); input }
test: {
  puts("helper")
  input: { puts("fixture"); 3 }
  part_two: { puts("expect two"); 4 }
  part_one: { puts("expect one"); 2 }
}
@slow test: { puts("skipped"); part_one: 1 }
test: { input: 5; part_two: 5 }""",
            {
                "tests": [
                    {
                        "slow": False,
                        "part_one": ["2", "3", False],
                        "part_two": ["4", "3", False],
                    },
                    {"slow": True},
                    {"slow": False, "part_two": ["5", "5", True]},
                ],
                "console": [
                    "setup",
                    "helper",
                    "fixture",
                    "expect one",
                    "one 3",
                    "expect two",
                    "two 3",
                    "setup",
                    "two 5",
                ],
            },
            flags=["-t"],
        )
        yield case(
            "skippedFailure",
            "part_one: 1\n@slow test: { part_one: 0 }\ntest: { part_one: 9 }\ntest: { part_one: 1/0 }",
            {"error": "ZeroDivision"},
            flags=["-t"],
            location=[4, 20],
            **(
                {
                    "trace": {
                        "tests": [
                            {"slow": True},
                            {"slow": False, "part_one": ["9", "1", False]},
                            {"slow": False, "part_one": None},
                        ],
                        "finished": 2,
                        "active": True,
                    }
                }
                if fmt == "jsonl"
                else {}
            ),
        )
        yield case(
            "partFailure",
            "part_one: 42\npart_two: 1/0",
            {"error": "ZeroDivision"},
            location=[2, 12],
            **(
                {
                    "trace": {
                        "parts": {"part_one": "42", "part_two": None},
                        "finished": 1,
                        "active": True,
                    }
                }
                if fmt == "jsonl"
                else {}
            ),
        )
        yield case(
            "afterFailure",
            "part_one: input; test: { input: 1; part_one: 9 }; test: { input: 2; part_one: 1/0 }; test: { part_one: missing }",
            {"error": "ZeroDivision"},
            flags=["-t"],
            **(
                {
                    "trace": {
                        "tests": [
                            {"slow": False, "part_one": ["9", "1", False]},
                            {"slow": False, "part_one": None},
                            {"slow": False, "part_one": None},
                        ],
                        "finished": 1,
                        "active": True,
                    }
                }
                if fmt == "jsonl"
                else {}
            ),
        )
        yield case(
            "partial",
            'part_two: { puts("before"); 1/0 }; part_one: { puts("first"); 42 }',
            {"error": "ZeroDivision"},
            **(
                {
                    "trace": {
                        "parts": {"part_one": "42", "part_two": None},
                        "finished": 1,
                        "active": True,
                        "console": ["first", "before"],
                    }
                }
                if fmt == "jsonl"
                else {}
            ),
        )
        yield case(
            "beforeParts",
            "input: absent; part_one: 1",
            {"error": "Name"},
            **(
                {"trace": {"parts": {"part_one": None}, "finished": 0, "active": False}}
                if fmt == "jsonl"
                else {}
            ),
        )
        yield case(
            "anonymous",
            "1 + (|x| 10 / x)(0)",
            {"error": "ZeroDivision"},
            location=[1, 13],
            frames=["<lambda>", "<top-level>"],
            sites=[[1, 13], [1, 5]],
        )
        yield case(
            "syntaxFirst", "part_one: 1; part_one: 2; let x = ;", {"error": "Syntax"}
        )
        yield case(
            "literalFirst",
            "part_one: 1; part_one: 2; " + "9" * 320 + ".0",
            {"error": "Numeric"},
            static=True,
        )
        yield case(
            "firstSection", "bad: 1\nalso_bad: 0", {"error": "Section"}, location=[1, 1]
        )
        yield case(
            "firstRuntime", "1/0; missing", {"error": "ZeroDivision"}, location=[1, 2]
        )
        yield case(
            "frames",
            "let inner = |x| 1 / x\nlet outer = |v| 1 + inner(v)\n1 + outer(0)",
            {"error": "ZeroDivision"},
            location=[1, 19],
            frames=["inner", "outer", "<top-level>"],
            sites=[[1, 19], [2, 21], [3, 5]],
        )
        yield case(
            "lazyCaller",
            "let make = |n| map(|x| 1 / x, n)\nlet a = make(0..)\n"
            "let force = || size(list(a))\nforce()",
            {"error": "ZeroDivision"},
            location=[1, 26],
            frames=["<lambda>", "force", "<top-level>"],
            sites=[[1, 26], [3, 21], [4, 1]],
        )
        yield case(
            "lazyContract",
            "let make = |n| flat_map(|x| 1, n)\nlet a = make(0..)\n"
            "let force = || size(list(a))\nforce()",
            {"error": "Type"},
            location=[1, 16],
        )
        yield case("librarySite", "\n  by(0,[])", {"error": "Domain"}, location=[2, 3])
        for key, src, code, location in [
            ("static", "let x = ;", "Syntax", [1, 9]),
            ("eof", "let x =", "Syntax", [1, 8]),
            (
                "deferred",
                "let xs = transform(|x| [], 1..)\nfirst(xs)",
                "Pattern",
                [1, 10],
            ),
            (
                "callback",
                "let xs = map(|x| 1/0,1..)\nfirst(xs)",
                "ZeroDivision",
                [1, 19],
            ),
            ("nestedTag", "let [Integer(x)] = [false]", "Type", [1, 6]),
            ("nestedShape", "let List([#{x}]) = [false]", "Pattern", [1, 11]),
            ("typedParameter", "let f = |[Integer(x)]| x\nf([false])", "Type", [1, 11]),
            ("typedLibrary", "let bad = map(0)\n  bad([])", "Type", [2, 3]),
            ("typedPipeline", "[] |> map(0)", "Type", [1, 4]),
            ("pipeline", "[] |> by(0)", "Domain", [1, 4]),
            ("partialSite", "let f=by(0)\nf([])", "Domain", [2, 1]),
            ("backtick", "0 " + chr(96) + "by" + chr(96) + " []", "Domain", [1, 3]),
            ("index", '[0]["a"]', "Type", [1, 4]),
            ("section", "part_one: 1; part_one: 2", "Section", [1, 14]),
            ("control", "break 8", "Control", [1, 1]),
            ("call", "1()", "Type", [1, 1]),
            ("unknown", "missing", "Name", [1, 1]),
            ("immutable", "let x = 1\nx = 2", "Immutable", [2, 1]),
            ("operator", "// test\r\n\t42 / 0", "ZeroDivision", [2, 5]),
            ("scalar", '"🐧"; 1 / 0', "ZeroDivision", [1, 8]),
            ("nested", "let f = |x| 10 / x\n1 + f(0)", "ZeroDivision", [1, 16]),
            ("numeric", "bit_shift_left(1,1024) + 1.0", "Numeric", [1, 24]),
            ("library", "count(|x| 1/0,1..)", "ZeroDivision", [1, 12]),
            ("literal", "9" * 320 + ".0", "Numeric", None),
        ]:
            opts = {"location": location} if location else {}
            if key == "nested":
                opts.update(frames=["f", "<top-level>"], sites=[[1, 16], [2, 5]])
            if key == "literal":
                opts["location"] = [1, 1]
                opts["static"] = True
            yield case(key, src, {"error": code}, **opts)


def cases():
    yield from invocation()
    yield from files()
    yield from recursion()
    yield from large_programs()
    yield from reports()
    yield from transport()
    for mode in ("file", "stdin"):
        for fmt in ("json", "jsonl"):
            yield cli(
                f"files.{mode}_{fmt}_decode",
                "1/0",
                {"error": "Syntax"},
                mode=mode,
                format=fmt,
                invalid_utf8=True,
                location=[1, 4],
            )
            yield cli(
                f"files.{mode}_{fmt}_bom",
                "\ufeff42",
                {"value": "42"},
                mode=mode,
                format=fmt,
            )


def transport():
    for key, value in [
        ("ok", '"☃\\r\\nx\\n"'),
        ("empty", '""'),
        ("redirectOK", '"data"'),
        ("redirectLimit", "nil"),
        ("created", '"data"'),
        ("invalid", "nil"),
        ("missing", "nil"),
        ("failure", "nil"),
        ("disconnect", "nil"),
    ]:
        yield cli("http." + key, f'read("@origin@/{key}")', {"value": value}, http=key)
    yield cli(
        "http.flush",
        'part_one: 42; part_two: { puts("before"); read("@origin@/flush") }',
        {"parts": {"part_one": "42", "part_two": '"data"'}, "console": ["before"]},
        http="flush",
        format="jsonl",
    )
    yield cli(
        "http.testFlush",
        'part_one: input; @slow test: { part_one: 0 }; test: { input: { puts("before"); read("@origin@/testFlush") }; part_one: "data" }',
        {
            "tests": [
                {"slow": True},
                {"slow": False, "part_one": ['"data"', '"data"', True]},
            ],
            "console": ["before"],
        },
        http="testFlush",
        format="jsonl",
        flags=["-t"],
    )
    # Only run with an explicitly instrumented HTTPS transport in a sandbox.
    for key, value in [
        ("fetch", '"☃\\r\\nx\\n"'),
        ("reuse", '["☃\\r\\nx\\n", "☃\\r\\nx\\n"]'),
        ("writeFailure", '"☃\\r\\nx\\n"'),
        ("invalid", "nil"),
        ("missing", "nil"),
        ("failure", "nil"),
        ("redirect", "nil"),
        ("sameOrigin", "nil"),
        ("corruptCache", "nil"),
        ("cached", '"cached"'),
        ("ordinary", '"☃\\r\\nx\\n"'),
    ]:
        source = 'read("aoc://2020/03")'
        if key == "reuse":
            source = "[" + source + ', read("aoc://2020/3")]'
        if key == "ordinary":
            source = 'read("https://adventofcode.com/2020/day/3/input")'
        yield cli(
            "transport." + key, source, {"value": value}, mock_aoc=key, isolated=True
        )
