"""Evaluate the local Advent of Code targets and compare matched measurements."""

import argparse
from collections import Counter, defaultdict
import json
import math
from pathlib import Path
from statistics import median


def standard(engines):
    """Keep opt-in previews out of the default study and published scorecard."""
    return {name: spec for name, spec in engines.items() if not spec.get("preview")}


REGISTRY = Path(__file__).resolve().parents[1] / "implementations/engines.json"
FLEET = frozenset(standard(json.loads(REGISTRY.read_text())))
METRICS = ("cpu", "wall", "rss_kib")


def index(report):
    """Reject incomplete or duplicated sample grids instead of hiding misses."""
    if report.get("mode", "cold") != "cold" or report.get("batch"):
        raise ValueError("whole-program targets require cold CLI measurements")
    data = defaultdict(dict)
    trials = set(range(1, report["repeat"] + 1))
    engines = set(report["launcher_sha"])
    for row in report["samples"]:
        key = row["case"], row["engine"]
        trial = row["trial"]
        if trial in data[key]:
            raise ValueError(f"duplicate trial {trial} for {key}")
        for metric in METRICS:
            value = row[metric]
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise ValueError(f"invalid {metric} for {key}")
        data[key][trial] = row
    cases = {case for case, engine in data}
    if not cases or not engines or not trials:
        raise ValueError("empty report")
    if set(data) != {(case, engine) for case in cases for engine in engines}:
        raise ValueError("incomplete case and engine grid")
    if any(set(group) != trials for group in data.values()):
        raise ValueError("incomplete trials")
    return {k: list(group.values()) for k, group in data.items()}


def meets(rows, seconds):
    return all(r["status"] in ("ok", "over") and r["cpu"] < seconds for r in rows)


def distribution(rows):
    """Keep peak memory and failures visible, even for censored groups."""
    complete = [r for r in rows if r["status"] in ("ok", "over")]
    result = {
        "trials": len(rows),
        "statuses": dict(sorted(Counter(r["status"] for r in rows).items())),
        "peak_rss_kib": max(r["rss_kib"] for r in rows),
        "median": None,
        "worst": None,
    }
    if len(complete) == len(rows):
        result["median"] = {m: median(r[m] for r in rows) for m in METRICS}
        result["worst"] = {m: max(r[m] for r in rows) for m in ("cpu", "wall")}
    return result


def score(report, *, details=False):
    groups = index(report)
    cases = sorted({case for case, _ in groups})
    engines = sorted(report["launcher_sha"])
    under = {m: {k for k in cases if meets(groups[k, m], 12)} for m in engines}
    result = {"programs": len(cases), "trials": report["repeat"],
              "under_12": {m: len(under[m]) for m in engines},
              "under_12_on_any_selected": len(set.union(*under.values())),
              "silver": None, "gold": None}
    if FLEET.issubset(engines):
        solved = set.intersection(*(under[m] for m in FLEET))
        result["silver"] = {"passed": len(solved), "misses": sorted(set(cases) - solved)}
    if "rudolph" in engines:
        misses = [k for k in cases if not meets(groups[k, "rudolph"], 5)]
        result["gold"] = {"passed": len(cases) - len(misses), "misses": misses}
    if details:
        result["measurements"] = {
            k: {m: distribution(groups[k, m]) for m in engines} for k in cases
        }
    return result


def compare(before, after):
    for key in ("manifest_sha", "budget", "repeat"):
        if before[key] != after[key]:
            raise ValueError(f"mismatched {key}")
    old, new = index(before), index(after)
    if old.keys() != new.keys():
        raise ValueError("selected programs or engines differ")
    result = {}
    for engine in sorted(after["launcher_sha"]):
        keys = sorted(k for k in old if k[1] == engine)
        previous = {k for k in keys if meets(old[k], 12)}
        current = {k for k in keys if meets(new[k], 12)}
        common = sorted(previous & current)
        item = {
            "matched": len(common),
            "gained": sorted(k[0] for k in current - previous),
            "lost": sorted(k[0] for k in previous - current),
        }
        for label, samples in (("before", old), ("after", new)):
            item[label] = {
                metric: median(median(r[metric] for r in samples[k]) for k in common)
                if common else None for metric in METRICS
            }
        result[engine] = item
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--details", action="store_true",
                        help="include per-program medians, worst times, peak RSS and statuses")
    args = parser.parse_args()
    try:
        report = json.loads(args.report.read_text())
        result = score(report, details=args.details)
        if args.baseline:
            baseline = json.loads(args.baseline.read_text())
            result["comparison"] = compare(baseline, report)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
        parser.error(f"invalid corpus report: {exc}")
    text = json.dumps(result, indent=2)
    if args.output:
        args.output.write_text(text + "\n")
    else:
        print(text)


if __name__ == "__main__":
    main()
