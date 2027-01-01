"""Check both reader trees and the portable Santa export without running guest code."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "reference/interpreter"))
import sleigh_fixtures


def selected():
    for profile in ("core", "runner"):
        options = ["--core-api"] if profile == "core" else []
        raw = subprocess.check_output([sys.executable, ROOT / "conformance/run.py",
                                       "--dump", "--profile", profile, *options])
        for line in raw.splitlines():
            case = json.loads(line)
            if case.get("profile", "core") != profile:
                continue
            if sleigh_fixtures.exclusion(case):
                continue
            # These don't even produce a tree. verify.py tests the reader error.
            if case.get("static") and case["expect"].get("error") == "Numeric":
                continue
            yield case


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default="santa")
    args = parser.parse_args()
    cases = list(selected())
    assert all("\n;--- sleigh fixture ---\n" not in case["source"] for case in cases)
    failures = []

    def check(group):
        source = "\n;--- sleigh fixture ---\n".join(case["source"] for case in group)
        result = subprocess.run([args.host, HERE / "batch.santa"],
                                input=source.encode(), capture_output=True, timeout=180)
        if not result.returncode and result.stdout.strip() == b"true":
            return
        if len(group) == 1:
            failures.append(group[0]["id"])
            print(failures[-1], result.stderr[:200], flush=True)
            return
        mid = len(group) // 2
        check(group[:mid])
        check(group[mid:])

    for start in range(0, len(cases), 32):
        check(cases[start:start+32])
    print(f"Round trips: {len(cases)-len(failures)}/{len(cases)} passed")
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
