"""Santa 2.0 §10. Derive expected results from the section inventory, never from an engine."""

from itertools import permutations, product

ONE, TWO = "part_one", "part_two"


def scenario(name, source, **expect):
    return {"id": name, "source": source, "profile": "runner", "expect": expect}


def test(name, source, slow=False, **expect):
    flags = ["-t", "-s"] if slow else ["-t"]
    return dict(scenario(name, source, **expect), flags=flags)


def validation():
    # Every invalid program has an earlier dynamic error. Static validation
    # must win even in run mode, with no active tests or with skipped tests.
    bad = {
        "unknown": "puzzle: 1",
        "unknownLocal": "part_one: 1; test: { result: 1; part_one: 1 }",
        "attribute": "part_one: 1; @fast test: { part_one: 1 }",
        "testExpression": "part_one: 1; test: true",
        "inputOnly": "test: { input: 1 }",
        "helpersOnly": "test: { let answer = 42 }",
        "skippedEmpty": "@slow test: {}",
        "testInTest": "part_one: 1; test: { test: { part_one: 1 }; part_one: 1 }",
        "lateMissing": "part_one: 1; test: { part_one: 1 }; @slow test: { part_two: 2 }",
        "bothMissing": "test: { part_one: 0; part_two: 1 }",
        "hidden": "if false { part_one: 1 }",
        "closure": "let never = || { input: 0 }",
        "skippedDuplicate": "part_two: 1; @slow test: { part_two: 1; part_two: 2 }",
    }
    for name in ("input", ONE, TWO):
        bad["duplicate_" + name] = f"{name}: 1; {name}: 2"
        bad["attribute_" + name] = f"@slow {name}: 1"
        bad["fixtureAttribute_" + name] = (
            f"part_one: 1; part_two: 2; test: {{ @slow {name}: 1"
            + ("; part_one: 1" if name == "input" else "")
            + " }"
        )
        extra = "; part_one: 0" if name == "input" else ""
        bad["fixtureDuplicate_" + name] = (
            f"part_one: 1; part_two: 2; test: {{ {name}: 1; {name}: 2{extra} }}"
        )
        for nested in ("input", ONE, TWO, "test"):
            value = "{ part_one: 1 }" if nested == "test" else "1"
            bad[f"{name}_nested_{nested}"] = f"{name}: {{ {nested}: {value} }}"
    for key, invalid in bad.items():
        for mode, make in (("run", scenario), ("test", test)):
            source = "1/0; " + invalid
            case = make(f"sections.{mode}_{key}", source, error="Section")
            if "_nested_" in key or key == "bothMissing":
                case["location"] = [1, source.index("{ ") + 3]
            elif key == "lateMissing":
                case["location"] = [1, source.index("part_two") + 1]
            yield case


def registration():
    # Each solution and its test are legal on either side of their dependencies.
    declarations = {
        "input": "input: seed + 1",
        "setup": "let seed = 6",
        "one": "part_one: input * 2",
        "two": "part_two: input + 3",
        "test": "test: { part_two: 7; input: seed - 2; part_one: 8 }",
    }
    for order in permutations(declarations):
        source = "\n".join(declarations[n] for n in order)
        key = "_".join(order)
        yield scenario("registration.run_" + key, source, parts={ONE: "14", TWO: "10"})
        yield test(
            "registration.test_" + key,
            source,
            tests=[
                {
                    "slow": False,
                    "part_one": ["8", "8", True],
                    "part_two": ["7", "7", True],
                }
            ],
        )


def assertions():
    # Absent, passing and failing expectations for each part. An unasserted
    # part deliberately throws. A two-part failure counts as one failed test.
    for a, b, slow, include in product(
        ("absent", "pass", "fail"),
        ("absent", "pass", "fail"),
        (False, True),
        (False, True),
    ):
        if a == b == "absent":
            continue
        parts = []
        expected = []
        record = {"slow": slow}
        for part, outcome, n in [(ONE, a, 2), (TWO, b, 3)]:
            expr = "1/0" if outcome == "absent" else f"input + {n}"
            parts.append(f"{part}: {expr}")
            if outcome != "absent":
                want = n + 10 if outcome == "pass" else -n
                expected.append(f"{part}: {want}")
                if include or not slow:
                    record[part] = [str(want), str(n + 10), outcome == "pass"]
        body = "; ".join(["input: 10", *reversed(expected)])
        decl = ("@slow " if slow else "") + "test: { " + body + " }"
        yield test(
            f"assertions.{a}_{b}_{int(slow)}_{int(include)}",
            "; ".join([*parts, decl]),
            include,
            tests=[record],
        )


def lifecycle():
    for name, source, result in [
        ("noBody", "input: 1/0", "nil"),
        ("last", "41; input: 1/0; 42", "42"),
        ("trailing", "42; input: 1/0", "42"),
        ("empty", "", "nil"),
    ]:
        yield scenario("lifecycle." + name, source, value=result)
    for name, source, code in [
        ("inputLocal", "input: { let hidden = 2; hidden }; part_one: hidden", "Name"),
        ("partLocal", "part_one: { let hidden = 2; hidden }; part_two: hidden", "Name"),
        ("lexical", "let f = || input; input: 3; part_one: f()", "Name"),
        ("immutable", "input: 3; part_one: { input = 4 }", "Immutable"),
        ("setupError", "input: 1/0; part_one: 2; absent", "Name"),
        ("inputError", "part_one: absent; input: 1/0", "ZeroDivision"),
        ("partOrder", "part_two: absent; part_one: 1/0", "ZeroDivision"),
        ("return", "part_one: { return 5 }", "Control"),
        ("break", "input: { break 5 }; part_one: 2", "Control"),
        ("precedence", "part_one: 1; part_one: 2; let x = ;", "Syntax"),
    ]:
        yield scenario("lifecycle." + name, source, error=code)
    for name, source, parts in [
        ("noInput", "let input = 4; part_two: input", {TWO: "4"}),
        (
            "shadow",
            "let input = 4; let f = || input; input: 8; part_one: [f(),input]",
            {ONE: "[4, 8]"},
        ),
        ("argument", "let f = |v| v+1; input: 8; part_one: f(input)", {ONE: "9"}),
        (
            "skipTest",
            "part_one: 42; test: { let x = 1/0; input: absent; part_one: 0 }",
            {ONE: "42"},
        ),
        ("nil", "input: nil; part_two: input", {TWO: "nil"}),
        (
            "inputMutation",
            "let mut n=0; input: { n=n+1; n }; part_two: [n,input]; part_one: { n=n+5; [n,input] }",
            {ONE: "[6, 1]", TWO: "[1, 1]"},
        ),
        (
            "sharedCells",
            "let mut n=0; let add=|| { n=n+1 }; let peek=|| n; input: [add,peek]; part_one: [input[0](),peek(),input[1]()]; part_two: [input[1](),add(),input[1]()]",
            {ONE: "[1, 1, 1]", TWO: "[0, 1, 1]"},
        ),
        (
            "inputClosure",
            "input: { let mut n=2; let f=|| { n=n+1 }; [f,f] }; part_one: [input[0]==input[1],input[0](),input[1]()]; part_two: input[1]()",
            {ONE: "[true, 3, 4]", TWO: "3"},
        ),
        (
            "lazyAlias",
            "let mut n=0; input: 1.. |> map(|i| { n=n+i; n }); part_one: [take(2,input),n]; part_two: [n,first(input),n]",
            {ONE: "[[1, 3], 3]", TWO: "[0, 1, 1]"},
        ),
        (
            "memo",
            "let mut n=0; let f=memoize(|x| { n=n+1; n }); input: f(1); part_one: [f(1),f(2),n]; part_two: [f(2),n,f(1)]",
            {ONE: "[1, 2, 2]", TWO: "[2, 2, 1]"},
        ),
        (
            "identity",
            "let s=seq([1]); input: [s,s]; part_one: input[0]==s; part_two: input[0]==input[1]",
            {ONE: "true", TWO: "true"},
        ),
    ]:
        yield scenario("lifecycle." + name, source, parts=parts)


def fixtures():
    for name, source, code in [
        (
            "testLeak",
            "part_one: helper; test: { let helper = 42; part_one: helper }",
            "Name",
        ),
        (
            "fixtureInputLeak",
            "part_one: 1; test: { input: { let a = 1; a }; part_one: a }",
            "Name",
        ),
        (
            "fixtureImmutable",
            "part_one: 2; test: { input: 1; part_one: { input = 2 } }",
            "Immutable",
        ),
        (
            "helperError",
            "part_one: 1/0; test: { let x=absent; input: 1/0; part_one: 1 }",
            "Name",
        ),
        ("partError", "part_one: 1/0; test: { part_one: 1 }", "ZeroDivision"),
        ("expectedError", "part_one: 1; test: { part_one: absent }", "Name"),
        (
            "inputError",
            "part_one: 1; test: { input: 1/0; part_one: absent }",
            "ZeroDivision",
        ),
        (
            "order",
            "part_two: absent; part_one: 1/0; test: { part_two: 1; part_one: 2 }",
            "ZeroDivision",
        ),
        (
            "overMismatch",
            "part_one: input; test: { input: 1; part_one: 0 }; test: { input: 1/0; part_one: 0 }",
            "ZeroDivision",
        ),
        (
            "abort",
            "part_one: 1; test: { part_one: absent }; test: { part_one: 1/0 }",
            "Name",
        ),
        (
            "noCarry",
            "part_one: input; test: { input: 1; part_one: 1 }; test: { part_one: 1 }",
            "Name",
        ),
        ("noRealInput", "input: 1; part_one: input; test: { part_one: 1 }", "Name"),
        ("break", "part_one: 1; test: { part_one: { break 1 } }", "Control"),
    ]:
        yield test("isolation." + name, source, error=code)
    yield test("isolation.empty", "1/0; input: absent; part_one: absent", tests=[])
    yield test(
        "isolation.skip",
        "1/0; part_one: absent; @slow test: { let x=absent; input: 1/0; part_one: x }",
        tests=[{"slow": True}],
    )
    yield test(
        "isolation.included",
        "part_one: input; @slow test: { input: 1/0; part_one: 2 }",
        True,
        error="ZeroDivision",
    )
    yield test(
        "isolation.shared",
        """let mut n = 0
let bump = || { n = n + 1 }
part_one: bump()
part_two: n
test: {
  bump()
  input: bump()
  part_one: bump()
  part_two: input
}
test: { part_one: 1; part_two: 0 }""",
        tests=[
            {"slow": False, "part_one": ["3", "3", True], "part_two": ["2", "2", True]},
            {"slow": False, "part_one": ["1", "1", True], "part_two": ["0", "0", True]},
        ],
    )
    yield test(
        "isolation.helpers",
        """let n = 10
part_one: n + input
test: { let n = 2; let f = || n; input: f(); part_one: 10 + input }
test: { input: 5; part_one: n + input }""",
        tests=[{"slow": False, "part_one": [v, v, True]} for v in ("12", "15")],
    )
    yield test(
        "isolation.orderAndCounts",
        """part_one: input
part_two: input * 2
test: { input: 1; part_one: 0; part_two: 4 }
@slow test: { input: 1/0; part_one: 3 }
test: { input: 3; part_two: 6 }
test: { input: 4; part_one: 4; part_two: 7 }""",
        tests=[
            {
                "slow": False,
                "part_one": ["0", "1", False],
                "part_two": ["4", "2", False],
            },
            {"slow": True},
            {"slow": False, "part_two": ["6", "6", True]},
            {
                "slow": False,
                "part_one": ["4", "4", True],
                "part_two": ["7", "8", False],
            },
        ],
    )
    for key, setup, action, value in [
        (
            "fixtureCells",
            "let mut n=0; let a=|| { n=n+1 }; let b=|| n",
            "[a(),b()]",
            "[1, 1]",
        ),
        (
            "fixtureMemo",
            "let mut n=0; let f=memoize(|x| { n=n+1 }); f(1)",
            "[f(1),f(2),n]",
            "[1, 2, 2]",
        ),
        (
            "fixtureLazy",
            "let mut n=0; let s=map(|i| { n=n+i },1..)",
            "[take(2,s),n]",
            "[[1, 3], 3]",
        ),
    ]:
        # All four copies must start identically. The constant second expectation
        # exposes a leak even when expected and actual share the same bug.
        yield test(
            "isolation." + key,
            f"{setup}; part_one: {action}; part_two: {action}; test: {{ part_one: {action}; part_two: {value} }}",
            tests=[
                {
                    "slow": False,
                    "part_one": [value, value, True],
                    "part_two": [value, value, True],
                }
            ],
        )
    yield test(
        "isolation.exportClosure",
        "part_one: input(); part_two: input(); test: { let mut n=4; input: || { n=n+1 }; part_one: input(); part_two: 5 }",
        tests=[
            {"slow": False, "part_one": ["5", "5", True], "part_two": ["5", "5", True]}
        ],
    )
    for key, expected, actual, passed in [
        ("set", "#[2, 1]", "#[1, 2]", True),
        ("dict", '#{"b": 2, "a": 1}', '#{"a": 1, "b": 2}', True),
        ("decimal", "1.0", "1", False),
        ("boolean", "true", "1", False),
        ("nested", "[1, nil]", "[1, nil]", True),
        ("nil", "nil", "nil", True),
        ("range", "1..3", "1..=2", False),
        ("function", "|| 1", "|| 1", False),
        ("stream", "seq([1])", "seq([1])", False),
    ]:
        display = {"|| 1": "<Function>", "seq([1])": "<LazySequence>"}
        yield test(
            "equality." + key,
            f"part_one: ({actual}); test: {{ part_one: ({expected}) }}",
            tests=[
                {
                    "slow": False,
                    "part_one": [
                        display.get(expected, expected),
                        display.get(actual, actual),
                        passed,
                    ],
                }
            ],
        )


def cases():
    yield from validation()
    yield from registration()
    yield from assertions()
    yield from lifecycle()
    yield from fixtures()
