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
import textwrap
from pathlib import Path

from workloads import SUITES, WORKLOADS, select


def cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def execute(cmd, timeout, *, env=None):
    start = time.perf_counter()
    before = cpu()
    with subprocess.Popen(
        cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True, env=env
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
    return cost, stdout, stderr


def invoke(cmd, timeout, peak=None):
    cost, stdout, stderr = execute([peak, *cmd] if peak else cmd, timeout)
    if peak:
        # The tiny launcher writes wait4's high-water mark after the child exits.
        cost["peak_mib"] = int(stderr.splitlines()[-1]) / 1024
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


def batch_source(program, expected, iterations):
    # One verified invocation primes the runtime. Each call re-creates
    # the workload's local state, including mutable tables and memo caches.
    return (
        "let workload = || {\n" + textwrap.indent(program, "  ") + "}\n"
        "part_one: workload()\n"
        "part_two: {\n"
        f"  0..{iterations} |> each |_| {{ require(workload() == {expected}, \"Domain\") }}\n"
        f"  {iterations}\n"
        "}\n"
    )


def validate_batch(output, expected, iterations):
    doc = json.loads(output)
    if (not isinstance(doc, dict) or doc.get("type") != "solution"
            or doc.get("status") != "complete" or doc.get("console") != []):
        raise ValueError("expected a completed two-part solution")
    for key, value in [("part_one", expected), ("part_two", iterations)]:
        part = doc.get(key)
        if (not isinstance(part, dict) or part.get("status") != "complete"
                or part.get("value") != str(value)):
            raise ValueError(f"wrong {key} result")
        duration = part.get("duration_ms")
        if type(duration) not in (int, float) or not math.isfinite(duration) or duration < 0:
            raise ValueError(f"invalid {key} time")
    return {
        "first_ms": doc["part_one"]["duration_ms"],
        "warm_ms": doc["part_two"]["duration_ms"] / iterations,
    }


def measure(workload, n, opts, directory):
    iterations = getattr(opts, "batch", 0)
    expected = workload.expected(n)
    program = workload.source(n)
    if iterations:
        program = batch_source(program, expected, iterations)
    key = f"{workload.name}-{n}"
    path = directory / (key + ".santa")
    path.write_text(program, encoding="utf-8")
    row = {
        "suite": workload.suite,
        "id": key,
        "name": workload.name,
        "n": n,
        "expected": str(expected),
        "source_sha256": hashlib.sha256(program.encode()).hexdigest(),
        "runs": [],
    }
    try:
        peak = getattr(opts, "peak", None)
        cmd = opts.command
        if opts.aot:
            binary = directory / key
            row["compile"], _ = invoke([*cmd, "--compile", binary, path], opts.timeout, peak)
            cmd = [binary, "-o", "json"]
        else:
            cmd = [*cmd, "-o", "json", path]
        for i in range(opts.warmup + opts.repeat):
            cost, stdout = invoke(cmd, opts.timeout, peak)
            if iterations:
                cost.update(validate_batch(stdout, expected, iterations))
            else:
                validate(stdout, expected)
            if i >= opts.warmup:
                row["runs"].append(cost)
        metrics = ["cpu_ms", "wall_ms"]
        if iterations:
            metrics.extend(["first_ms", "warm_ms"])
        if peak:
            metrics.append("peak_mib")
        for metric in metrics:
            row[metric] = statistics.median(x[metric] for x in row["runs"])
    except (OSError, ValueError) as exc:
        row["error"] = str(exc)
    return row


def compare(report, baseline, factor, noise, metric):
    if (
        baseline.get("schema") != report["schema"]
        or baseline.get("aot") != report["aot"]
        or baseline.get("batch", 0) != report.get("batch", 0)
    ):
        raise ValueError("incompatible report schema or execution mode")
    if bool(baseline.get("rss")) != bool(report.get("rss")):
        raise ValueError("use the same peak RSS launcher setting for both runs")
    prior = {r["id"]: r for r in baseline["results"]}
    if set(prior) != {r["id"] for r in report["results"]}:
        raise ValueError("baseline workloads or input sizes differ")
    issues = []
    for row in report["results"]:
        p = prior[row["id"]]
        if any(p[k] != row[k] for k in ["source_sha256", "expected"]):
            raise ValueError(f"{row['id']} changed since baseline")
        if "error" in p or metric not in p or not math.isfinite(p[metric]) or p[metric] <= 0:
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
    parser.add_argument("--suite", action="append", choices=SUITES,
                        help="select one or more public suites (default: all)")
    parser.add_argument("--batch", type=int, default=0,
                        help="time this many verified evaluations after one in-process warmup")
    parser.add_argument("--case", action="append", choices=[w.name for w in WORKLOADS])
    parser.add_argument(
        "--stress", action="store_true",
        help="run fixed large workload checks only, including the pair-append regression",
    )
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
    parser.add_argument("--metric", choices=["cpu_ms", "wall_ms", "peak_mib", "warm_ms"], default="cpu_ms")
    parser.add_argument("--rss", action="store_true", help="record peak RSS on Linux using cc and wait4")
    parser.add_argument("--noise-mib", type=float, default=8)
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
        or opts.noise_mib < 0
        or not all(map(math.isfinite, [opts.timeout, opts.factor, opts.noise_ms, opts.noise_mib]))
    ):
        parser.error(
            "supply an engine, positive scale, repeat and timeout, factor >= 1 and nonnegative noise and warmup"
        )
    if opts.batch < 0 or (opts.metric == "warm_ms" and not opts.batch):
        parser.error("use a positive --batch for warm_ms and a nonnegative batch otherwise")
    try:
        selected = select(opts.suite, opts.case, opts.stress)
    except ValueError as exc:
        parser.error(str(exc))
    if opts.stress and (opts.scale != 1 or any(
        opts.case and w.name in opts.case and not w.stress for w in WORKLOADS
    )):
        parser.error("--stress uses fixed sizes and supports only workloads with fixed sizes")
    if opts.baseline and opts.report.resolve() == opts.baseline.resolve():
        parser.error("choose a separate report file")
    opts.rss = opts.rss or opts.metric == "peak_mib"
    if opts.rss and sys.platform != "linux":
        parser.error("peak RSS measurement requires Linux")
    report = {
        "schema": 1,
        "batch": opts.batch,
        "suites": sorted({w.suite for w in selected}),
        "label": opts.label,
        "command": opts.command,
        "aot": opts.aot,
        "stress": opts.stress,
        "platform": platform.platform(),
        "repeat": opts.repeat,
        "warmup": opts.warmup,
        "timeout": opts.timeout,
        "metric": opts.metric,
        "factor": opts.factor,
        "noise_ms": opts.noise_ms,
        "noise_mib": opts.noise_mib,
        "rss": opts.rss,
        "results": [],
        "regressions": [],
    }
    with tempfile.TemporaryDirectory() as td:
        if opts.rss:
            opts.peak = Path(td) / "peak"
            try:
                subprocess.run(
                    ["cc", "-O2", Path(__file__).with_name("peak.c"), "-o", opts.peak],
                    check=True,
                )
            except (OSError, subprocess.CalledProcessError) as exc:
                parser.error(f"cannot build peak RSS launcher: {exc}")
        for w in selected:
            small = None
            for index, n in enumerate(w.sizes(opts.scale, opts.stress)):
                row = measure(w, n, opts, Path(td))
                report["results"].append(row)
                if "error" in row:
                    print(f"{row['id']:<25} FAILED {row['error']}", flush=True)
                    continue
                elapsed = row[opts.metric]
                if index == 0:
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
                opts.noise_mib if opts.metric == "peak_mib" else opts.noise_ms,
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
