"""Compare the desktop engines and Interpreting Santa on the public workloads."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys

from site_results import ENGINES, REGISTRY, ROOT, WORK
from workloads import WORKLOADS


def commands():
    impl = ROOT / "implementations"
    binaries = {name: [impl / name / info["binary"]] for name, info in REGISTRY.items()}
    return {
        **binaries,
        "interpreter": [sys.executable, ROOT / "reference/interpreter/adapter.py"],
    }


def summary(report, work=WORK):
    rows = report["results"]
    if any("error" in row for row in rows):
        raise ValueError("failed workloads")
    if sorted(row["name"] for row in rows) != sorted(work * 2):
        raise ValueError("unexpected workloads")
    if any(len(row["runs"]) != 3 for row in rows):
        raise ValueError("incomplete trials")
    return (
        sum(row["cpu_ms"] for row in rows),
        sum(row["wall_ms"] for row in rows),
        statistics.median(row["peak_mib"] for row in rows),
    )


def main():
    programs = commands()
    parser = argparse.ArgumentParser(description=__doc__)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--only", nargs="+", choices=list(programs))
    selection.add_argument("--include-previews", action="store_true",
                           help="include preview engines alongside the standard engines and Interpreting Santa")
    parser.add_argument("--full", action="store_true", help="measure all public workload pairs")
    parser.add_argument("--warmup", type=int, default=1, choices=(0, 1))
    parser.add_argument("--output", type=Path, default=ROOT / "build/experiments")
    parser.add_argument("--timeout", type=float, default=60)
    args = parser.parse_args()
    dest = args.output.resolve()
    dest.mkdir(exist_ok=True, parents=True)
    work = tuple(w.name for w in WORKLOADS) if args.full else WORK
    cases = [flag for name in work for flag in ("--case", name)]
    env = os.environ.copy()
    env.pop("SANTA_CONFORMANCE_LIBRARY", None)
    env["SANTA"] = str(programs["dancer"][0])
    print("engine       CPU ms   wall ms  peak MiB", flush=True)
    failed = False
    default = list(programs) if args.include_previews else [*ENGINES, "interpreter"]
    for name in args.only or default:
        report = dest / (name + ".json")
        with (dest / (name + ".log")).open("w") as log:
            result = subprocess.run([
                sys.executable, "benchmarks/run.py", *cases, "--repeat", "3",
                "--warmup", str(args.warmup), "--rss", "--timeout", str(args.timeout),
                "--label", name, "--report", report, "--", *programs[name],
            ], env=env, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
        if result.returncode:
            print(f"{name:<10} failed, see {dest / (name + '.log')}", flush=True)
            failed = True
            continue
        cpu, wall, rss = summary(json.loads(report.read_text()), work)
        print(f"{name:<10} {cpu:8.1f} {wall:9.1f} {rss:9.1f}", flush=True)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
