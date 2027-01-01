"""Pair two Rudolph releases over the same CPU affinities and checked programs."""

import argparse
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import tempfile
from functools import cache
from pathlib import Path

import run
from workloads import Workload, program as load_program


@cache
def projected(n):
    return sum((x % 4177 * (x % 307) + x) % 3427 for x in range(1, n + 1) if x % 3)


def text_case(service, pairs):
    def digest(text):
        return hashlib.md5(text.encode()).hexdigest()

    def expected(n):
        transform = digest if service == "md5" else str.upper
        output = transform("abcd" * 128) + transform("ßül!" * 96)
        return json.dumps(digest(output * n))  # Santa Display quotes strings.

    return Workload(
        f"{service}-{pairs}", pairs,
        f'(["abcd" * 128, "ßül!" * 96] * n) |> map({service}) |> join("") |> md5',
        expected,
    )


PIPELINE = "1..=n |> filter(_ % 3 != 0) |> map(|x| (x % 4177 * (x % 307) + x) % 3427)"
CASES = [
    Workload("startup", 1, "n", lambda n: n),
    Workload("short", 1024, PIPELINE + " |> sum", projected),
    Workload("sum", 8_000_000, PIPELINE + " |> sum", projected),
    Workload("fold", 8_000_000, PIPELINE + " |> fold(0, +)", projected),
    # Advent of Code 2023 day 6 part two, then a synthetic race. For the
    # latter, h*(n-h) > 3*n*n/16 holds strictly between n/4 and 3*n/4.
    Workload("race-sample", 71530, "1..n |> count(|h| (n - h) * h > 940200)", lambda n: 71503),
    Workload("race", 40_000_000, "1..n |> count(|h| (n - h) * h > 300000000000000)",
             lambda n: n // 2 - 1),
    text_case("md5", 5),
    text_case("md5", 50),
    text_case("md5", 10_000),
    text_case("upper", 5_000),
]


def periodic_sum(n, factor, skip_thirds=False):
    # The projection repeats after 997 inputs. The filter repeats every
    # three, so even the largest oracle needs at most 2,991 evaluations.
    period = 997 * (3 if skip_thirds else 1)
    full, extra = divmod(n, period)
    return sum((factor * x % 997) * (full + (x <= extra))
               for x in range(1, period + 1) if not skip_thirds or x % 3)


def row_scores():
    # Match rows 32..64 with an iterative recurrence independent of memoization.
    a, b = 0, 1
    for i in range(64):
        if i >= 32:
            yield i, a + 1
        a, b = b, a + b


# Opt in with --case to keep the original release comparison set stable.
ROWS = load_program("parallelism/independent.santa")
EXTRA_CASES = [
    Workload("seeded-fold", 1 << 26,
             "1..=n |> filter(_ % 3 != 0) |> map(|x| (x * 17) % 997) |> fold(11, +)",
             lambda n: 11 + periodic_sum(n, 17, True)),
    Workload("reduce", 1 << 26, "n..0 |> map(|x| (x * 13) % 997) |> reduce(+)",
             lambda n: periodic_sum(n, 13)),
    Workload("row-filter-map", 32, ROWS + """
rows
  |> filter_map(|i| {
    let result = work(1, i)
    if i % 2 == 0 { result[0] }
  })
  |> sum
""", lambda n: n * sum(score for i, score in row_scores() if i % 2 == 0)),
    Workload("row-count", 32, ROWS + "\nrows |> count(|i| work(1, i)[0] % 2 == 0)",
             lambda n: n * sum(score % 2 == 0 for _, score in row_scores())),
]


def selected_cases(names):
    if not names:
        return CASES
    return [case for case in CASES + EXTRA_CASES if case.name in names]


def capacities(affinity, cpu_max):
    limit = len(affinity)
    if cpu_max and not cpu_max.startswith("max "):
        quota, period = map(int, cpu_max.split())
        limit = min(limit, max(1, quota // period))
    return [n for n in (1, 2, 4, 8) if n <= limit]


def fingerprint(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def measure(case, opts, root, peak, affinity):
    expected = case.expected(case.base)
    program = case.source(case.base)
    if opts.batch:
        program = run.batch_source(program, expected, opts.batch)
    source = root / f"{case.name}.santa"
    source.write_text(program, encoding="utf-8")
    result = dict(name=case.name, n=case.base, expected=str(expected),
                  source_sha256=fingerprint(source), compile={}, samples=[])
    try:
        commands = {}
        for label, compiler in opts.engines.items():
            if opts.aot:
                exe = root / f"{case.name}-{label}"
                cost, _ = run.invoke([compiler, "--compile", exe, source], opts.timeout, peak)
                result["compile"][label] = cost
                commands[label] = [exe, "-o", "json"]
            else:
                commands[label] = [compiler, "-o", "json", source]

        for count in opts.cpus:
            selected = affinity[:count]
            os.sched_setaffinity(0, selected)
            if sorted(os.sched_getaffinity(0)) != selected:
                raise ValueError("requested CPU affinity unavailable")
            rows = {label: [] for label in commands}
            result["samples"].append(dict(cpus=selected, runs=rows))
            for i in range(opts.repeat):
                # Alternate the first process to avoid consistently favouring one build.
                for label in (reversed(commands) if i % 2 else commands):
                    cost, output = run.invoke(commands[label], opts.timeout, peak)
                    if opts.batch:
                        cost.update(run.validate_batch(output, expected, opts.batch))
                    else:
                        run.validate(output, expected)
                    rows[label].append(cost)
            for label, runs in rows.items():
                medians = {k: statistics.median(r[k] for r in runs) for k in runs[0]}
                print(f"{case.name:14} {count} {label:6}",
                      *(f"{k}={v:.3f}" for k, v in medians.items()), flush=True)
    except (OSError, ValueError) as exc:
        result["error"] = f"{label}: {exc}"
        print(f"{case.name} FAILED {result['error']}", flush=True)
    finally:
        os.sched_setaffinity(0, affinity)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--case", action="append", choices=[w.name for w in CASES + EXTRA_CASES],
                        help="repeat to select cases, including opt-in range and row workloads")
    parser.add_argument("--cpus", type=int, nargs="+")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=90)
    parser.add_argument("--batch", type=int, default=0)
    parser.add_argument("--aot", action="store_true")
    parser.add_argument("--report", type=Path, required=True)
    opts = parser.parse_args()
    if sys.platform != "linux":
        parser.error("CPU affinity and peak RSS measurement require Linux")
    affinity = sorted(os.sched_getaffinity(0))
    path = Path("/sys/fs/cgroup/cpu.max")
    cpu_max = path.read_text().strip() if path.exists() else None
    allowed = capacities(affinity, cpu_max)
    opts.cpus = opts.cpus or allowed
    if not set(opts.cpus) <= set(allowed) or len(set(opts.cpus)) != len(opts.cpus):
        parser.error(f"select distinct CPU counts from {allowed}")
    if opts.repeat < 1 or opts.batch < 0 or not math.isfinite(opts.timeout) or opts.timeout <= 0:
        parser.error("use positive repeat and timeout and a nonnegative batch")
    if opts.report.exists():
        parser.error("choose a new report file")
    for key in list(os.environ):
        if key.startswith("SANTA_RUDOLPH_") or key == "SANTA_CONFORMANCE_LIBRARY":
            del os.environ[key]
    opts.engines = {"before": opts.before.resolve(), "after": opts.after.resolve()}
    report = dict(schema=1, platform=platform.platform(), affinity=affinity, cpu_max=cpu_max,
                  repeat=opts.repeat, timeout=opts.timeout, batch=opts.batch, aot=opts.aot,
                  engines={}, results=[])
    for label, binary in opts.engines.items():
        payload = {"santa": fingerprint(binary)}
        if opts.aot:
            payload["libsanta_runtime.a"] = fingerprint(binary.with_name("libsanta_runtime.a"))
        report["engines"][label] = dict(path=str(binary), sha256=payload)
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        peak = root / "peak"
        subprocess.run(["cc", "-O2", Path(__file__).with_name("peak.c"), "-o", peak], check=True)
        for case in selected_cases(opts.case):
            report["results"].append(measure(case, opts, root, peak, affinity))
            opts.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return int(any("error" in row for row in report["results"]))


if __name__ == "__main__":
    raise SystemExit(main())
