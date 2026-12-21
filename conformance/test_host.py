"""Independent wire examples, malformed responses, and local process probes."""

import json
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
    "message": "division by zero",
    "code": "ZeroDivision",
    "location": {"line": 1, "column": 3},
    "stack": [],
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
                command=[sys.executable, "-c", script, *args], mock_aoc=mock, timeout=5
            ),
        )

    def test_matrices(self):
        rows = list(self.cases.values())
        self.assertEqual(
            Counter(c.get("profile", "core") for c in rows if "mock_aoc" not in c),
            {"core": 3568, "runner": 432, "cli": 353},
        )
        self.assertEqual(len([c for c in rows if "mock_aoc" in c]), 9)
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
        error = dict(ERROR, type="error", code="Numeric")
        self.check(key, [error], 2)
        frame = {"line": 1, "column": 5, "function": "<lambda>"}
        self.reject(key, [dict(error, stack=[frame])], 2)
        self.reject("protocol.jsonl_numeric", [error], 2)
        key = "protocol.json_anonymous"
        stack = [frame, dict(frame, function="<top-level>")]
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
def read():
    protected="aoc://" in source
    if protected and cache.is_file(): return cache.read_bytes().decode()
    request=urllib.request.Request(url)
    if bug=="forward": request.add_header("Cookie","session="+token)
    elif protected and bug!="noCookie": request.add_unredirected_header("Cookie","session="+token)
    try:
        with urllib.request.urlopen(request) as response:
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
