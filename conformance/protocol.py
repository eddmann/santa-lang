"""Type-strict CLI observations and incremental RFC 6902 validation for Santa 2.0."""

import json
import re
from collections import Counter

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


def position(x, sources):
    """Return line, column and, for an imported file, its path.

    Line endings and columns count source scalars, including tabs.
    """
    line, col, name = x["line"], x["column"], x.get("file")
    require(integer(line, 1) and integer(col, 1), "invalid location")
    require(name in sources, f"unknown source file {name}")
    lines = sources[name]
    require(
        line <= len(lines) and col <= len(lines[line - 1]) + 1,
        "location outside source",
    )
    return [line, col] if name is None else [line, col, name]


def diagnostic(obj, case):
    # Only a location in an imported file carries a path. None is the entry.
    texts = {None: case["source"]}
    texts.update((path, body) for path, body in case.get("files", {}).items()
                 if path.endswith(".santa") and isinstance(body, str))
    sources = {path: re.split(r"\r\n?|\n", text.removeprefix("\ufeff"))
               for path, text in texts.items()}
    equal(obj["code"], case["expect"]["error"], "error")
    require(isinstance(obj["message"], str) and obj["message"], "missing diagnostic")
    if "message" in case:
        equal(obj["message"], case["message"], "message")
    point = position(obj["location"], sources)
    if "location" in case:
        equal(point, case["location"], "error location")
    stack = obj["stack"]
    require(type(stack) is list, "invalid stack")
    if static_error(case):
        equal(stack, [], "static error stack")
        return
    require(stack and stack[-1]["function"] == "<top-level>", "missing program frame")
    sites = [position(frame, sources) for frame in stack]
    equal(sites[0], point, "innermost frame")
    names = [fr["function"] for fr in stack]
    for name in names[:-1]:
        require(
            name == "<lambda>"
            or (
                isinstance(name, str) and re.fullmatch(r"[A-Za-z][A-Za-z0-9_?]*", name)
            ),
            "invalid function name",
        )
    # The two tail-call probes allow the guest frame to disappear. Its
    # origin must still be exact, and the only remaining frame is top level.
    if case.get("allow_tail_elision") and names == ["<top-level>"]:
        return
    if "frames" in case:
        equal(names, case["frames"], "stack order")
    if "sites" in case:
        equal(sites, case["sites"], "call sites")


def static_error(case):
    return case.get("static", False) or case["expect"].get("error") in {
        "Import",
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
        reserved = PARTS | {
            "status",
            "console",
            "tests",
            "summary",
            "type",
            "success",
            "value",
            "duration_ms",
            "error",
        }
        self.metadata = {
            "/" + k.replace("~", "~0").replace("/", "~1"): k
            for k in obj.keys() - reserved
        }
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
        targets = [op["path"] for op in ops if op["path"] != "/console/-"]
        require(len(set(targets)) == len(targets), "duplicate patch target")
        if before == "pending":
            require(targets == ["/status"], "expected root start alone")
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
            elif path in self.metadata:
                obj[self.metadata[path]] = v
            elif path == "/summary" and self.kind == "test":
                obj["summary"] = v
            elif path in ("/summary/passed", "/summary/failed", "/summary/skipped"):
                key = path.rsplit("/", 1)[1]
                require(key in obj["summary"], "missing summary field")
                obj["summary"][key] = v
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


VERDICTS = {
    "passed": r"pass(?:ed|es)?|ok",
    "failed": r"fail(?:ed|s|ure)?",
    "skipped": r"skip(?:ped|s)?",
}


def said(line, words):
    """The labels a line uses, so that a wrong one cannot pass as decoration."""
    return {
        name for name, pattern in words.items()
        if re.search(rf"(?<![A-Za-z])(?:{pattern})(?![A-Za-z])", line, re.IGNORECASE)
    }


def shows(line, *values):
    return all(re.search(r"(?<![\w.+-])" + re.escape(v) + r"(?![\w.])", line) for v in values)


def compare_text(want, code, out, err):
    # Santa 2.0 leaves formatting, styling and language to the CLI. English
    # labels are checked wherever they appear.
    def plain(s):
        return re.sub(r"\x1b\[[0-9;]*m", "", s).replace("\r\n", "\n")

    out = plain(out)
    failure = "error" in want
    tests = want.get("tests", [])
    if failure:
        equal(code, 2, "text error exit")
        require(err.strip(), "missing stderr diagnostic")
    else:
        failed = any(not t[p][2] for t in tests for p in PARTS & t.keys())
        equal(code, 3 if failed else 0, "text exit")
    if "help" in want:
        usage = out + err
        for flag in ("eval", "output", "test", "slow", "help", "version"):
            require(
                re.search(
                    r"(?<![\w-])(?:-" + flag[0] + "|--" + flag + r")(?![\w-])", usage
                ),
                f"missing {flag} in help",
            )
        return
    require(failure or out.strip(), "empty text output")
    if "version" in want:
        require(len(out.split()) >= 2, "missing implementation or version")
        return
    offset = 0
    messages = Counter(want.get("console", []))
    for msg in want.get("console", []):
        found = re.search(r"(?m)^" + re.escape(msg) + "\n", out[offset:])
        require(found, "missing or out-of-order text event")
        offset += found.end()
    for msg, times in messages.items():
        equal(out.split("\n").count(msg), times, f"text event {msg!r}")
    remaining = out[offset:].split("\n")
    if "value" in want:
        require(
            want["value"] in (line.strip() for line in remaining),
            "missing script result",
        )
    # An error keeps the results of the parts that finished before it.
    for part in sorted(want.get("parts", {})):
        # Validate full numeric tokens and order without prescribing a locale.
        token = r"(?<![\w.+-])" + re.escape(want["parts"][part]) + r"(?![\w.])"
        for index, line in enumerate(remaining):
            label = re.sub(token, "", line, count=1)
            if label != line and any(c.isalpha() for c in label):
                names = said(label.replace("_", " "), {"part_one": "one|1", "part_two": "two|2"})
                require(names <= {part}, f"mislabelled {part} result")
                remaining = remaining[index + 1 :]
                break
        else:
            raise ValueError(f"missing labelled {part} result")
    if "tests" in want:
        counts = Counter()
        for i, t in enumerate(tests, 1):
            parts = PARTS & t.keys()
            verdict = (
                "skipped"
                if not parts
                else "passed"
                if all(t[p][2] for p in parts)
                else "failed"
            )
            counts[verdict] += 1
            for index, line in enumerate(remaining):
                if (
                    re.search(r"(?<!\d)" + str(i) + r"(?!\d)", line)
                    and line.replace(str(i), "").strip()
                ):
                    require(said(line, VERDICTS) <= {verdict}, f"test {i} verdict")
                    remaining = remaining[index + 1 :]
                    break
            else:
                raise ValueError("missing test record")
            # Later lines show both values of each mismatch, in order. The two
            # may stand on one line or on two in a row.
            for part in sorted(parts):
                expected, actual, passed = t[part]
                if not passed:
                    found = [
                        n for n in range(len(remaining))
                        if shows("\n".join(remaining[max(0, n - 1) : n + 1]), expected, actual)
                    ]
                    require(found, f"test {i} {part} mismatch without both values")
                    remaining = remaining[found[0] + 1 :]
        summary_text = "\n".join(remaining)
        numbers = Counter(
            int(x) for x in re.findall(r"(?<![\d.])\d+(?![\d.])", summary_text)
        )
        totals = {"total": len(tests), **{name: counts[name] for name in VERDICTS}}
        require(Counter(totals.values()) <= numbers, "missing test summary")
        # Labels go before all of their counts or after all of them.
        labels = {name: VERDICTS.get(name, "total") for name in totals}
        if said(" ".join(remaining), labels):
            require(
                any(
                    all(
                        re.search(order.format(label=label, count=totals[name]),
                                  summary_text, re.IGNORECASE)
                        for name, label in labels.items()
                    )
                    for order in (r"\b(?:{label})\b[^\w\n]*{count}\b", r"\b{count}[^\w\n]*(?:{label})\b")
                ),
                "mislabelled test summary",
            )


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
    """Raise ValueError at the first difference. Return a structured error for further checks."""
    want = c["expect"]
    if "usage" in want:
        equal(exit_code, 1, "usage exit")
        require(not out and err.strip(), "usage requires stderr only")
        return
    if c.get("format") == "text":
        # A failed run still shows its events and the parts that finished.
        trace = c.get("trace", {})
        kept = {p: v for p, v in trace.get("parts", {}).items() if v is not None}
        want = {**want, **({"parts": kept} if kept else {})}
        if "console" in trace:
            want["console"] = trace["console"]
        compare_text(want, exit_code, out, err)
        if "diagnostic" in c:
            shown = re.sub(r"\x1b\[[0-9;]*m", "", err).replace("\r\n", "\n")
            shown = re.sub(r" in \S*/case\.santa,", " in case.santa,", shown)
            equal(shown, c["diagnostic"], "text diagnostic")
        for name in c.get("location", [])[2:]:
            require(name in err, "diagnostic does not name the imported file")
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
        diagnostic(obj, c)
        return obj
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
