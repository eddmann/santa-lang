"""Publish a one-trial comparison from private per-engine cold reports."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
from statistics import median

from scorecard import index
from site_results import REGISTRY, ROOT, write

# Each command starts this launcher. Some launchers then load another image.
IMAGES = {
    "comet": ("build/comet",),
    "donner": ("build/donner.jar",),
    "prancer": ("tools/launch", "ebin/santa*.beam", "ebin/arguments.txt"),
    "blitzen": ("compiled/main_rkt.zo", "collects/santa/private/compiled/*.zo",
                "collects/santa/private/unicode.rktd", "../../stdlib/arguments.txt", "../../stdlib/standard.santa"),
    "dasher": ("host/main.cjs", "host/bridge.js", "host/cli.cjs",
               "build/dasher.wasm", "build/arguments.txt", "build/standard.santa"),
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def runtime_id(engine, folder):
    """Hash sorted runtime paths and bytes, independent of the checkout location."""
    paths = {REGISTRY[engine]["binary"]}
    for pattern in IMAGES.get(engine, ()):
        files = {file.relative_to(folder).as_posix() for file in folder.glob(pattern)}
        if not files:
            raise ValueError(f"Missing {engine} payload {pattern}")
        paths.update(files)
    return digest("".join(f"{digest((folder / p).read_bytes())}  {p}\n" for p in sorted(paths)).encode())


def public_rows(data, engine, cases, manifest_sha, launcher_sha):
    """Allow only known case names and measurements onto the public site."""
    if (data["mode"] != "cold" or data["repeat"] != 1 or data["budget"] != 12
            or data["launcher_sha"] != {engine: launcher_sha} or data["manifest_sha"] != manifest_sha):
        raise ValueError(f"Mismatched cold report for {engine}")
    groups = index(data)
    if {k for k, _ in groups} != cases:
        raise ValueError(f"Incomplete inventory for {engine}")
    rows = []
    for (case, _), (row,) in sorted(groups.items()):
        status = row["status"]
        if status not in {"ok", "over", "timeout", "wall", "wrong", "error"}:
            raise ValueError(f"Unknown outcome for {engine}")
        if status in ("ok", "over"):
            status = "ok" if row["cpu"] < 12 else "over"
            if not row["rss_kib"]:
                raise ValueError(f"Missing peak RSS for {case} on {engine}")
        rows.append(dict(engine=engine, case=case, status=status, cpu_ms=round(row["cpu"] * 1000, 3),
                         elapsed_ms=round(row["wall"] * 1000, 3), peak_kib=row["rss_kib"]))
    return rows


def summary(rows):
    shared = set.intersection(*({r["case"] for r in values if r["status"] == "ok"}
                                for values in rows.values()))
    engines = {}
    for engine, values in rows.items():
        common = [r for r in values if r["case"] in shared]
        counts = Counter(r["status"] for r in values)
        engines[engine] = dict(
            ok=counts["ok"], timeout=counts["timeout"] + counts["wall"], over=counts["over"],
            error=counts["error"] + counts["wrong"],
            cpu_ms=round(median(r["cpu_ms"] for r in common), 3) if shared else None,
            rss_mib=round(median(r["peak_kib"] for r in common) / 1024, 2) if shared else None,
        )
    return dict(shared=len(shared), engines=engines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("reports", type=Path)
    parser.add_argument("--santa", required=True, help="Full Santa runtime revision")
    parser.add_argument("--aoc", required=True, help="Full AoC source revision")
    parser.add_argument("--implementations", type=Path, default=ROOT / "implementations")
    parser.add_argument("--output", type=Path, default=ROOT / "build/comparison")
    args = parser.parse_args()
    for name, revision in (("Santa", args.santa), ("AoC", args.aoc)):
        if not re.fullmatch("[a-f0-9]{40}", revision):
            parser.error(f"supply the complete {name} revision")
    manifest = args.manifest.read_bytes()
    cases = json.loads(manifest)
    expected = set((ROOT / "benchmarks/results/programs.txt").read_text().splitlines())
    expected.update(("aoc2015_day04", "aoc2016_day05"))
    if set(cases) != expected:
        parser.error("expected the published study inventory plus both long programs")
    source_sha = digest("".join(f'{cases[k]["sha"]}  {k}\n' for k in sorted(cases)).encode())
    rows, runtime = {}, {}
    for engine, meta in REGISTRY.items():
        folder = args.implementations / engine
        data = json.loads((args.reports / f"{engine}.json").read_text())
        rows[engine] = public_rows(data, engine, expected, digest(manifest),
                                   digest((folder / meta["binary"]).read_bytes()))
        runtime[engine] = runtime_id(engine, folder)
    result = dict(programs=len(cases), parts=sum(len(v["expected"]) for v in cases.values()),
                  santa=args.santa, aoc=args.aoc, trials=1, budget=12, **summary(rows),
                  source_sha256=source_sha, runtime_sha256=runtime)
    write(args.output / "candidate.csv", [r for values in rows.values() for r in values])
    (args.output / "candidate.json").write_text(json.dumps(result, indent=2) + "\n")
    return int(any(v["error"] for v in result["engines"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
