"""Compare static findings with what the conformance suite says about each program.

A program with a successful result, on its own or through the Runner, must have
no findings. One that cannot start must be reported with the expected code.
Where a case fixes the message of an error, a finding must use the same words.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "tooling/tinsel/target"))
checker = TARGET / "release/tinsel"
SUCCESS = {"value", "parts", "tests"}
# These fail before anything runs, so a missing finding is a false negative.
STATIC = {"Syntax", "Section", "Import", "Immutable"}
# Runner fixtures put these in a section to prove that a mode never runs it. The
# checker does not know the mode, so reporting them is correct.
TRIPWIRE = re.compile(r"/ ?0|absent")


def tripwire(case, finding):
    line = case["source"].splitlines()[finding["line"] - 1]
    return case.get("profile", "core") != "core" and TRIPWIRE.match(line, finding["column"] - 1)


def fixture(case, folder):
    """Write a program with its modules and return its path."""
    path = folder / "case.santa"
    for name, body in case.get("files", {}).items():
        file = folder / name
        file.parent.mkdir(exist_ok=True, parents=True)
        data = body.encode() if isinstance(body, str) else bytes.fromhex(body["hex"])
        file.write_bytes(data)
    path.write_text(case["source"], encoding="utf8", newline="")
    return path


rows = subprocess.check_output(
    [sys.executable, ROOT / "conformance/run.py", "--profile", "cli", "--dump"], text=True
)
with tempfile.TemporaryDirectory() as tmp:
    cases = {}
    for index, line in enumerate(rows.splitlines()):
        case = json.loads(line)
        expected = case["expect"].get("error")
        # A decoding fixture replaces its source, and Core rejects sections
        # that a Runner accepts.
        if case.get("invalid_utf8") or case.get("core_only"):
            continue
        if SUCCESS & case["expect"].keys() or expected in STATIC or "message" in case:
            folder = Path(tmp) / str(index)
            folder.mkdir()
            cases[fixture(case, folder)] = case
    result = subprocess.run(
        [checker, "check", "--json", "--", *cases], capture_output=True, text=True
    )
    if result.returncode not in (0, 1):
        raise SystemExit(result.stderr)
    data = json.loads(result.stdout)
    assert data["checked"] == len(cases) > 0
    failures = successes = matched = 0
    for row in data["files"]:
        case = cases[Path(row["path"])]
        findings = [f for f in row["diagnostics"] if not tripwire(case, f)]
        codes = [f["code"] for f in findings]
        expected = case["expect"].get("error")
        successes += expected is None
        if expected in codes and "message" in case:
            # A finding in a dependency starts with its path and location.
            texts = [f["message"].rsplit(": ")[-1] for f in findings if f["code"] == expected]
            matched += (same := case["message"] in texts)
            missed = not same
        elif expected is None:
            missed = bool(codes)
        else:
            missed = expected in STATIC and expected not in codes
        if missed:
            failures += 1
            print(case["id"], expected, findings, case["source"], file=sys.stderr)
    print(f"{successes} successful and {len(cases) - successes} rejected programs, "
          f"{matched} shared messages, {failures} disagreements")
    raise SystemExit(bool(failures))
