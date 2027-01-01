"""Check that common puzzle shapes stay close to linear on every engine.

The conformance suite only compares answers, so an optimisation that converts a
whole collection on each step passes it. Each workload here runs at a size and
at four times that size. Linear work costs about four times as much CPU and
quadratic work sixteen, so the limit sits between them. A run below one second
always passes, so on a fast engine a pass only says that the work is cheap at
this size.

The default timing budget is advisory for Comet, Vixen and preview engines. Use --strict
to enforce it for every selection. An engine error always fails the run.

Usage: python3 tooling/scaling.py ENGINE|all [--match REGEX] [--strict]
"""

import argparse
from contextlib import nullcontext, suppress
import json
import os
import re
import resource
import signal
import subprocess
from pathlib import Path

from registry import ENGINES, ROOT, SELECTORS, STANDARD, select
GROWTH = 10
IGNORE = 1.0  # seconds of CPU time
TIMEOUT = 60
ADVISORY = {name for name, entry in ENGINES.items() if entry["growth"] == "advisory"}

# name: (program with N for the size, small size)
WORKLOADS = {
    # Lists as queues and stacks
    "queue": ("let go = |q| if size(q) == 1 { q[0] } else { go(q[2..] + [q[0]]) }; go(list(1..=N))", 8000),
    "destructure": ("let go = |xs, a| match xs { [] { a } [x, ..r] { go(r, a + x) } }; go(list(1..=N), 0)", 8000),
    "append": ("size(fold([], |xs, x| xs + [x], 0..N))", 20000),
    "pairs": ("let xs = fold([0] * N, |xs, i| assoc(i, i, xs), 0..N); zip(xs, rest(xs)) |> count(|[a, b]| a < b)", 5000),
    "sparse": ("let xs = fold([0] * N, |xs, i| assoc(i * 3, i + 1, xs), 0..(N / 4)); zip(xs, rest(xs)) |> count(|[a, b]| a < b)", 5000),
    "growing": ("let mut xs = [0]; 0..N |> each |i| { xs = assoc(i * 4, i, xs) }; size(xs)", 5000),
    "stack": ("let go = |s, n| if n == 0 { size(s) } else { go(s[0..-1] + [n, n], n - 1) }; go([1, 2], N)", 8000),
    "deque": ("let go = |s, n| if n == 0 { size(s) } else { go([n, ..s, n], n - 1) }; go([1, 2], N)", 8000),
    "prepend": ("size(fold([], |xs, x| [x] + xs, 0..N))", 20000),
    "update": ("let mut xs = list(0..N); 0..N |> each |i| { xs = update(i, |x| [x], xs) }; size(xs)", 8000),
    "table": ("let mut dp = [1] + [0] * N; [1, 5, 10] |> each |c| { c..=N |> each |i| { dp = assoc(i, dp[i] + dp[i - c], dp) } }; dp[-1] > 0", 5000),
    "stride": ("let xs = fold([0] * N, |a, i| assoc(i, 0.5, a), 0..N); size(by(2, xs))", 8000),
    "padding": ("let a = fold([0] * N, |a, i| assoc(i, \"x\", a), 0..N); size(fold(a, |a, _| a + [0] * 1024, 0..(N / 100)))", 12500),
    # Reading a large collection from a small loop
    "lookup": ("let d = 0..N |> map(|i| [i, (i * 7 + 3) % N]) |> dict; let run = |state, n| { let [pos, acc] = state; if n == 0 { return acc }; run([d[pos], acc + pos], n - 1) }; run([0, 0], N)", 5000),
    "rows": ("let d = dict(map(|i| [i, i], 0..N)); map(|y| fold(0, |a, x| a + (d[y + x] ?? 0), 0..70), 0..(N / 50)) |> list |> sum", 10000),
    "nested": ("let xs = list(0..N); let mut n = 0; 0..(N / 100) |> each |y| { 0..70 |> each |x| { n = n + xs[y * 100 + x] } }; n", 20000),
    "ends": ("let xs = list(0..N); 0..N |> map(|i| xs[i] + xs[-1 - i]) |> sum", 8000),
    "columns": ("let col = |k| 0..N |> map(_ * k) |> list; let [a, b, c, d, e, f] = [col(1), col(2), col(3), col(4), col(5), col(6)]; fold(0, |t, i| t + a[i] + b[i] + c[i] + d[i] + e[i] + f[i], 0..N)", 10000),
    "rewrites": ("let mut d = dict(map(|x| [x, x], list(0..N))); 0..(N / 4) |> each |r| { 0..40 |> each |j| { d = assoc(j, r, d) } }; sum(d)", 5000),
    "chains": ("let grid = dict(map(|i| [[i, 0], [i, 0]], 0..N)); let root = |n| { let go = |i| if i < 2 { i } else { go(i / 2) }; go(n) }; fold(0, |a, i| a + root(i), 0..N) + size(grid)", 10000),
    # State held in closures while large values stay live
    "captured": ("let mut big = list(map(|i| [i, \"x\"], 0..N)); let step = |i| { let mut c = 0; let g = || c; g(); big = assoc(i, [i, \"y\"], big); nil }; 0..(N / 20) |> each |i| { step(i) }; size(big)", 10000),
    "helpers": ("let d = dict(map(|i| [i, i], 0..N)); let f = |i| { let mut c = 0; let g = || { c = c + i; c }; g() }; fold(0, |a, i| a + f(i), 0..N) + size(d)", 10000),
    "rebuild": ("let step = |acc, i| { let mut c = i; let g = || c; assoc(i, [\"a\", g()], acc) }; size(fold(#{}, step, 0..N))", 5000),
    "memo": ("let f = memoize(|n| if n < 1 { [n, \"x\"] } else { f(n - 1) }); 0..N |> each(f); f(N - 1)", 4000),
    # Ordering and sets
    "sort": ("1..=N |> map(|x| (x * 7919) % 12007) |> sort(<) |> size", 8000),
    "reverse": ("[reverse(1..=N) |> size, 1..=N |> set |> reverse |> size]", 20000),
    "setkeys": ("0..N |> map(|i| #[i, i * 3 + 1, i * 7 + 2]) |> set |> size", 5000),
    "union": ("size(fold(#[], |s, i| s + #[i, i + 1], 0..N))", 10000),
    "removals": ("size(fold(set(0..N), |s, i| s - #[i], 0..N))", 10000),
    # Text
    "compare": ("let a = \"abcdefghij\" * (N / 10); let b = a + \"!\"; 0..N |> count(|i| a[i] == b[i])", 10000),
    "accents": ("let a = \"abcdéfghij\" * (N / 10); let b = a + \"!\"; 0..N |> count(|i| a[i] == b[i])", 4000),
    "characters": ("zip(\"ab\" * N, 0..) |> count(|[c, i]| c == \"a\")", 10000),
    "deep_display": ("size(\"\" + fold(nil, |t, x| [x, t], 0..N))", 2000),
    # Arithmetic that leaves the machine word part way through
    "promotion": ("let go = |i, n, acc| if i > n { acc } else { go(i + 1, n, acc + i * i * i) }; go(1, N, 0) > 0", 20000),
    "helper_loop": ("let gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }; let go = |n, acc| if n == 0 { acc } else { go(n - 1, acc + if gcd(n, 5040) == 1 { 1 } else { 0 }) }; go(N, 0)", 5000),
    # Short circuits keep a search along one path linear
    "search": ("let reach = |x, y, n| if x == n && y == n { true } else if x > n || y > n { false } else { reach(x + 1, y, n) || reach(x, y + 1, n) }; reach(0, 0, N)", 100),
    "search_number": ("let reach = |x, y, n| if x == n && y == n { 1 } else if x > n || y > n { 0 } else if reach(x + 1, y, n) == 1 || reach(x, y + 1, n) == 1 { 1 } else { 0 }; reach(0, 0, N)", 100),
    # Source that a parser could read many times over
    "blocks": ("@blocks@", 20),
}


def program(name, source, size):
    if source == "@blocks@":
        return "let r = " + "{ let a = " * size + "1" + "; a }" * size + "; r"
    return re.sub(r"\bN\b", str(size), source)


def cpu(binary, source):
    """The least CPU time of two runs, which discards most interference."""
    best = None
    for _ in range(2):
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        cmd = [binary, "-e", source]
        with subprocess.Popen(cmd, stdout=subprocess.DEVNULL, start_new_session=True) as proc:
            try:
                status = proc.wait(timeout=TIMEOUT)
            except (subprocess.TimeoutExpired, KeyboardInterrupt):
                # A launcher can leave a runtime (such as Node) doing the work.
                with suppress(ProcessLookupError):
                    os.killpg(proc.pid, signal.SIGKILL)
                raise
            if status:
                raise subprocess.CalledProcessError(status, cmd)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        spent = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
        best = spent if best is None else min(best, spent)
        if best < IGNORE:
            break
    return best


def check(engine, match="", *, strict=False, report=None):
    advisory = engine in ADVISORY and not strict
    binary = ROOT / "implementations" / engine / ENGINES[engine]["binary"]
    failures = []
    for name, (source, size) in WORKLOADS.items():
        if not re.search(match, name):
            continue
        try:
            large = cpu(binary, program(name, source, size * 4))
            small = cpu(binary, program(name, source, size)) if large > IGNORE else None
            status = "ok" if small is None or large <= GROWTH * small else "SLOW"
            detail = f"{large:.2f}s" + (f" after {small:.2f}s" if small else "")
        except subprocess.TimeoutExpired:
            status, detail = "TIMEOUT", f"over {TIMEOUT}s"
        except subprocess.CalledProcessError as error:
            status, detail = "ERROR", f"exit {error.returncode}"
        if advisory and status in ("SLOW", "TIMEOUT"):
            detail += " (advisory)"
        elif status != "ok":
            failures.append(name)
        line = f"{status:7} {engine:8} {name:14} {detail}"
        print(line, flush=True)
        if report:
            print(line, file=report, flush=True)
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("engine", choices=SELECTORS)
    parser.add_argument("--match", default="")
    parser.add_argument("--strict", action="store_true", help="enforce timings on all selected engines")
    parser.add_argument("--report-dir", type=Path, help="save one log for each engine")
    args = parser.parse_args()
    if not any(re.search(args.match, name) for name in WORKLOADS):
        parser.error("no workloads matched")
    failures = {}
    if args.report_dir:
        args.report_dir.mkdir(parents=True, exist_ok=True)
    for engine in select(args.engine):
        path = args.report_dir / f"{engine}.log" if args.report_dir else None
        with (path.open("w", encoding="utf-8") if path else nullcontext()) as report:
            failed = check(engine, args.match, strict=args.strict, report=report)
        if failed:
            failures[engine] = failed
    if failures:
        raise SystemExit(f"Scaling checks failed: {failures}")


if __name__ == "__main__":
    main()
