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
from pathlib import Path

import catalog

ROOT = Path(__file__).resolve().parent
LEVELS = {
    "core": {"core"},
    "runner": {"core", "runner"},
    "cli": {"core", "runner", "cli"},
    "embedded": {"core"},
}
PARTS = {"part_one", "part_two"}
ERRORS = {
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
    "Unbounded",
    "Regex",
    "Control",
    "Unsupported",
    "Resource",
}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def unique(pairs):
    obj = dict(pairs)
    require(len(pairs) == len(obj), "duplicate JSON key")
    return obj


def bad_number(token):
    raise ValueError("invalid JSON number " + token)


def decode(data):
    return json.loads(data, object_pairs_hook=unique, parse_constant=bad_number)


def integer(n, minimum=0):
    return type(n) is int and n >= minimum


def check_expect(e):
    kinds = set(e) - {"console"}
    require(
        len(kinds) == 1
        and kinds <= {"value", "parts", "error", "tests", "version", "usage"},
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
    if k in {"version", "usage"}:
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


def cases():
    seen = set()
    for path in sorted((ROOT / "cases").glob("*.jsonl")):
        for number, line in enumerate(path.read_text(encoding="utf-8").split("\n"), 1):
            if not line:
                continue
            try:
                c = decode(line)
                require(
                    set(c)
                    <= {
                        "id",
                        "source",
                        "expect",
                        "profile",
                        "embedded",
                        "files",
                        "mode",
                        "format",
                        "flags",
                    },
                    "unknown field",
                )
                key = c["id"]
                require(
                    re.fullmatch(re.escape(path.stem) + r"\.[a-zA-Z0-9_?]+", key)
                    and key not in seen,
                    "invalid or duplicate case id",
                )
                seen.add(key)
                require(
                    isinstance(c["source"], str)
                    and c.get("profile", "core") in LEVELS["cli"],
                    "invalid source or profile",
                )
                require(
                    c.get("mode", "file") in {"file", "inline", "stdin", "version"}
                    and c.get("format", "json") in {"json", "jsonl"},
                    "invalid mode",
                )
                require(
                    c.get("flags", []) in ([], ["-t"], ["-t", "-s"], ["-o", "bad"]),
                    "invalid flags",
                )
                for name, body in c.get("files", {}).items():
                    require(
                        re.fullmatch(r"[A-Za-z0-9_-]+\.[A-Za-z0-9_]+", name)
                        and name != "case.santa"
                        and isinstance(body, str),
                        "invalid fixture file",
                    )
                check_expect(c["expect"])
                if "embedded" in c:
                    check_expect(c["embedded"])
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
            "embedded": {"value": "true" if clusters == list(s) else "false"},
        }
    require(number == 1187, "Unicode boundary corpus changed")


def decision_ids():
    decisions = (ROOT.parent / "spec/decisions.md").read_text(encoding="utf-8")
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
        "order",
        "unicode",
        "runtime",
    }:
        return "runtime"
    if prefix in {"library", "invalid", "agg", "col", "text", "strings"}:
        return "library"
    return "language"


def validate():
    rows = [*cases(), *unicode_cases()]
    by_id = {c["id"]: c for c in rows}
    require(len(by_id) == len(rows), "duplicate generated case id")
    repo = ROOT.parent
    spec = (repo / "docs/lang.txt").read_text(encoding="utf-8")
    grammar = spec.split("```ebnf\n")[1].split("```")[0]
    require(
        grammar == (repo / "spec/grammar.ebnf").read_text(encoding="utf-8"),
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
    require(len(names) == len(set(names)) == 73, "library inventory changed")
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
    rc_record = (
        (repo / "spec/decisions.md")
        .read_text(encoding="utf-8")
        .partition("## Release candidate 1")[2]
    )
    refs = re.findall(r"`([a-z]+\.[a-z_?]+)`", rc_record)
    require(
        len(re.findall(r"^\| [^|]+\(§", rc_record, re.MULTILINE)) == 8
        and set(refs) <= by_id.keys(),
        "incomplete RC1 decision record or missing case",
    )
    entries = decision_ids()
    ids = [k for group in entries.values() for k in group]
    require(
        len(ids) == len(set(ids)) == 76 and set(ids) <= by_id.keys(),
        "missing or repeated disputed case",
    )
    require(
        spec.split("```santa\n")[1].split("```")[0]
        == by_id["fixture.calories"]["source"],
        "runner example has drifted",
    )
    return rows


def equal(actual, want, label):
    require(
        type(actual) is type(want) and actual == want,
        f"{label} expected {want!r}, received {actual!r}",
    )


def position(x):
    require(integer(x["line"], 1) and integer(x["column"], 1), "invalid location")


def diagnostic(obj, code):
    equal(obj["code"], code, "error")
    require(isinstance(obj["message"], str) and obj["message"], "missing diagnostic")
    position(obj["location"])
    require(type(obj["stack"]) is list, "invalid stack")
    for frame in obj["stack"]:
        position(frame)
        require(isinstance(frame["function"], str), "missing function")
    if code in {"Syntax", "Section"}:
        equal(obj["stack"], [], "static error stack")


def patch_stream(out):
    """The CLI uses a deliberately narrow subset of RFC 6902."""
    require(out.endswith("\n"), "unterminated JSONL")
    first, *updates = out[:-1].split("\n")
    obj = decode(first)
    if not updates:
        require(
            obj.get("type") == "error" or "version" in obj, "missing stream updates"
        )
        return obj
    require(
        obj["status"] == "pending" and obj["console"] == [], "invalid initial state"
    )
    require(obj["type"] in {"script", "solution", "test"}, "invalid stream type")
    if obj["type"] == "script":
        require(obj["value"] is None and obj["duration_ms"] is None, "script template")
    for p in PARTS & obj.keys():
        require(
            obj[p]["status"] == "pending"
            and obj[p]["value"] is None
            and obj[p]["duration_ms"] is None,
            "part template",
        )
    if obj["type"] == "test":
        require(
            obj["success"] is None
            and all(t["status"] == "pending" for t in obj["tests"]),
            "test template",
        )
        equal(
            obj["summary"],
            {"total": len(obj["tests"]), "passed": 0, "failed": 0, "skipped": 0},
            "initial counts",
        )
        for record in obj["tests"]:
            require(
                all(record[p] is None for p in PARTS & record.keys()),
                "test template requires null assertions",
            )
    for line in updates:
        require(obj["status"] in ("pending", "running"), "patch after terminal status")
        ops = decode(line)
        require(isinstance(ops, list) and ops, "empty or invalid patch")
        for op in ops:
            path = op["path"]
            v = op["value"]
            if obj["status"] == "pending":
                require(
                    path == "/status" and v == "running", "expected running transition"
                )
            if op["op"] == "add":
                if path == "/console/-":
                    obj["console"].append(v)
                elif path == "/error" and "error" not in obj:
                    obj["error"] = v
                else:
                    raise ValueError("invalid add path")
                continue
            require(
                op["op"] == "replace" and path.startswith("/"),
                "invalid patch operation",
            )
            require(
                re.fullmatch(
                    r"/(status|value|duration_ms|success|summary/(passed|skipped|failed)|part_(one|two)/(status|value|duration_ms)|tests/[0-9]+/(status|part_one|part_two))",
                    path,
                ),
                "unexpected patch target",
            )
            *parents, key = path[1:].split("/")
            node = obj
            for field in parents:
                if type(node) is list:
                    require(re.fullmatch("0|[1-9][0-9]*", field), "invalid array index")
                    node = node[int(field)]
                else:
                    node = node[field]
            require(isinstance(node, dict) and key in node, "missing patch target")
            if key == "status":
                allowed = {
                    "pending": ["running", "skipped"],
                    "running": ["complete", "error"],
                }
                require(v in allowed.get(node[key], []), "invalid status transition")
            node[key] = v
    require(("error" in obj) == (obj["status"] == "error"), "stream error field")
    if obj["status"] == "error":
        return dict(obj["error"], type="error")
    return obj


def test_result(obj, tests):
    require(isinstance(obj["tests"], list), "tests must be an array")
    equal(len(obj["tests"]), len(tests), "test count")
    counts = {"total": len(tests), "passed": 0, "failed": 0, "skipped": 0}
    for i, (got, want) in enumerate(zip(obj["tests"], tests), 1):
        equal(got["index"], i, "index")
        equal(got["slow"], want["slow"], "slow")
        parts = PARTS & want.keys()
        equal(PARTS & got.keys(), parts, "assertion fields")
        equal(got["status"], "complete" if parts else "skipped", "test status")
        outcome = "passed" if parts else "skipped"
        for part in parts:
            for name, val in zip(("expected", "actual", "passed"), want[part]):
                equal(got[part][name], val, f"test {i} {part} {name}")
            if not want[part][2]:
                outcome = "failed"
        counts[outcome] += 1
    for name, val in counts.items():
        equal(obj["summary"][name], val, name)
    equal(obj["success"], not counts["failed"], "success")
    return 3 if counts["failed"] else 0


def result(obj, want):
    equal(obj["status"], "complete", "completion")
    equal(obj["value"], want, "value")
    require(integer(obj["duration_ms"]), "invalid duration")


def compare(c, profile, exit_code, out, err=""):
    want = c.get("embedded", c["expect"]) if profile == "embedded" else c["expect"]
    if "usage" in want:
        equal(exit_code, 1, "usage exit")
        require(err.strip(), "missing usage diagnostic")
        return
    if (
        c.get("format") == "jsonl"
        and "error" in want
        and want["error"] == "ZeroDivision"
    ):
        require(out.count("\n") > 1, "runtime errors must be streamed")
    obj = patch_stream(out) if c.get("format") == "jsonl" else decode(out)
    require(type(obj) is dict, "object required")
    if obj.get("type") == "error" and "error" not in want:
        raise ValueError(
            f"unexpected language error {obj.get('code', '(unclassified)')} {obj.get('message', '')}"
        )
    if (
        "error" in want
        and exit_code == 2
        and obj.get("type") == "error"
        and "code" not in obj
    ):
        raise ValueError("unclassified error, missing 2.0 code")
    if "version" in want:
        equal(set(obj), {"reindeer", "version"}, "version fields")
        require(all(isinstance(v, str) and v for v in obj.values()), "invalid version")
        equal(exit_code, 0, "version exit")
        return
    if "error" in want:
        equal(exit_code, 2, "error exit")
        equal(obj["type"], "error", "error type")
        diagnostic(obj, want["error"])
        return
    require("error" not in obj, "error on successful output")
    equal(obj["status"], "complete", "status")
    require(type(obj["console"]) is list, "invalid console")
    equal(
        [item["message"] for item in obj["console"]], want.get("console", []), "console"
    )
    timestamp = 0
    for item in obj["console"]:
        require(integer(item["timestamp_ms"], timestamp), "invalid timestamp")
        timestamp = item["timestamp_ms"]
    status = 0
    if "value" in want:
        equal(obj["type"], "script", "run type")
        result(obj, want["value"])
    elif "parts" in want:
        equal(obj["type"], "solution", "run type")
        equal(PARTS & obj.keys(), set(want["parts"]), "parts")
        for p, v in want["parts"].items():
            result(obj[p], v)
    else:
        equal(obj["type"], "test", "run type")
        status = test_result(obj, want["tests"])
    equal(exit_code, status, "exit")


def execute(c, opts):
    try:
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "case.santa"
            src = c["source"].encode("utf-8")
            path.write_bytes(src)
            for name, body in c.get("files", {}).items():
                (path.parent / name).write_bytes(body.encode("utf-8"))
            args = opts.command + ["-o", c.get("format", "json")] + c.get("flags", [])
            mode = c.get("mode", "file")
            args += {"stdin": [], "inline": ["-e", c["source"]], "version": ["-v"]}.get(
                mode, [str(path)]
            )
            env = os.environ.copy()
            env.pop("SANTA_CLI_SESSION_TOKEN", None)
            with subprocess.Popen(
                args,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=env,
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
                compare(
                    c,
                    opts.profile,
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
        print(
            f"{len(rows)} fixtures, 73 built-ins (64 Santa + 9 services), 11 operators, 43 decisions, 76 disputed cases"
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
            row = c.copy()
            embedded = row.pop("embedded", None)
            if opts.profile == "embedded" and embedded:
                row["expect"] = embedded
            print(json.dumps(row))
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
    if opts.report:
        opts.report.write_text(
            json.dumps(
                {
                    "edition": "2.0",
                    "revision": "rc1-revised.2",
                    "group": opts.group,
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
