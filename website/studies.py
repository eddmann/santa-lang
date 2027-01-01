"""Load checked snapshots for the comparison pages without executing any engine."""

import csv
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import re
from statistics import median
import sys

BENCH = Path(__file__).resolve().parents[1] / "benchmarks"
RESULTS = BENCH / "results"
sys.path.insert(0, str(BENCH))
try:
    import candidate
    import scorecard
    from site_results import ENGINES, WORK, inventory, inventory_digest, validate_payload
    from workloads import WORKLOADS
finally:
    sys.path.pop(0)


def candidate_study(registry, folder=RESULTS):
    """Recompute all nine summaries from the independent, one-trial report."""
    report = json.loads((folder / "candidate.json").read_text())
    cases = set((folder / "programs.txt").read_text().splitlines())
    cases.update(("aoc2015_day04", "aoc2016_day05"))
    if (report.get("partial") or report["trials"] != 1 or report["budget"] != 12
            or report["programs"] != len(cases) or report["parts"] < len(cases)
            or not all(re.fullmatch("[a-f0-9]{40}", report[key]) for key in ("aoc", "santa"))
            or set(report["runtime_sha256"]) != set(registry)
            or not all(re.fullmatch("[a-f0-9]{64}", s)
                       for s in [report["source_sha256"], *report["runtime_sha256"].values()])):
        raise ValueError("Incomplete cold comparison")
    rows = {key: [] for key in registry}
    with (folder / "candidate.csv").open() as stream:
        for row in csv.DictReader(stream):
            if (row["engine"] not in rows
                    or row["status"] not in {"ok", "timeout", "wall", "over", "error", "wrong"}):
                raise ValueError("Unknown cold comparison row")
            row.update(cpu_ms=float(row["cpu_ms"]), elapsed_ms=float(row["elapsed_ms"]),
                       peak_kib=int(row["peak_kib"]))
            if (any(not math.isfinite(row[k]) or row[k] < 0 for k in ("cpu_ms", "elapsed_ms", "peak_kib"))
                    or row["status"] in ("ok", "over") and not row["peak_kib"]):
                raise ValueError("Invalid cold measurement")
            # Status is decided before rounding milliseconds in the exporter.
            limit = report["budget"] * 1000
            if (row["status"] == "ok" and row["cpu_ms"] > limit
                    or row["status"] == "over" and row["cpu_ms"] < limit):
                raise ValueError("Inconsistent cold budget status")
            rows[row["engine"]].append(row)
    if any(len(group) != len(cases) or {r["case"] for r in group} != cases for group in rows.values()):
        raise ValueError("Incomplete cold inventory")
    for key, measured in candidate.summary(rows).items():
        if report[key] != measured:
            raise ValueError("Cold comparison differs from the measurements")
    return report


def revisions(folder=RESULTS):
    """Keep recorded measurements tied to the sources that produced them."""
    pins = json.loads((folder / "revisions.json").read_text())
    if (not isinstance(pins, dict) or set(pins) != {"santa", "advent-of-code"}
            or not all(isinstance(sha, str) and re.fullmatch("[a-f0-9]{40}", sha)
                       for sha in pins.values())):
        raise ValueError("Expected full Santa and Advent of Code commit IDs")
    return pins


def number(value):
    n = float(value)
    if not math.isfinite(n) or n < 0:
        raise ValueError(f"Invalid benchmark reading {value}")
    return n


def cli_measurements(registry, folder=RESULTS):
    groups = {}
    for work in WORKLOADS:
        if work.name in WORK:
            groups[work.name] = {
                n: dict(source=work.source(n), answer=str(work.expected(n)), series={})
                for n in work.sizes(1, False)
            }
    expected = set(registry) | {"rudolph_native"}
    with (folder / "cli.csv").open() as stream:
        for row in csv.DictReader(stream):
            name, n = row["workload"], int(row["n"])
            if row["engine"] not in registry or n not in groups.get(name, {}):
                raise ValueError(f"Unknown benchmark row: {name} n={n}")
            case = groups[name][n]
            digest = hashlib.sha256(case["source"].encode()).hexdigest()
            if (digest, case["answer"]) != (row["source_sha256"], row["expected"]):
                raise ValueError(f"Benchmark changed since measurement: {name} n={n}")
            native = row["mode"] == "native"
            key = row["engine"] + ("_native" if native else "")
            if row["mode"] not in ("cli", "native") or key not in expected or key in case["series"]:
                raise ValueError(f"Duplicate or invalid measurement: {name}/{n}/{key}")
            values = case["series"][key] = {}
            for metric in ("cpu", "wall", "peak"):
                divisor = 1024 if metric == "peak" else 1
                samples = [number(row[f"{metric}_{i}"]) / divisor for i in (1, 2, 3)]
                values[metric] = dict(median=median(samples), trials=samples)
                if native and metric != "peak":
                    values[metric]["compile"] = number(row["compile_" + metric])
    if any(case["series"].keys() != expected for sizes in groups.values() for case in sizes.values()):
        raise ValueError("Missing engine, workload size or prebuilt result")
    return groups


def reversals(groups):
    """Count series where the larger input took less CPU time."""
    pairs = [(sizes[min(sizes)]["series"][key]["cpu"]["median"], sizes[max(sizes)]["series"][key]["cpu"]["median"])
             for sizes in groups.values() for key in sizes[min(sizes)]["series"]]
    return dict(count=sum(large < small for small, large in pairs), total=len(pairs))


UNSCORED = ("aoc2015_day04", "aoc2016_day05")
LEGACY = "aoc2020_day25"
OUTCOMES = {"ok": "Verified", "over": "Verified over budget", "timeout": "Timeout",
            "wrong": "Wrong answer", "error": "Execution error"}


def extra_study(registry, folder=RESULTS):
    """One separate observation per engine and long program. No medals."""
    observations = {}
    required = {(case, engine) for case in UNSCORED for engine in registry}
    with (folder / "extra.csv").open() as stream:
        for row in csv.DictReader(stream):
            pair = row["case"], row["engine"]
            if pair not in required or pair in observations or row["trial"] != "1":
                raise ValueError("Unexpected or duplicate unscored trial")
            if row["status"] not in OUTCOMES or int(row["rss_kib"]) < 0:
                raise ValueError("Invalid unscored trial")
            observations[pair] = dict(result=OUTCOMES[row["status"]], cpu=number(row["cpu"]),
                                      wall=number(row["wall"]), memory=int(row["rss_kib"]) / 1024)
    if observations.keys() != required:
        raise ValueError("Missing unscored trial")
    return [dict(day=f"{case[3:7]} / {case[-2:]}", path=f"{case[3:7]}/santa-lang/{case}.santa",
                 readings={engine: observations[case, engine] for engine in registry})
            for case in UNSCORED]


def puzzle_study(registry, folder=RESULTS):
    samples, retries = [], defaultdict(list)
    with (folder / "puzzles.csv").open() as stream:
        for row in csv.DictReader(stream):
            case, engine = row["case"], row["engine"]
            if not re.fullmatch(r"aoc\d{4}_day\d{2}(_\d+)?", case) or engine not in registry:
                raise ValueError("Unexpected puzzle or engine")
            trial = int(row["trial"])
            sample = dict(case=case, engine=engine, trial=trial, status=row["status"],
                          cpu=number(row["cpu"]), wall=number(row["wall"]), rss_kib=int(row["rss_kib"]))
            if sample["status"] not in OUTCOMES or sample["rss_kib"] < 0:
                raise ValueError(f"Invalid trial for {case}/{engine}")
            if trial <= 3:
                samples.append(sample)
            elif trial in (4, 5, 6):
                retries[case, engine].append(sample)
            else:
                raise ValueError("Unknown trial")
    programs = (folder / "programs.txt").read_text().splitlines()
    if set(programs).intersection((*UNSCORED, LEGACY)):
        raise ValueError("Unscored program in medal inventory")
    if not programs or programs != sorted({row["case"] for row in samples}):
        raise ValueError("Puzzle trials do not match the published program inventory")
    report = dict(launcher_sha=registry, repeat=3, samples=samples)
    scores = scorecard.score(report)
    groups = scorecard.index(report)
    if not retries.keys() <= groups.keys():
        raise ValueError("Retry without timed trials")

    def measure(case, engine):
        key = case, engine
        runs = groups[key]
        extra = sorted(retries.get(key, ()), key=lambda r: r["trial"])
        def finished(r):
            return r["status"] in ("ok", "over")

        if extra and (any(map(finished, runs)) or [r["trial"] for r in extra] != list(range(4, 4 + len(extra)))
                      or any(map(finished, extra[:-1]))):
            raise ValueError(f"Unexpected follow-up for {key}")
        stats = scorecard.distribution(runs)
        # A timeout leaves an answer unknown. A wrong answer or an engine
        # failure stays visible even if another trial produced the right value.
        statuses = {r["status"] for r in runs + extra}
        outcome = ("wrong" if "wrong" in statuses else "error" if "error" in statuses
                   else "verified" if any(map(finished, runs + extra)) else "timeout")
        stats.update(outcome=outcome, verified=outcome == "verified",
                     passes=sum(scorecard.meets([r], 12) for r in runs),
                     followup=extra[-1] if extra else None)
        return stats

    cases = []
    for case in sorted({r["case"] for r in samples}):
        values = {m: measure(case, m) for m in registry}
        year, day = case[3:].split("_day")
        cases.append(dict(day=f"{year} / {day.replace('_2', ' B')}", values=values,
                          path=f"{year}/santa-lang/{case}.santa",
                          silver=case not in scores["silver"]["misses"],
                          gold=case not in scores["gold"]["misses"],
                          verified=all(v["verified"] for v in values.values())))
    silver = [r for r in cases if r["silver"]]
    summary = {}
    for m in registry:
        medians = [r["values"][m]["median"] for r in silver]
        summary[m] = dict(verified=sum(r["values"][m]["verified"] for r in cases),
                          failures=sum(r["values"][m]["outcome"] in ("error", "wrong") for r in cases),
                          timeouts=sum(r["values"][m]["outcome"] == "timeout" for r in cases),
                          under=scores["under_12"][m],
                          cpu=median(t["cpu"] for t in medians),
                          wall=median(t["wall"] for t in medians),
                          total=sum(t["cpu"] for t in medians),
                          memory=median(t["rss_kib"] for t in medians) / 1024,
                          peak=max(r["values"][m]["peak_rss_kib"] for r in cases) / 1024)
    return dict(scores=scores, cases=cases, summary=summary, has_retries=bool(retries),
                both=sum(r["gold"] for r in silver),
                verified=sum(r["verified"] for r in cases))


def conformance(registry, folder=RESULTS):
    with (folder / "conformance.csv").open() as stream:
        records = list(csv.DictReader(stream))
    if len(records) != len(registry) or {r["engine"] for r in records} != set(registry):
        raise ValueError("Incomplete conformance snapshot")
    totals = {(int(r["automated"]), int(r["source"]), int(r["optimized"])) for r in records}
    if len(totals) != 1:
        raise ValueError("Mixed conformance snapshots")
    total, source, optimized = totals.pop()
    if not total >= source == optimized > 0:
        raise ValueError("Inconsistent Core totals")
    receipt = json.loads((folder / "verification.json").read_text())
    if (set(receipt["engines"]) != set(registry) or receipt["automated"]["count"] != total
            or receipt["core"]["count"] != source
            or not re.fullmatch("[a-f0-9]{40}", receipt["revision"])):
        raise ValueError("Conformance receipt does not match the published results")
    for engine, payload in receipt["engines"].items():
        validate_payload(engine, payload, revision=receipt["revision"])
    core = inventory("--profile", "core", "--core-api")
    automated = core | inventory("--profile", "cli", "--mock-aoc")
    if (receipt["automated"] != inventory_digest(automated)
            or receipt["core"] != inventory_digest(core)):
        raise ValueError("Conformance receipt has stale case IDs")
    return dict(total=f"{total:,}", core=f"{source:,}", revision=receipt["revision"])
