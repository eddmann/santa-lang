#!/usr/bin/env python3
"""Run independent santa-lang 2.0 fixtures against one executable or adapter."""

import argparse
import concurrent.futures
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
from collections import Counter
from contextlib import ExitStack
from pathlib import Path

import catalog
import cli_cases
import contracts
import grammar as syntax
import loopback
import runner_cases
import sequences
from protocol import PARTS, compare, decode, require

ROOT = Path(__file__).resolve().parent
SUITE_REVISION = "2.0.0"
LEVELS = {
    "core": {"core"},
    "runner": {"core", "runner"},
    "cli": {"core", "runner", "cli"},
}
ERRORS = {
    "Import",
    "Syntax",
    "Numeric",
    "Section",
    "Name",
    "Immutable",
    "Type",
    "Arity",
    "Pattern",
    "ZeroDivision",
    "Domain",
    "Empty",
    "Hash",
    "Regex",
    "Control",
    "Resource",
}


def check_expect(e):
    kinds = set(e) - {"console"}
    require(
        len(kinds) == 1
        and kinds <= {"value", "parts", "error", "tests", "version", "usage", "help"},
        "invalid expectation",
    )
    require(
        isinstance(e.get("console", []), list)
        and all(isinstance(s, str) for s in e.get("console", [])),
        "bad console",
    )
    k = next(iter(kinds))
    v = e[k]
    if k == "value":
        require(isinstance(v, str), "display must be a string")
    if k == "error":
        require(v in ERRORS, "unknown error")
    if k in {"version", "usage", "help"}:
        require(v is True, "invalid flag")
    if k == "parts":
        require(
            isinstance(v, dict)
            and v
            and set(v) <= PARTS
            and all(isinstance(x, str) for x in v.values()),
            "bad solution",
        )
    if k == "tests":
        require(isinstance(v, list), "bad tests")
        for t in v:
            require(
                set(t) <= PARTS | {"slow"} and isinstance(t["slow"], bool),
                "invalid test",
            )
            require(t["slow"] or set(t) & PARTS, "empty test")
            for p in set(t) & PARTS:
                x = t[p]
                require(
                    isinstance(x, list)
                    and len(x) == 3
                    and all(isinstance(s, str) for s in x[:2])
                    and type(x[2]) is bool,
                    "bad assertion",
                )


def check_case(c):
    require(
        set(c)
        <= {
            "id",
            "source",
            "expect",
            "profile",
            "files",
            "mode",
            "format",
            "flags",
            "argv",
            "isolated",
            "empty_token",
            "trace",
            "events",
            "frames",
            "allow_tail_elision",
            "sites",
            "core_only",
            "location",
            "static",
            "http",
            "mock_aoc",
            "invalid_utf8",
        },
        "unknown field",
    )
    require(re.fullmatch(r"[a-z]+\.[a-zA-Z0-9_?]+", c["id"]), "invalid id")
    require(
        isinstance(c["source"], str) and c.get("profile", "core") in LEVELS["cli"],
        "invalid source or profile",
    )
    require(
        c.get("mode", "file") in {"file", "inline", "stdin", "version"}
        and c.get("format", "json") in {"json", "jsonl", "text"},
        "invalid mode",
    )
    require(
        c.get("flags", []) in ([], ["-t"], ["-t", "-s"], ["-o", "bad"]), "invalid flags"
    )
    if "argv" in c:
        require(
            c.get("profile") == "cli"
            and "flags" not in c
            and type(c["argv"]) is list
            and ("{dashfile}" not in c["argv"] or c.get("isolated"))
            and all(isinstance(a, str) for a in c["argv"]),
            "invalid argv",
        )
    for name, body in c.get("files", {}).items():
        require(
            re.fullmatch(r"(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.[A-Za-z0-9_]+", name)
            and name != "case.santa",
            "invalid fixture name",
        )
        fixture_bytes(body)
    check_expect(c["expect"])
    for flag in ("static", "isolated", "invalid_utf8", "empty_token"):
        if flag in c:
            require(c[flag] is True, "invalid fixture option")
    if "http" in c:
        require(
            c["http"] in loopback.RESPONSES
            and "@origin@" in c["source"]
            and "mock_aoc" not in c,
            "invalid HTTP fixture",
        )
    if "mock_aoc" in c:
        require(
            c["mock_aoc"] in loopback.MOCK and c["profile"] == "cli",
            "invalid transport fixture",
        )
    if c.get("invalid_utf8"):
        require(
            c.get("mode") in ("file", "stdin") and c["expect"] == {"error": "Syntax"},
            "invalid decoding fixture",
        )
    if c.get("static"):
        require(c["expect"].get("error") == "Numeric", "unexpected static flag")
    if "trace" in c:
        require(
            "error" in c["expect"] and c.get("format") in ("jsonl", "text"),
            "unexpected partial trace",
        )
        trace = c["trace"]
        require(
            type(trace.get("active")) is bool and type(trace.get("finished")) is int,
            "invalid trace state",
        )
        units = trace.get("tests", trace.get("parts", []))
        require(0 <= trace["finished"] < len(units), "invalid completion count")
        if "tests" in trace:
            check_expect({"tests": trace["tests"][: trace["finished"]]})
            for row in trace["tests"][trace["finished"] :]:
                require(
                    type(row["slow"]) is bool
                    and all(row[p] is None for p in PARTS & row.keys()),
                    "unexpected pending assertion",
                )
        else:
            require(
                set(units) <= PARTS
                and all(
                    (
                        type(units[p]) is str
                        if i < trace["finished"]
                        else units[p] is None
                    )
                    for i, p in enumerate(sorted(units))
                ),
                "unexpected pending part",
            )
    if "events" in c:
        require(
            c.get("format") == "jsonl"
            and len(c["events"]) == len(c.get("trace", c["expect"])["console"])
            and all(type(i) is int and i >= 0 for i in c["events"]),
            "invalid event phases",
        )
    if "frames" in c:
        require(
            "error" in c["expect"]
            and all(isinstance(s, str) and s for s in c["frames"]),
            "invalid stack",
        )
    if "allow_tail_elision" in c:
        require(
            c["allow_tail_elision"] is True and len(c.get("frames", [])) == 2
            and c["frames"][-1] == "<top-level>" and "sites" in c,
            "tail elision requires one optional frame above top level",
        )
    if "sites" in c:
        require(
            len(c["sites"]) == len(c["frames"])
            and c["sites"][0] == c["location"]
            and all(
                valid_position(site, c) for site in c["sites"]
            ),
            "invalid stack sites",
        )
    if "core_only" in c:
        require(
            c["core_only"] is True
            and c.get("profile", "core") == "core"
            and c["expect"] == {"error": "Section"},
            "invalid Core entry point case",
        )
    if "location" in c:
        require(
            "error" in c["expect"]
            and valid_position(c["location"], c),
            "bad position",
        )


def valid_position(point, case):
    """Line, column and, in an imported file, its path."""
    line, column, *name = point
    return (
        all(type(n) is int and n >= 1 for n in (line, column))
        and (not name or len(name) == 1 and name[0] in case.get("files", {}))
    )


def fixture_bytes(body):
    if isinstance(body, str):
        return body.encode("utf-8")
    require(type(body) is dict and set(body) == {"hex"}, "invalid binary fixture")
    return bytes.fromhex(body["hex"])


def cases():
    paths = (
        path
        for area in ("core", "stdlib", "runner", "cli")
        for path in (ROOT / area).glob("*.jsonl")
    )
    for path in sorted(paths, key=lambda p: p.name):
        for number, line in enumerate(path.read_text(encoding="utf-8").split("\n"), 1):
            if not line:
                continue
            try:
                c = decode(line)
                require(c["id"].partition(".")[0] == path.stem, "wrong case prefix")
            except (KeyError, TypeError, ValueError) as exc:
                raise ValueError(f"{path.name}:{number} {exc}") from exc
            yield c


def unicode_cases():
    """Turn each UAX #29 boundary vector into a scalar-preserving split check."""
    path = ROOT / "unicode/GraphemeBreakTest-15.1.0.txt"
    number = 0

    def quote(s):
        # Santa has no JSON-style numeric escapes. Keep C0 controls literal.
        table = {"\n": r"\n", "\r": r"\r", '"': r"\"", "\\": r"\\"}
        return '"' + "".join(table.get(ch, ch) for ch in s) + '"'

    for line in path.read_text(encoding="utf-8").splitlines():
        data = line.partition("#")[0].strip()
        if not data:
            continue
        number += 1
        clusters = [
            "".join(chr(int(h, 16)) for h in field.split() if h != "×")
            for field in data.split("÷")[1:-1]
        ]
        s = "".join(clusters)
        values = ", ".join(map(quote, clusters))
        yield {
            "id": f"unicode.{number:04}",
            "source": f'split("", {quote(s)}) == [{values}]',
            "expect": {"value": "true"},
        }
    require(number == 1187, "Unicode boundary corpus changed")


def decision_ids():
    decisions = (ROOT.parent / "language/decisions.md").read_text(encoding="utf-8")
    entries = re.findall(r"^- \[x\] (\d+) .*? — (.+)$", decisions, re.MULTILINE)
    require(
        [n for n, _ in entries] == [f"{i:02}" for i in range(1, 44)],
        "decision list incomplete",
    )
    return {int(n): re.findall("`([^`]+)`", s) for n, s in entries}


GROUPS = ("language", "runtime", "library", "runner", "cli")


def group(case):
    profile = case.get("profile", "core")
    if profile != "core":
        return profile
    prefix = case["id"].partition(".")[0]
    if prefix in {
        "bounds",
        "idx",
        "lazy",
        "range",
        "streams",
        "sequence",
        "lengths",
        "demand",
        "traversal",
        "order",
        "unicode",
        "runtime",
    }:
        return "runtime"
    if prefix in {"library", "invalid", "types", "contracts", "predicates", "agg", "col", "text", "strings"}:
        return "library"
    return "language"


def validate():
    rows = [
        *cases(),
        *contracts.cases(),
        *sequences.positions(),
        *sequences.lengths(),
        *unicode_cases(),
        *runner_cases.cases(),
        *cli_cases.cases(),
    ]
    for c in rows:
        try:
            check_case(c)
        except (TypeError, KeyError, ValueError) as exc:
            raise ValueError(f"{c.get('id')}: {exc}") from exc
    by_id = {c["id"]: c for c in rows}
    require(len(by_id) == len(rows), "duplicate generated case id")
    repo = ROOT.parent
    spec = (repo / "language/specification.md").read_text(encoding="utf-8")
    grammar = spec.split("```ebnf\n")[1].split("```")[0]
    require(
        grammar == (repo / "language/grammar.ebnf").read_text(encoding="utf-8"),
        "grammar differs from §3",
    )
    symbols = re.sub(r'"[^"]*"', "", grammar)
    defined = re.findall(r"^(\w+)\s*=", symbols, re.MULTILINE)
    required = set(re.findall(r"[A-Za-z]+", symbols))
    require(
        len(defined) == len(set(defined))
        and required - set(defined)
        == {"Name", "Integer", "Decimal", "String", "Grave", "Sep"},
        "unresolved or duplicate grammar production",
    )
    names = re.findall(r"^#### `([a-z0-9_?]+)\(", spec, re.MULTILINE)
    require(len(names) == len(set(names)) == 84, "library inventory changed")
    require(set(names) == set(catalog.check(spec)), "library headings disagree")
    for prefix in ("invalid.", "library."):
        require(
            {k[len(prefix) :] for k in by_id if k.startswith(prefix)} == set(names),
            f"unexpected {prefix} coverage",
        )
    for name in names:
        negative = by_id["invalid." + name]
        require(
            name + "(" in negative["source"] and "error" in negative["expect"],
            f"missing negative test for {name}",
        )
        c = by_id["library." + name]
        require(
            name + "(" in c["source"] and "value" in c["expect"],
            f"missing positive test for {name}",
        )
    require(
        len([k for k in by_id if k.startswith("operator.")]) == 11, "operator coverage"
    )
    areas = (
        (repo / "language/decisions.md")
        .read_text(encoding="utf-8")
        .partition("## Language areas")[2]
    )
    refs = re.findall(r"`([a-z]+\.[a-z_?]+)`", areas)
    require(
        len(re.findall(r"^\| [^|]+\(§", areas, re.MULTILINE)) == 7
        and set(refs) <= by_id.keys(),
        "incomplete historical decision record or missing case",
    )
    audit_entries = re.findall(
        r"^- \*\*P([1-9]) (.+)$",
        (repo / "language/decisions.md").read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    require(
        [p for p, _ in audit_entries] == list("123456789"),
        "missing or repeated audit decision",
    )
    for p, entry in audit_entries:
        examples = re.findall(r"`(audit\.\w+)`", entry)
        require(examples and set(examples) <= by_id.keys(), f"P{p} missing audit cases")
    entries = decision_ids()
    ids = [k for group in entries.values() for k in group]
    require(
        len(ids) == len(set(ids)) == 76 and set(ids) <= by_id.keys(),
        "missing or repeated disputed case",
    )
    require(
        spec.split("## 10. Advent of Code runner", 1)[1].split("```santa\n")[1].split("```")[0]
        == by_id["fixture.calories"]["source"],
        "runner example has drifted",
    )
    return rows


def check_grammar(rows):
    grammar = syntax.Grammar(
        (ROOT.parent / "language/grammar.ebnf").read_text(encoding="utf-8")
    )
    grammar.check(
        (ROOT.parent / "stdlib/standard.santa").read_text(encoding="utf-8"),
        "stdlib/standard.santa",
    )
    for c in rows:
        if c["expect"].get("error") != "Syntax":
            grammar.check(c["source"], c["id"])


def invocation(c, command, path, source):
    mode = c.get("mode", "file")
    if "argv" in c:
        tokens = {
            "{file}": str(path),
            "{dashfile}": path.name,
            "{source}": source,
            "{missing}": str(path.parent / "absent.santa"),
            "{directory}": str(path.parent),
        }
        return command + [tokens.get(a, a) for a in c["argv"]]
    args = command + ["-o", c.get("format", "json")] + c.get("flags", [])
    return args + {"stdin": [], "inline": ["-e", source], "version": ["-v"]}.get(
        mode, [str(path)]
    )


def local_path(arg):
    # Interpreter arguments may include arbitrary scripts, not just paths.
    try:
        if Path(arg).is_file():
            return str(Path(arg).resolve())
    except OSError:
        pass
    return arg


def execute(c, opts):
    try:
        with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
            root = Path(folder).resolve()
            cwd = None
            command = opts.command
            if c.get("isolated"):
                cwd = root / "working"
                cwd.mkdir()
                # Keep command paths usable when testing relative stdin/inline reads.
                command = [local_path(a) for a in command]
            path = root / "case.santa"
            if "{dashfile}" in c.get("argv", []):
                require(
                    cwd is not None, "dash path needs an isolated working directory"
                )
                path = cwd / "-case.santa"
            mode = c.get("mode", "file")
            env = os.environ.copy()
            env.pop("SANTA_CONFORMANCE_LIBRARY", None)
            if getattr(opts, "library_mode", None) == "source":
                env["SANTA_CONFORMANCE_LIBRARY"] = str(
                    ROOT.parent / "stdlib/standard.santa"
                )
            env.pop("SANTA_CLI_SESSION_TOKEN", None)
            env.pop("SANTA_CONFORMANCE_AOC_ORIGIN", None)
            if c.get("empty_token"):
                env["SANTA_CLI_SESSION_TOKEN"] = ""
            probe = None
            stdout = subprocess.PIPE
            source = c["source"]
            if "http" in c or "mock_aoc" in c:
                if "mock_aoc" in c:
                    require(opts.mock_aoc, "requires an instrumented transport")
                probe = loopback.Probe(c, root)
                source = probe.prepare(stack, env)
                if probe.log:
                    stdout = stack.enter_context(probe.log.open("wb"))
            src = source.encode("utf-8")
            if c.get("invalid_utf8"):
                src += b"\xff"
            path.write_bytes(src)
            for name, body in c.get("files", {}).items():
                directory = cwd if cwd and mode in {"inline", "stdin"} else root
                (directory / name).parent.mkdir(parents=True, exist_ok=True)
                (directory / name).write_bytes(fixture_bytes(body))
            args = invocation(c, command, path, source)
            with subprocess.Popen(
                args,
                stdin=subprocess.PIPE,
                stdout=stdout,
                stderr=subprocess.PIPE,
                env=env,
                cwd=cwd,
                start_new_session=os.name == "posix",
            ) as proc:
                try:
                    out, err = proc.communicate(
                        src if mode == "stdin" else b"", timeout=opts.timeout
                    )
                except subprocess.TimeoutExpired:
                    if os.name == "posix":
                        os.killpg(proc.pid, signal.SIGKILL)
                    else:
                        proc.kill()
                    proc.communicate()
                    return "timeout"
                if probe:
                    if probe.log:
                        out = probe.log.read_bytes()
                    probe.verify(out, err)
                compare(
                    dict(c, source=source),
                    proc.returncode,
                    out.decode(),
                    err.decode(errors="replace"),
                )
    except (
        OSError,
        ValueError,
        KeyError,
        IndexError,
        AttributeError,
        TypeError,
        OverflowError,
        RecursionError,
    ) as exc:
        return f"{type(exc).__name__} {exc}"[:500]
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="lint the specification and fixtures without running an engine",
    )
    parser.add_argument("--profile", choices=LEVELS, default="cli")
    parser.add_argument(
        "--group", choices=GROUPS, help="select a test group within the profile"
    )
    parser.add_argument("--match", default=".", help="regular expression on case IDs")
    parser.add_argument("--timeout", type=float, default=10)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--report", type=Path)
    parser.add_argument(
        "--core-api",
        action="store_true",
        help="also exercise section rejection on a Core-only adapter",
    )
    parser.add_argument("--implementation-revision")
    parser.add_argument("--limits", help="implementation resource limits")
    parser.add_argument(
        "--library-mode",
        choices=("source", "optimized", "unspecified"),
        default="unspecified",
    )
    parser.add_argument(
        "--reviewed",
        action="append",
        default=[],
        help="record a manual check completed outside the harness",
    )
    parser.add_argument(
        "--mock-aoc",
        action="store_true",
        help="include HTTPS cases only with an isolated test transport (see host-coverage.md)",
    )
    parser.add_argument("command", nargs=argparse.REMAINDER)
    parser.add_argument(
        "--decision",
        type=int,
        choices=range(1, 44),
        metavar="1..43",
        help="restrict selection to one agreed decision",
    )
    parser.add_argument(
        "--dump",
        action="store_true",
        help="write selected cases as JSON Lines and exit",
    )
    opts = parser.parse_args()
    rows = validate()
    if opts.check:
        check_grammar(rows)
    if opts.core_api and opts.profile != "core":
        parser.error("--core-api requires --profile core and a section-free adapter")
    if opts.mock_aoc and opts.profile != "cli":
        parser.error("--mock-aoc requires --profile cli")
    core_extra = sum(c.get("core_only", False) for c in rows)
    unavailable = [
        c["id"]
        for c in rows
        if (opts.profile == "core" and not opts.core_api and c.get("core_only"))
        or (opts.profile == "cli" and not opts.mock_aoc and "mock_aoc" in c)
    ]
    if not opts.core_api:
        rows = [c for c in rows if not c.get("core_only")]
    extra = sum("mock_aoc" in c for c in rows)
    if not opts.mock_aoc:
        rows = [c for c in rows if "mock_aoc" not in c]
    if opts.check:
        print(
            f"{core_extra} section-free API cases validated (use --profile core --core-api)"
        )
        print(
            f"{extra} additional transport fixtures validated ({'included' if opts.mock_aoc else 'opt-in'})"
        )
        print(dict(Counter(c.get("profile", "core") for c in rows)))
        print(
            f"{len(rows)} fixtures, 84 functions (71 Santa + 13 services), 11 operators, 43 original decisions, 76 disputed cases, 9 audit decisions"
        )
        return 0
    if opts.command[:1] == ["--"]:
        opts.command = opts.command[1:]
    if (not opts.command and not opts.dump) or opts.timeout <= 0 or opts.jobs < 1:
        parser.error("provide a command, positive timeout and job count")
    allowed = decision_ids().get(opts.decision)
    selected = [
        c
        for c in rows
        if c.get("profile", "core") in LEVELS[opts.profile]
        and (opts.group is None or group(c) == opts.group)
        and re.search(opts.match, c["id"])
        and (allowed is None or c["id"] in allowed)
    ]
    if not selected:
        parser.error("no cases selected")
    if opts.dump:
        for c in selected:
            print(json.dumps(c))
        return 0
    with concurrent.futures.ThreadPoolExecutor(opts.jobs) as pool:
        results = dict(
            zip(
                (c["id"] for c in selected),
                pool.map(lambda c: execute(c, opts), selected),
            )
        )
    failed = {k: v for k, v in results.items() if v}
    for k, v in failed.items():
        print(f"FAIL {k}  {v}")
    print(
        f"{opts.profile}  {len(results) - len(failed)}/{len(results)} passed, {len(failed)} failed"
    )
    manual = [
        c["id"] for c in selected if c.get("format") == "text" and c["id"] not in failed
    ]
    if manual:
        print(f"{len(manual)} text outputs also require presentation review")
    if opts.report:
        opts.report.write_text(
            json.dumps(
                {
                    "edition": "2.0",
                    "revision": SUITE_REVISION,
                    "implementation_revision": opts.implementation_revision,
                    "limits": opts.limits,
                    "library_mode": opts.library_mode,
                    "core_api": opts.core_api,
                    "additional_review": manual,
                    "reviewed": opts.reviewed,
                    "inconclusive": [
                        key for key, val in results.items() if val == "timeout"
                    ],
                    "unavailable": unavailable,
                    "omitted": {
                        "core_api": core_extra
                        if opts.profile == "core" and not opts.core_api
                        else 0,
                        "transport": extra
                        if opts.profile == "cli" and not opts.mock_aoc
                        else 0,
                    },
                    "filtered": bool(opts.group or opts.decision or opts.match != "."),
                    "suite": SUITE_REVISION,
                    "group": opts.group,
                    "mock_aoc": opts.mock_aoc,
                    "command": opts.command,
                    "jobs": opts.jobs,
                    "profile": opts.profile,
                    "match": opts.match,
                    "decision": opts.decision,
                    "timeout": opts.timeout,
                    "results": results,
                },
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
