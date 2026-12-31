"""Independent wire examples, malformed responses, and local process probes."""

import json
import re
import sys
import unittest
from argparse import Namespace
from collections import Counter
from copy import deepcopy

import run


def replace(path, value):
    return {"op": "replace", "path": "/" + path, "value": value}


def add(path, value):
    return {"op": "add", "path": "/" + path, "value": value}


def event(message, ms=0):
    return add("console/-", {"message": message, "timestamp_ms": ms})


def encode(lines):
    return "".join(json.dumps(line) + "\n" for line in lines)


START = [replace("status", "running")]
FINISH = [replace("status", "complete")]
ERROR = {
    "message": "Cannot divide by zero.",
    "code": "ZeroDivision",
    "location": {"line": 1, "column": 3},
    "stack": [{"line": 1, "column": 3, "function": "<top-level>"}],
}
ABORT = [replace("status", "error"), add("error", ERROR)]
PENDING = {"value": None, "duration_ms": None, "status": "pending"}
SOLUTION = {
    "type": "solution",
    "status": "pending",
    "part_one": PENDING.copy(),
    "part_two": PENDING.copy(),
    "console": [],
}
ONE = [replace("part_one/status", "running")]
TWO = [replace("part_two/status", "running")]
DONE = [
    replace("part_one/status", "complete"),
    replace("part_one/value", "42"),
    replace("part_one/duration_ms", 1),
]
PARTIAL = [
    SOLUTION,
    START,
    ONE,
    [event("first")],
    DONE,
    TWO,
    [event("before", 1)],
    ABORT,
]
COUNTS = {"total": 1, "passed": 0, "failed": 0, "skipped": 0}
TEST = {"index": 1, "status": "pending", "slow": False, "part_one": None}
VERDICT = {"expected": "1", "actual": "1", "passed": True}
RECORDS = [
    {
        "type": "test",
        "status": "pending",
        "console": [],
        "summary": COUNTS,
        "success": None,
        "tests": [TEST],
    },
    START,
    [replace("tests/0/status", "running")],
    [
        replace("tests/0/part_one", VERDICT),
        replace("tests/0/status", "complete"),
        replace("summary/passed", 1),
    ],
    [replace("success", True), *FINISH],
]


class Host(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cases = {c["id"]: c for c in run.validate()}

    def check(self, key, lines, status=0):
        run.compare(self.cases[key], status, encode(lines))

    def reject(self, key, lines, status=0):
        with self.assertRaises((ValueError, KeyError, TypeError, IndexError)):
            self.check(key, lines, status)

    def invoke(self, key, script, *args, mock=False):
        return run.execute(
            self.cases[key],
            Namespace(
                # The negative checkpoint must still buffer when the parent
                # was started with PYTHONUNBUFFERED=1.
                command=[sys.executable, "-E", "-c", script, *args],
                mock_aoc=mock,
                timeout=5,
            ),
        )

    def test_matrices(self):
        rows = list(self.cases.values())
        self.assertEqual(
            Counter(
                c.get("profile", "core")
                for c in rows
                if "mock_aoc" not in c and not c.get("core_only")
            ),
            {"core": 5078, "runner": 476, "cli": 444},
        )
        self.assertEqual(len([c for c in rows if "mock_aoc" in c]), 11)
        for prefix, width in [
            ("registration.run_", 120),
            ("registration.test_", 120),
            ("assertions.", 32),
            ("sections.", 74),
            ("options.", 201),
        ]:
            selected = [c for c in rows if c["id"].startswith(prefix)]
            self.assertEqual(len(selected), width, prefix)
            if prefix.startswith("registration"):
                self.assertEqual(len({c["source"] for c in selected}), width)
        options = [tuple(c["argv"]) for c in rows if c["id"].startswith("options.")]
        self.assertEqual(len(set(options)), len(options))

    def test_stream_preserves_prior_results(self):
        key = "protocol.jsonl_partial"
        self.check(key, PARTIAL, 2)
        for patch in [
            [replace("part_one/value", "0")],
            [replace("part_two/value", "oops")],
            [replace("part_two/status", "pending")],
            [replace("part_two/status", "complete")],
            [replace("duration_ms", 3)],
            [add("error", ERROR)],
            [replace("status", "running")],
            [add("console/-", {"message": "extra", "timestamp_ms": 2})],
        ]:
            self.reject(key, [*PARTIAL[:-1], patch, ABORT], 2)
        self.reject(key, [*PARTIAL, FINISH], 2)
        self.reject(key, [SOLUTION, START, TWO, ABORT], 2)
        self.reject(key, [SOLUTION, START, ABORT], 2)
        self.reject(key, [SOLUTION, START, [event("first")], ONE, *PARTIAL[4:]], 2)
        self.reject(key, [SOLUTION, START, ONE, [event("first", 2)], *PARTIAL[4:]], 2)
        self.reject(key, PARTIAL, 3)

    def test_templates_and_completion(self):
        key = "host.streamtest"
        self.check(key, RECORDS)
        for field, value in [
            ("index", True),
            ("slow", 0),
            ("part_one", VERDICT),
            ("part_two", None),
            ("status", "running"),
        ]:
            bad = deepcopy(RECORDS)
            bad[0]["tests"][0][field] = value
            self.reject(key, bad)
        for patch in [
            [replace("tests/00/status", "running")],
            [replace("tests/0/status", "complete")],
            [
                replace("tests/0/status", "running"),
                replace("tests/0/part_one", VERDICT),
            ],
            [replace("tests/0/status", "running"), replace("summary/passed", 1)],
        ]:
            self.reject(key, [*RECORDS[:2], patch, *RECORDS[3:]])
        for count in (True, 0, 1.0, -1):
            self.reject(
                key,
                [
                    *RECORDS[:3],
                    [*RECORDS[3][:2], replace("summary/passed", count)],
                    RECORDS[-1],
                ],
            )
        self.reject(key, [*RECORDS[:3], RECORDS[3] + RECORDS[4]])
        self.reject(key, [*RECORDS[:3], RECORDS[3][:2], [RECORDS[3][2]], RECORDS[-1]])
        # Equivalent replacements of whole records are valid JSON Patch too.
        self.check(
            key,
            [
                *RECORDS[:2],
                [replace("tests/0", dict(TEST, status="running"))],
                [
                    replace("tests", [dict(TEST, status="complete", part_one=VERDICT)]),
                    replace("summary", dict(COUNTS, passed=1)),
                ],
                RECORDS[-1],
            ],
        )

    def test_skip(self):
        key = "options.file_jsonl_short_ot"
        initial = dict(
            RECORDS[0], tests=[{"index": 1, "status": "pending", "slow": True}]
        )
        skip = [replace("tests/0/status", "skipped"), replace("summary/skipped", 1)]
        self.check(key, [initial, START, skip, RECORDS[-1]])
        self.reject(key, [initial, START, RECORDS[2], skip, RECORDS[-1]])

    def test_error_after_mismatch(self):
        key = "protocol.jsonl_afterFailure"
        initial = dict(
            RECORDS[0],
            summary=dict(COUNTS, total=3),
            tests=[dict(TEST, index=i) for i in range(1, 4)],
        )
        fail = [
            replace("tests/0/part_one", dict(VERDICT, expected="9", passed=False)),
            replace("tests/0/status", "complete"),
            replace("summary/failed", 1),
        ]
        lines = [
            initial,
            START,
            RECORDS[2],
            fail,
            [replace("tests/1/status", "running")],
            ABORT,
        ]
        self.check(key, lines, 2)
        self.reject(key, lines, 3)
        self.reject(key, [*lines[:-1], [replace("summary/failed", 0)], ABORT], 2)
        self.reject(
            key, [*lines[:-1], [replace("tests/0/part_one", VERDICT)], ABORT], 2
        )

    def test_diagnostics(self):
        key = "protocol.jsonl_literal"
        error = dict(
            ERROR,
            type="error",
            code="Numeric",
            stack=[],
            location={"line": 1, "column": 1},
        )
        self.check(key, [error], 2)
        frame = {"line": 1, "column": 5, "function": "<lambda>"}
        self.reject(key, [dict(error, stack=[frame])], 2)
        self.reject("protocol.jsonl_numeric", [error], 2)
        key = "protocol.json_anonymous"
        stack = [dict(frame, column=13), dict(frame, function="<top-level>")]
        error = dict(
            ERROR, type="error", location={"line": 1, "column": 13}, stack=stack
        )
        self.check(key, [error], 2)
        for wrong in [
            dict(error, stack=stack[::-1]),
            dict(error, stack=[]),
            dict(error, location={"line": 1, "column": 12}),
            dict(error, message=""),
        ]:
            self.reject(key, [wrong], 2)

    def test_usage_and_text(self):
        usage = self.cases["usage.duplicateTest"]
        run.compare(usage, 1, "", "duplicate")
        with self.assertRaises(ValueError):
            run.compare(usage, 1, "duplicate", "")
        default = self.cases["text.default"]
        run.compare(default, 0, "alpha\nbeta\n74519\n")
        for out in ["beta\nalpha\n74519\n", "alpha beta\n74519\n", "alpha\nbeta\n"]:
            with self.assertRaises(ValueError):
                run.compare(default, 0, out)

    def test_text_information(self):
        for key, code, output in [
            ("text.mixed", 3, "x"),
            ("text.mixed", 3, "Test 1 failed\nTest 2 passed\nTest 3 skipped\n  expected 5, got 3\n"
                              "3 total 1 failed 1 passed 1 skipped\n"),
            ("text.passed", 0, "x"),
            ("options.h", 0, "x"),
            ("options.version_v_text", 0, "x"),
            ("text.default", 0, "alpha\nbeta\n1745198\n"),
            ("text.explicit", 0, "Part one 1314598\nPart two 1209828\n"),
            ("text.explicit", 0, "Part two 20982\nPart one 31459\n"),
            (
                "text.mixed",
                3,
                "1 pass\n2 skip\n3 fail\nexpected 5, got 3\nTotal 3 passed 2 failed 1 skipped 0\n",
            ),
            # Decoration must not hide a wrong label.
            ("text.mixed", 3, "✗ 1 fail (0ms)\n2 skip\n✓ 3 pass (0ms)\nexpected 5, got 3\n3 total 1 passed 1 failed 1 skipped\n"),
            ("text.failed", 3, "1 fail\nexpected 1, got 2\nTotal 0 passed 1 failed 0 skipped 1\n"),
            # A failure must show both values.
            ("text.failed", 3, "1 fail\nTotal 1 passed 0 failed 1 skipped 0\n"),
            ("text.failed", 3, "1 fail\nexpected 1\nTotal 1 passed 0 failed 1 skipped 0\n"),
            (
                "text.mixed",
                3,
                "1 pass\n2 skip\n3 fail\nexpected 5\nTotal 3 passed 1 failed 1 skipped 1\n",
            ),
            ("text.explicit", 0, "Part 2: 31459\nPart 1: 20982\n"),
            ("text.default", 0, "alpha\nalpha\nbeta\n74519\n"),
        ]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                run.compare(self.cases[key], code, output + "\n")
        run.compare(self.cases["text.explicit"], 0, "Part one 31459\nPart two 20982\n")
        for shown in ("  part one expected 5, got 3", "part one\n  expected 5\n  actual   3"):
            run.compare(
                self.cases["text.mixed"],
                3,
                f"1 pass\n2 skip\n3 fail\n{shown}\nTotal 3 passed 1 failed 1 skipped 1\n",
            )

    def test_elision_preserves_origin_and_retained_callers(self):
        case = self.cases["runtime.cannotcatch"]
        location = dict(line=1, column=14)
        top = dict(function="<top-level>", **location)
        error = dict(type="error", code="Empty", message="empty",
                     location=location, stack=[top])
        run.compare(case, 2, json.dumps(error))
        caller = dict(function="<top-level>", line=1, column=1)
        error["stack"] = [dict(function="<lambda>", **location), caller]
        run.compare(case, 2, json.dumps(error))
        caller["column"] = 2
        with self.assertRaises(ValueError):
            run.compare(case, 2, json.dumps(error))
        error.update(code="Type", stack=[top])
        top["column"] = location["column"] = 7
        with self.assertRaises(ValueError):
            run.compare(self.cases["invalid.int"], 2, json.dumps(error))

    def test_module_position(self):
        case = dict(source='import "./lib.santa"', expect={"error": "Syntax"},
                    files={"lib.santa": "let x = 1\nx +"})
        error = dict(type="error", code="Syntax", message="expected operand",
                     stack=[], location={"line": 2, "column": 4, "file": "lib.santa"})
        run.compare(case, 2, json.dumps(error))
        for wrong in [{"column": 5}, {"file": "other.santa"}]:
            with self.assertRaises(ValueError):
                run.compare(case, 2, json.dumps(
                    dict(error, location={**error["location"], **wrong})))
        del error["location"]["file"]
        with self.assertRaises(ValueError):
            run.compare(case, 2, json.dumps(error))

    def test_site_validation(self):
        error = {
            "type": "error",
            "code": "Syntax",
            "message": "bad",
            "stack": [],
            "location": {"line": 1, "column": 9},
        }
        self.check("protocol.json_static", [error], 2)
        for line, column in [(999, 999), (1, 999), (1, 0)]:
            self.reject(
                "protocol.json_static",
                [dict(error, location={"line": line, "column": column})],
                2,
            )
        stack = [
            {"function": f, "line": l, "column": c}
            for f, l, c in (("inner", 1, 19), ("outer", 2, 21), ("<top-level>", 3, 5))
        ]
        error.update(
            code="ZeroDivision", location={"line": 1, "column": 19}, stack=stack
        )
        self.check("protocol.json_frames", [error], 2)
        for column in (20, 999):
            stack[1]["column"] = column
            self.reject("protocol.json_frames", [error], 2)

    def test_published_interrupted_streams(self):
        text = (run.ROOT.parent / "language/specification.md").read_text(encoding="utf-8")
        samples = re.findall(
            r"~~~text\n(.*?)\n~~~\n\n~~~jsonl\n(.*?)~~~", text, re.DOTALL
        )
        self.assertEqual(len(samples), 2)
        for name, (source, stream) in zip(("skippedFailure", "partFailure"), samples):
            case = self.cases["protocol.jsonl_" + name]
            self.assertEqual(case["source"], source)
            run.compare(case, 2, stream)

    def test_patch_metadata(self):
        pending = {
            "type": "script",
            "status": "pending",
            "console": [],
            "value": None,
            "duration_ms": None,
            "a/b~": "",
            "backend_note": "",
        }
        done = [replace("value", "42"), replace("duration_ms", 0), *FINISH]
        for path in ("backend_note", "a~1b~0"):
            edit = replace(path, "optimized")
            self.check("runner.stream", [pending, START, [edit, *done]])
            self.reject("runner.stream", [pending, START, [edit, edit, *done]])
        for path in ("new", "a/b~", "type"):
            self.reject(
                "runner.stream", [pending, START, [replace(path, "script"), *done]]
            )

    def test_ordinary_redirects(self):
        client = """
import json,pathlib,sys,urllib.request,urllib.error
class Redirect(urllib.request.HTTPRedirectHandler):
    max_redirections=5
source=pathlib.Path(sys.argv[-1]).read_text()
url=source.split('"')[1]
try:
    with urllib.request.build_opener(Redirect).open(url) as response:
        value=json.dumps(response.read().decode())
except urllib.error.HTTPError:
    value="nil"
print(json.dumps(dict(type="script",status="complete",value=value,console=[],duration_ms=0)))
"""
        for case in ("http.redirectOK", "http.redirectLimit"):
            self.assertIsNone(self.invoke(case, client))

    def test_dash_path(self):
        script = """
import json,sys,pathlib
assert sys.argv[-2:]==["--","-case.santa"]
value=pathlib.Path(sys.argv[-1]).read_text()
print(json.dumps(dict(type="script",status="complete",value=value,console=[],duration_ms=0)))
"""
        self.assertIsNone(self.invoke("invocation.path", script))

    def test_isolation(self):
        script = """
import os,sys,pathlib
assert "SANTA_CLI_SESSION_TOKEN" not in os.environ
assert "SANTA_CONFORMANCE_AOC_ORIGIN" not in os.environ
assert sys.stdin.read()=='read("bad.txt")'
assert pathlib.Path("bad.txt").read_bytes()==b"a\\xffb"
print('{"type":"script","status":"complete","duration_ms":0,"value":"nil","console":[]}')
"""
        self.assertIsNone(self.invoke("files.stdin_invalid", script))

    def test_live_checkpoint(self):
        lines = [
            SOLUTION,
            START,
            ONE,
            DONE,
            TWO,
            [event("before")],
            [
                replace(
                    "part_two",
                    dict(PENDING, status="complete", value='"data"', duration_ms=3),
                )
            ],
            FINISH,
        ]
        script = """
import sys,pathlib,re,urllib.request
url=re.search('http://[^"]+',pathlib.Path(sys.argv[-1]).read_text())[0]
print(sys.argv[1],end="",flush=sys.argv[3]=="yes")
assert urllib.request.urlopen(url).read()==b"data"
print(sys.argv[2],end="")
"""
        args = [encode(lines[:6]), encode(lines[6:])]
        self.assertIsNone(self.invoke("http.flush", script, *args, "yes"))
        self.assertIn(
            "progress before HTTP response",
            self.invoke("http.flush", script, *args, "no"),
        )

    def test_transport(self):
        # This miniature client exercises only the transport oracle.
        for key in run.loopback.MOCK:
            with self.subTest(key=key):
                self.assertIsNone(
                    self.invoke("transport." + key, CLIENT, "ok", mock=True)
                )
        for key, bug, reason in [
            ("fetch", "noCookie", "missing session cookie"),
            ("redirect", "forward", "credential on unprotected"),
            ("sameOrigin", "follow", "followed authenticated redirect"),
            ("ordinary", "forward", "credential on unprotected"),
            ("fetch", "echo", "credential leaked"),
            ("fetch", "noCache", "wrong cache contents"),
        ]:
            with self.subTest(bug=bug):
                self.assertIn(
                    reason, self.invoke("transport." + key, CLIENT, bug, mock=True)
                )
        self.assertIn(
            "requires an instrumented transport",
            self.invoke("transport.fetch", CLIENT, "ok"),
        )


CLIENT = r"""
import sys,os,json,pathlib,urllib.request,urllib.error
bug=sys.argv[1]
path=pathlib.Path(sys.argv[-1])
source=path.read_text()
cache=path.parent/"aoc2020_day3.input"
url=os.environ["SANTA_CONFORMANCE_AOC_ORIGIN"]+"/2020/day/3/input"
token=os.environ["SANTA_CLI_SESSION_TOKEN"]
if bug=="echo": print(token,file=sys.stderr)
class Direct(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,*args):return None
def read():
    protected="aoc://" in source
    if protected and cache.is_file():
        try: return cache.read_bytes().decode()
        except UnicodeError: return None
    request=urllib.request.Request(url)
    if bug=="forward": request.add_header("Cookie","session="+token)
    elif protected and bug!="noCookie": request.add_unredirected_header("Cookie","session="+token)
    try:
        client=urllib.request.build_opener(Direct()) if protected and bug not in ("forward","follow") else urllib.request.build_opener()
        with client.open(request) as response:
            data=response.read()
            value=data.decode()
    except (UnicodeError,urllib.error.HTTPError): return None
    if protected and bug!="noCache":
        try: cache.write_bytes(data)
        except OSError: pass
    return value
value=[read(),read()] if source.startswith("[") else read()
print(json.dumps(dict(type="script",status="complete",value="nil" if value is None else json.dumps(value,ensure_ascii=False),duration_ms=0,console=[])))
"""
