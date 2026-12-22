"""Run the santa-lang performance suite on a Unix host with Python 3.10+."""

import argparse
import hashlib
import json
import math
import os
import platform
import resource
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from workloads import WORKLOADS


def cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def invoke(cmd, timeout):
    start = time.perf_counter()
    before = cpu()
    with subprocess.Popen(
        cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True
    ) as proc:
        try:
            stdout, stderr = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()
            raise ValueError(f"timeout after {timeout:g}s") from None
    cost = {
        "wall_ms": (time.perf_counter() - start) * 1000,
        "cpu_ms": (cpu() - before) * 1000,
    }
    if proc.returncode:
        raise ValueError(f"exit {proc.returncode}: {(stderr or stdout)[:300]!r}")
    return cost, stdout


def validate(output, expected):
    doc = json.loads(output)
    if not isinstance(doc, dict) or any(
        doc.get(k) != v
        for k, v in {
            "type": "script",
            "status": "complete",
            "console": [],
            "value": str(expected),
        }.items()
    ):
        raise ValueError(f"expected {expected}, got {output[:300]!r}")


def measure(workload, n, opts, directory):
    program = workload.source(n)
    key = f"{workload.name}-{n}"
    path = directory / (key + ".santa")
    path.write_text(program, encoding="utf-8")
    expected = workload.answer(n)
    row = {
        "id": key,
        "name": workload.name,
        "n": n,
        "expected": str(expected),
        "source_sha256": hashlib.sha256(program.encode()).hexdigest(),
        "runs": [],
    }
    try:
        cmd = opts.command
        if opts.aot:
            binary = directory / key
            row["compile"], _ = invoke([*cmd, "--compile", binary, path], opts.timeout)
            cmd = [binary, "-o", "json"]
        else:
            cmd = [*cmd, "-o", "json", path]
        for i in range(opts.warmup + opts.repeat):
            cost, stdout = invoke(cmd, opts.timeout)
            validate(stdout, expected)
            if i >= opts.warmup:
                row["runs"].append(cost)
        for metric in ("cpu_ms", "wall_ms"):
            row[metric] = statistics.median(x[metric] for x in row["runs"])
    except (OSError, ValueError) as exc:
        row["error"] = str(exc)
    return row


def compare(report, baseline, factor, noise, metric):
    if (
        baseline.get("schema") != report["schema"]
        or baseline.get("aot") != report["aot"]
    ):
        raise ValueError("incompatible report schema or execution mode")
    prior = {r["id"]: r for r in baseline["results"]}
    if set(prior) != {r["id"] for r in report["results"]}:
        raise ValueError("baseline workloads or input sizes differ")
    issues = []
    for row in report["results"]:
        p = prior[row["id"]]
        if any(p[k] != row[k] for k in ["source_sha256", "expected"]):
            raise ValueError(f"{row['id']} changed since baseline")
        if "error" in p or not math.isfinite(p[metric]) or p[metric] <= 0:
            raise ValueError(f"unusable baseline for {row['id']}")
        if "error" in row:
            continue
        row["ratio"] = row[metric] / p[metric]
        if row["ratio"] > factor and row[metric] - p[metric] > noise:
            issues.append(row["id"])
    return issues


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--aot",
        action="store_true",
        help="compile each input once via --compile FILE SOURCE",
    )
    parser.add_argument("--case", action="append", choices=[w.name for w in WORKLOADS])
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--warmup", type=int, default=0)
    parser.add_argument(
        "--scale", type=int, default=1, help="multiplier for both sizes"
    )
    parser.add_argument("--timeout", type=float, default=90)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--factor", type=float, default=1.5)
    parser.add_argument("--noise-ms", type=float, default=25)
    parser.add_argument("--metric", choices=["cpu_ms", "wall_ms"], default="cpu_ms")
    parser.add_argument("--label", default="")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    opts = parser.parse_args()
    if opts.command[:1] == ["--"]:
        opts.command = opts.command[1:]
    if (
        not opts.command
        or opts.scale < 1
        or opts.repeat < 1
        or opts.warmup < 0
        or opts.timeout <= 0
        or opts.factor < 1
        or opts.noise_ms < 0
        or not all(map(math.isfinite, [opts.timeout, opts.factor, opts.noise_ms]))
    ):
        parser.error(
            "supply an engine, positive scale, repeat and timeout, factor >= 1 and nonnegative noise and warmup"
        )
    if opts.baseline and opts.report.resolve() == opts.baseline.resolve():
        parser.error("choose a separate report file")
    report = {
        "schema": 1,
        "label": opts.label,
        "command": opts.command,
        "aot": opts.aot,
        "platform": platform.platform(),
        "repeat": opts.repeat,
        "warmup": opts.warmup,
        "timeout": opts.timeout,
        "metric": opts.metric,
        "factor": opts.factor,
        "noise_ms": opts.noise_ms,
        "results": [],
        "regressions": [],
    }
    with tempfile.TemporaryDirectory() as td:
        for w in WORKLOADS:
            if opts.case and w.name not in opts.case:
                continue
            small = None
            for mul in [1, 4]:
                row = measure(w, w.base * opts.scale * mul, opts, Path(td))
                report["results"].append(row)
                if "error" in row:
                    print(f"{row['id']:<25} FAILED {row['error']}", flush=True)
                    continue
                elapsed = row[opts.metric]
                if mul == 1:
                    small = elapsed
                elif small:
                    row["growth_4x"] = elapsed / small
                print(f"{row['id']:<25} {elapsed:10.3f} {opts.metric}", flush=True)
    if opts.baseline:
        try:
            report["regressions"] = compare(
                report,
                json.loads(opts.baseline.read_text()),
                opts.factor,
                opts.noise_ms,
                opts.metric,
            )
        except (KeyError, OSError, TypeError, AttributeError, ValueError) as exc:
            parser.error(f"cannot compare baseline: {exc}")
    opts.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    for name in report["regressions"]:
        print("Regression", name, file=sys.stderr)
    return int(
        bool(report["regressions"]) or any("error" in r for r in report["results"])
    )


if __name__ == "__main__":
    sys.exit(main())
