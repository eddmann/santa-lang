"""Compile and compare function or collection workloads with two release builds."""
import argparse
import json
import random
import resource
import statistics
import subprocess
import tempfile
from pathlib import Path

CASES = {
    "direct-recursion": 35422,
    "captured": 200000 * 200001,
    "delegated": 200000 * 200001,
    "partial": 200000 * 200001,
    "recursive": 3 * 200000,
    "mutual": "true",
    "list-partial": 100000 * 100001,
    "direct": 100000 * 100002,
    "mutable": 100000 * 100001,
}


COLLECTIONS = {
    "memo-rows": 61300128,
    "packed-equality": 1000,
    "dense-scan": sum(i % 16384 for i in range(2000000)),
    "packed-growth": "[2097152, 12]",
    "whole-edits": 62414154921,
    "whole-accumulator": 1000000 * 1000001 // 2,
    "vector-index": 40000,
    "skip-range": 50000 * 150001 // 2,
    "captures": 20000,
    "partial-callback": 100000 * 100001 // 2 + 700000,
    "point-index": 39999,
    "fused-fold": 2 * 50000 * 50001,
    "fused-reduce": 50000 * 50001,
    "coordinate-score": 10 * 50000,
    "eager-sum": 100000 * 100001,
    "packed-access": 100000,
    "pair-fold": 50000 * 50001 // 2 + 50000,
    "nested": 40000,
    "seen": 80000,
    "dictionary-update": 49999 * 50000 // 2,
    "flat": 12000 * 12001,
    "streaming-sum": 500000 * 500001 // 2,
    "shared": 10000 * 5001 + 5000,
    "tails": 20000 * 20001 // 2,
}


def cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime + r.ru_stime


def run(executable, expected):
    before = cpu()
    output = subprocess.check_output([executable, "-o", "json"], timeout=60)
    elapsed = (cpu() - before) * 1000
    doc = json.loads(output)
    if (doc.get("status"), doc.get("value"), doc.get("console")) != (
        "complete", str(expected), []
    ):
        raise ValueError(f"unexpected result from {executable}: {output[:500]!r}")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--collections", action="store_true",
                        help="run the collection benchmarks")
    args = parser.parse_args()
    cases = COLLECTIONS if args.collections else CASES
    directory = Path(__file__).resolve().parent
    if args.collections:
        directory = directory.parent / "collections"
    if args.runs < 1:
        parser.error("specify at least one run")
    rng = random.Random(72915)
    with tempfile.TemporaryDirectory() as tmp:
        programs = {}
        for name in cases:
            for label, compiler in (("before", args.before), ("after", args.after)):
                program = Path(tmp) / f"{name}-{label}"
                source = directory / (name + ".santa")
                subprocess.run([compiler.resolve(), "--compile", program, source],
                               check=True, timeout=180)
                programs[name, label] = program
        times = {key: [] for key in programs}
        for _ in range(args.runs):
            names = list(cases)
            rng.shuffle(names)
            for name in names:
                labels = ["before", "after"]
                rng.shuffle(labels)
                for label in labels:
                    key = name, label
                    times[key].append(run(programs[key], cases[name]))
        print("workload,before_cpu_ms,after_cpu_ms,speedup")
        for name in cases:
            old, new = (statistics.median(times[name, k]) for k in ("before", "after"))
            print(f"{name},{old:.3f},{new:.3f},{old / new:.2f}")


if __name__ == "__main__":
    main()
