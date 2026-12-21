"""Type-strict CLI observations and incremental RFC 6902 validation for RC1."""

import json
import re

PARTS = {"part_one", "part_two"}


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
        require(
            isinstance(frame["function"], str) and frame["function"], "missing function"
        )


def static_error(case):
    return case.get("static", False) or case["expect"].get("error") in {
        "Syntax",
        "Section",
    }


def console(events, want):
    require(type(events) is list, "invalid console")
    equal([e["message"] for e in events], want.get("console", []), "console")
    timestamp = 0
    for event in events:
        require(integer(event["timestamp_ms"], timestamp), "invalid timestamp")
        timestamp = event["timestamp_ms"]


def assertion(obj, want, label):
    for key, val in zip(("expected", "actual", "passed"), want):
        equal(obj[key], val, f"{label} {key}")


def summary(obj, counts):
    for key, val in counts.items():
        equal(obj["summary"][key], val, key)


class Stream:
    """Check every flushed document. Operations in one patch are atomic."""

    def __init__(self, obj, case):
        self.obj = obj
        self.events = case.get("events")
        self.want = case.get("trace", case["expect"])
        self.kind = (
            "test"
            if "tests" in self.want
            else "solution"
            if "parts" in self.want
            else "script"
        )
        equal(obj["type"], self.kind, "stream type")
        equal(obj["status"], "pending", "initial status")
        equal(obj["console"], [], "initial console")
        require("error" not in obj, "initial error")
        self.units = []
        tests = self.want.get("tests", [])
        self.counts = {"total": len(tests), "passed": 0, "failed": 0, "skipped": 0}
        self.finished = 0
        self.active = False
        equal(PARTS & obj.keys(), set(self.want.get("parts", {})), "initial parts")
        if self.kind == "test":
            require(
                obj["success"] is None and type(obj["tests"]) is list, "test template"
            )
            equal(len(obj["tests"]), len(tests), "initial test count")
            summary(obj, self.counts)
            for i, (row, want) in enumerate(zip(obj["tests"], tests)):
                equal(row["index"], i + 1, "test index")
                equal(row["slow"], want["slow"], "slow")
                equal(PARTS & row.keys(), PARTS & want.keys(), "initial assertions")
                require(
                    all(row[p] is None for p in PARTS & want.keys()),
                    "non-null assertion",
                )
                self.units.append((f"/tests/{i}", row, want))
        elif self.kind == "solution":
            for p in ("part_one", "part_two"):
                if p in obj:
                    self.units.append(("/" + p, obj[p], self.want["parts"][p]))
        else:
            self.empty_result(obj)
        for _, unit, _ in self.units:
            equal(unit["status"], "pending", "initial child status")
            if self.kind == "solution":
                self.empty_result(unit)

    @staticmethod
    def empty_result(obj):
        require(
            obj["value"] is None and obj["duration_ms"] is None,
            "non-null result template",
        )

    def child(self, status):
        require(self.finished < len(self.units), "no remaining part or test")
        _, row, want = self.units[self.finished]
        skip = self.kind == "test" and not PARTS.intersection(want)
        if skip:
            equal(status, "skipped", "skip transition")
            self.counts["skipped"] += 1
        elif not self.active:
            equal(status, "running", "child start")
            self.active = True
            return
        else:
            equal(status, "complete", "child completion")
            if self.kind == "solution":
                require(want is not None, "unexpected completed part")
                result(row, want)
            else:
                passed = True
                for part in PARTS & want.keys():
                    require(want[part] is not None, "unexpected completed test")
                    assertion(row[part], want[part], part)
                    passed &= want[part][2]
                self.counts["passed" if passed else "failed"] += 1
        self.active = False
        self.finished += 1

    def replacements(self, ops, current):
        """A client may replace a record or its individual fields."""
        for op in ops:
            path, v = op["path"], op["value"]
            if op["op"] == "replace" and current:
                prefix, row, _ = current
                if path == "/tests" and self.kind == "test":
                    tests = self.obj["tests"]
                    require(
                        type(v) is list and len(v) == len(tests),
                        "invalid test replacement",
                    )
                    for i, other in enumerate(tests):
                        if i != self.finished:
                            equal(
                                json.dumps(v[i], sort_keys=True),
                                json.dumps(other, sort_keys=True),
                                "other test changed",
                            )
                    path, v = prefix, v[self.finished]
                if path == prefix:
                    require(
                        type(v) is dict and set(row) == set(v), "changed record fields"
                    )
                    for key in row:
                        if type(row[key]) is not type(v[key]) or row[key] != v[key]:
                            yield {
                                "op": "replace",
                                "path": prefix + "/" + key,
                                "value": v[key],
                            }
                    continue
            yield op

    def apply(self, ops):
        obj = self.obj
        before = obj["status"]
        require(before in ("pending", "running"), "patch after terminal status")
        require(type(ops) is list and ops, "invalid patch")
        current = self.units[self.finished] if self.finished < len(self.units) else None
        changed = set()
        for op in self.replacements(ops, current):
            path, v = op["path"], op["value"]
            if op["op"] == "add" and path == "/console/-":
                require(before == "running", "early console event")
                if self.events is not None:
                    phase = self.finished + 1 if self.active else 0
                    equal(phase, self.events[len(obj["console"])], "console phase")
                obj["console"].append(v)
                continue
            require(path not in changed, "duplicate patch target")
            changed.add(path)
            if op["op"] == "add":
                require(path == "/error" and "error" not in obj, "invalid add")
                require(type(v) is dict and "type" not in v, "invalid error payload")
                obj["error"] = v
                continue
            require(op["op"] == "replace", "invalid patch operation")
            if path == "/status":
                obj["status"] = v
            elif path in ("/success", "/value", "/duration_ms"):
                require(path[1:] in obj, "missing root field")
                obj[path[1:]] = v
            elif path == "/summary" and self.kind == "test":
                obj["summary"] = v
            elif path in ("/summary/passed", "/summary/failed", "/summary/skipped"):
                obj["summary"][path.rsplit("/", 1)[1]] = v
            else:
                require(current is not None, "unexpected child patch")
                prefix, row, _ = current
                require(path.startswith(prefix + "/"), "out-of-order child patch")
                key = path[len(prefix) + 1 :]
                allowed = PARTS if self.kind == "test" else {"value", "duration_ms"}
                require(
                    key in row and (key == "status" or key in allowed),
                    "unexpected patch target",
                )
                row[key] = v

        status = obj["status"]
        if before == "pending":
            require(
                changed == {"/status"} and status == "running",
                "expected running transition",
            )
            return
        if "/status" in changed:
            require(status in ("complete", "error"), "invalid root transition")
        if current:
            prefix, row, _ = current
            fields = {p for p in changed if p.startswith(prefix + "/")}
            if fields:
                require("/status" not in changed, "combined child and root transitions")
                require(prefix + "/status" in fields, "results outside transition")
                require(
                    len(fields) == 1 or row["status"] == "complete",
                    "early child results",
                )
                self.child(row["status"])
        if self.kind == "test":
            summary(obj, self.counts)
        if changed.intersection({"/value", "/duration_ms", "/success"}):
            require(status == "complete", "early root results")
        require(("error" in obj) == (status == "error"), "stream error field")
        if status == "complete":
            equal(self.finished, len(self.units), "completed children")
        if status == "error":
            equal(
                self.finished,
                self.want.get("finished", 0),
                "results retained on failure",
            )
            equal(
                self.active, self.want.get("active", False), "active child on failure"
            )
            console(obj["console"], self.want)


def patch_stream(out, case):
    require(out.endswith("\n"), "unterminated JSONL")
    first, *updates = out[:-1].split("\n")
    obj = decode(first)
    if static_error(case) or "version" in case["expect"]:
        require(not updates, "unexpected patches on batch-only result")
        return obj
    require(updates, "execution must be streamed")
    stream = Stream(obj, case)
    for line in updates:
        stream.apply(decode(line))
    require(obj["status"] in ("error", "complete"), "unfinished stream")
    if obj["status"] == "error":
        return dict(obj["error"], type="error")
    return obj


def compare_text(want, code, out, err):
    # RC1 leaves labels, formatting and language of diagnostics to the CLI.
    def plain(s):
        return re.sub(r"\x1b\[[0-9;]*m", "", s).replace("\r\n", "\n")

    out = plain(out)
    if "error" in want:
        equal(code, 2, "text error exit")
        require((out + err).strip(), "missing diagnostic")
        return
    tests = want.get("tests", [])
    failed = any(not t[p][2] for t in tests for p in PARTS & t.keys())
    equal(code, 3 if failed else 0, "text exit")
    if "help" in want:
        require((out + err).strip(), "empty usage")
        return
    require(out.strip(), "empty text output")
    offset = 0
    for msg in want.get("console", []):
        pos = out.find(msg + "\n", offset)
        require(pos >= 0, "missing or out-of-order text event")
        offset = pos + len(msg) + 1
    if "value" in want:
        require(want["value"] in out[offset:], "missing script result")
    for val in want.get("parts", {}).values():
        require(val in out, "missing part result")
    if "parts" in want:
        require(any(c.isalpha() for c in out), "missing part labels")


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
            assertion(got[part], want[part], f"test {i} {part}")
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


def compare(c, exit_code, out, err=""):
    want = c["expect"]
    if "usage" in want:
        equal(exit_code, 1, "usage exit")
        require(err.strip(), "missing usage diagnostic")
        return
    if c.get("format") == "text":
        compare_text(want, exit_code, out, err)
        return
    obj = patch_stream(out, c) if c.get("format") == "jsonl" else decode(out)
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
        require(
            not (
                PARTS | {"tests", "summary", "success", "value", "status"}
            ).intersection(obj),
            "run result fields in diagnostic",
        )
        diagnostic(obj, want["error"])
        if static_error(c):
            equal(obj["stack"], [], "static error stack")
        if "frames" in c:
            equal(
                [frame["function"] for frame in obj["stack"]],
                c["frames"],
                "stack order",
            )
        if "location" in c:
            equal(
                [obj["location"]["line"], obj["location"]["column"]],
                c["location"],
                "error location",
            )
        return
    require("error" not in obj, "error on successful output")
    equal(obj["status"], "complete", "status")
    console(obj["console"], want)
    if "parts" not in want:
        require(not PARTS.intersection(obj), "undeclared part")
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
