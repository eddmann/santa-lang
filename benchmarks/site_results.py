"""Refresh public measurements with the same runner used by make benchmark."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys

from scorecard import index, standard

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = json.loads((ROOT / "implementations/engines.json").read_text())
ENGINES = standard(REGISTRY)
WORK = ("range-map", "callback-map", "lazy-prefix", "dictionary", "aoc-2020-15")


def write(path, records):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=records[0], lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)


def measure(folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, engine in ENGINES.items():
        binary = Path("implementations") / name / engine["binary"]
        for native in ([False, True] if name == "rudolph" else [False]):
            label = name + ("-native" if native else "")
            subprocess.run([
                sys.executable, "benchmarks/run.py",
                *(arg for case in WORK for arg in ("--case", case)),
                "--repeat", "3", "--warmup", "1", "--rss",
                *(["--aot"] if native else []),
                "--label", name, "--report", folder / f"{label}.json", "--", binary,
            ], cwd=ROOT, check=True)


def programs(folder):
    records = []
    for label in [*ENGINES, "rudolph-native"]:
        name, _, mode = label.partition("-")
        report = json.loads((folder / f"{label}.json").read_text())
        if (report["label"] != name or report["aot"] != bool(mode)
                or report["warmup"] != 1 or report["repeat"] != 3
                or report["batch"] or not report["rss"] or report["stress"]):
            raise ValueError(f"Unexpected mode for {label}")
        if len(report["results"]) != 2 * len(WORK):
            raise ValueError(f"Expected both sizes of every workload for {label}")
        for case in report["results"]:
            if "error" in case or len(case["runs"]) != 3 or case["name"] not in WORK:
                raise ValueError(f"Incomplete measurement for {label} {case['id']}")
            row = dict(engine=name, mode=mode or "cli", workload=case["name"],
                       n=case["n"], expected=case["expected"], source_sha256=case["source_sha256"])
            for metric in ("cpu", "wall", "peak"):
                for i, run in enumerate(case["runs"], 1):
                    row[f"{metric}_{i}"] = (round(run["peak_mib"] * 1024) if metric == "peak"
                                            else round(run[metric + "_ms"], 6))
            for metric in ("cpu", "wall"):
                row["compile_" + metric] = round(case["compile"][metric + "_ms"], 6) if mode else ""
            records.append(row)
    return records


def puzzles(folder):
    """Only export timings and status. Keep answers, paths and inputs local."""
    data = json.loads((folder / "cold.json").read_text())
    if data["repeat"] != 3 or data["budget"] != 12 or set(data["launcher_sha"]) != set(ENGINES):
        raise ValueError("Expected three cold trials for every engine at a 12s budget")
    groups = index(data)
    records = []
    for (case, engine), trials in sorted(groups.items()):
        for r in trials:
            records.append({k: r[k] for k in ("case", "engine", "trial", "status", "cpu", "wall", "rss_kib")})
    if data.get("scored_only"):
        return records
    tables = ["followups.csv", "extended.csv"]
    if (folder / "additional.csv").is_file():
        tables.append("additional.csv")
    for trial, filename in enumerate(tables, 4):
        with (folder / filename).open() as stream:
            for r in csv.DictReader(stream):
                records.append({k: r[k] if k != "trial" else trial for k in records[0]})
    return records


def extra(path):
    """Export only the two long-running programs, separately from medals."""
    data = json.loads(path.read_text())
    if data["repeat"] != 1 or data["budget"] != 12 or set(data["launcher_sha"]) != set(ENGINES):
        raise ValueError("Expected one 12s observation per engine")
    groups = index(data)
    if {k for k, _ in groups} != {"aoc2015_day04", "aoc2016_day05"}:
        raise ValueError("Unexpected unscored puzzle inventory")
    records = []
    for _, (row,) in sorted(groups.items()):
        if row["status"] not in {"ok", "over", "wrong", "error", "timeout"}:
            raise ValueError("Invalid unscored run")
        records.append({k: row[k] for k in ("case", "engine", "trial", "status", "cpu", "wall", "rss_kib")})
    return records


def inventory(*args):
    raw = subprocess.check_output(
        [sys.executable, "conformance/run.py", "--dump", *args], cwd=ROOT
    )
    return {json.loads(line)["id"] for line in raw.splitlines()}


def required_payload(engine):
    """Files that must be identified even if every report omitted the same one."""
    binary = Path("implementations") / engine / REGISTRY[engine]["binary"]
    if engine == "comet":
        extra = ["build/comet", "santa-core", "santa-transport"]
    elif engine == "blitzen":
        extra = ["santa-core", "santa-transport", "main.rkt", "core.rkt", "tests/suite",
                 "tests/server.rkt", "tests/client.c", "tests/transport.rkt",
                 "collects/santa/private/unicode.rktd", "compiled/main_rkt.zo"]
    elif engine == "donner":
        extra = ["build/donner.jar", "build/test-classes/donner/Worker.class",
                 "build/test-classes/donner/Adapter.class"]
    elif engine == "prancer":
        extra = ["ebin/santa.beam", "ebin/santa_bridge.beam", "_build/bridge"]
    else:
        extra = ["santa-core", "santa-mock" if engine == "cupid" else "santa-transport"]
    required = {str(binary), *(str(binary.parent / name) for name in extra)}
    if engine == "dasher":
        required.update(str(binary.parent / name) for name in ("dasher.wasm", "standard.santa", "arguments.txt"))
        required.update(str(binary.parent.parent / "host" / name) for name in ("main.cjs", "cli.cjs", "bridge.js"))
    if engine == "blitzen":
        required.update(("stdlib/arguments.txt", "stdlib/standard.santa"))
    return required


def validate_payload(engine, payload, *, revision=None):
    required = required_payload(engine)
    # Only the archived receipt predates the BEAM engine rename. Its hashes
    # describe files at that checkout and must retain the original paths.
    if engine == "prancer" and revision == "869920fe166d011c260c272118c0d9b09c42da4b":
        required = {p.replace("implementations/prancer/", "implementations/olive/") for p in required}
    if (not isinstance(payload, dict) or not required <= payload.keys()
            or any(not isinstance(v, str) or len(v) != 64 or set(v) - set("0123456789abcdef")
                   for v in payload.values())):
        raise ValueError(f"Missing or invalid runtime for {engine}")


def inventory_digest(ids):
    return dict(count=len(ids), ids_sha256=hashlib.sha256(
        ("\n".join(sorted(ids)) + "\n").encode()).hexdigest())


def require_passes(report, engine, mode, revision, expected, runtime=None):
    ids = report["results"]
    payload = report.get("runtime_sha256", {})
    if (not ids or set(ids) != expected or report["inconclusive"]
            or any(result is not None for result in ids.values())
            or report.get("implementation_revision") != revision
            or report.get("engine") != engine or report.get("library_mode") != mode):
        raise ValueError(f"Incomplete or mismatched {engine} {mode} report")
    validate_payload(engine, payload)
    if runtime is not None and runtime != payload:
        raise ValueError(f"Inconsistent runtime for {engine}")
    return payload


def checks(folder, *, revision=None, receipt=None, previews=False):
    if revision is None:
        revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    if len(revision) != 40 or set(revision) - set("0123456789abcdef"):
        raise ValueError("Supply a complete Git revision")
    cli = inventory("--profile", "cli")
    transport = inventory("--profile", "cli", "--mock-aoc") - cli
    core = inventory("--profile", "core", "--core-api")
    api = core - cli
    complete = cli | core | transport
    records = []
    metadata = {"revision": revision, "engines": {}}
    for name in REGISTRY if previews else ENGINES:
        paths = [
            ("conformance", "cli", cli | transport if name == "prancer" else cli, "optimized"),
            ("conformance", "core-api", api, "optimized"),
            ("compare-core", "core-source", core, "source"),
            ("compare-core", "core-optimized", core, "optimized"),
        ]
        if name != "prancer":
            paths.append(("conformance", "transport", transport, "optimized"))
        runtime = None
        for group, label, expected, mode in paths:
            path = folder / group / name / (label + ".json")
            report = json.loads(path.read_text())
            # The two adapters legitimately select a subset. Require their exact IDs.
            if report.get("filtered") and label not in ("core-api", "transport"):
                raise ValueError(f"Filtered run: {path}")
            runtime = require_passes(report, name, mode, revision, expected, runtime)
        metadata["engines"][name] = runtime
        records.append(dict(engine=name, automated=len(complete), source=len(core), optimized=len(core)))
    for key, ids in (("automated", complete), ("core", core)):
        metadata[key] = inventory_digest(ids)
    if receipt:
        receipt.parent.mkdir(parents=True, exist_ok=True)
        receipt.write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")
    return records


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--measure", action="store_true")
    parser.add_argument("--reports", type=Path, help="Import existing public benchmark reports")
    parser.add_argument("--puzzles", type=Path, help="Import a complete cold study with its retry tables")
    parser.add_argument("--extra", type=Path, help="Import the separate one-trial corpus report")
    parser.add_argument("--revision", help="Full Git revision of an archived comparison (default HEAD)")
    parser.add_argument("--checks", type=Path, help="Import conformance and compare-core from a build directory")
    parser.add_argument("--include-previews", action="store_true", help="Also require preview engine reports in --checks")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.include_previews and not args.checks:
        parser.error("--include-previews applies to --checks")
    if args.output is None:
        args.output = ROOT / ("build/verified" if args.include_previews else "benchmarks/results")
    if args.measure:
        if args.reports:
            parser.error("choose --measure or --reports")
        args.reports = ROOT / "build/site-results"
        measure(args.reports)
    if not any((args.reports, args.puzzles, args.extra, args.checks)):
        parser.error("select an input")
    for src, build, filename in [(args.reports, programs, "cli.csv"), (args.puzzles, puzzles, "puzzles.csv"),
                                 (args.extra, extra, "extra.csv"), (args.checks, checks, "conformance.csv")]:
        if src:
            if build is checks:
                rows = checks(src, revision=args.revision, receipt=args.output / "verification.json",
                              previews=args.include_previews)
            else:
                rows = build(src)
            write(args.output / filename, rows)
