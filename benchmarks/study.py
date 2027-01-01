"""Repeat the cold puzzle comparison and its independent correctness retries."""
import argparse
import csv
import json
import multiprocessing
import os
from pathlib import Path
import random
from tempfile import TemporaryDirectory

import corpus
from scorecard import standard

RETRIES = ((60, "followups.csv"), (120, "extended.csv"), (300, "additional.csv"))
COLUMNS = ("case", "engine", "trial", "status", "cpu", "wall", "rss_kib")


def schedule(names, engines):
    """Deterministic submission order, independent of worker completion order."""
    for trial in (1, 2, 3):
        batch = [(k, e, trial, 12) for k in sorted(names) for e in sorted(engines)]
        random.Random(20 + trial).shuffle(batch)
        yield from batch


def outstanding(rows):
    pairs = {(row["case"], row["engine"]) for row in rows}
    for row in rows:
        if row["status"] in ("ok", "over"):
            pairs.discard((row["case"], row["engine"]))
        elif row["status"] != "timeout":
            raise ValueError(f"Invalid result for {row['case']}/{row['engine']}: {row['status']}")
    return sorted(pairs)


def pin(cpus):
    os.sched_setaffinity(0, {cpus.get()})


def measure(job):
    (case, engine, trial, budget), launcher, binary, source, expected = job
    result = corpus.measure(launcher, binary, source, expected, budget)
    print(case, engine, trial, result["status"], round(result["cpu"], 3), flush=True)
    return dict(case=case, engine=engine, trial=trial, budget=budget, **result)


def study(run, folder, names, engines, metadata, *, scored_only=False):
    rows = run(schedule(names, engines))
    pending = outstanding(rows)
    data = dict(mode="cold", repeat=3, budget=12, scored_only=scored_only, samples=rows, **metadata)
    (folder / "cold.json").write_text(json.dumps(data) + "\n")
    if scored_only:
        return pending
    for trial, (limit, name) in enumerate(RETRIES, 4):
        retries = run((case, engine, trial, limit) for case, engine in pending)
        pending = outstanding(retries)
        with (folder / name).open("w", newline="") as output:
            writer = csv.DictWriter(output, COLUMNS, extrasaction="ignore", lineterminator="\n")
            writer.writeheader()
            writer.writerows(retries)
    return pending


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--workers", type=int, default=1)
    parser.add_argument("--scored-only", action="store_true",
                        help="record the three scored rounds and report outstanding timeouts without longer retries")
    args = parser.parse_args()
    allowed = sorted(os.sched_getaffinity(0))
    if not 1 <= args.workers <= len(allowed):
        parser.error("Select one worker per available CPU or fewer")
    root = args.directory.resolve()
    raw = args.manifest.read_bytes()
    cases = json.loads(raw)
    corpus.validate(root, cases)
    impl = corpus.ROOT / "implementations"
    config = json.loads((impl / "engines.json").read_text())
    binaries = {k: impl / k / v["binary"] for k, v in standard(config).items()}
    digests = {k: corpus.digest(p.read_bytes()) for k, p in binaries.items()}
    metadata = dict(launcher_sha=digests, manifest_sha=corpus.digest(raw), workers=args.workers)
    args.output.mkdir(parents=True, exist_ok=False)
    with TemporaryDirectory() as directory:
        launcher = corpus.build_launcher(directory)
        cpus = multiprocessing.Queue()
        for cpu in allowed[:args.workers]:
            cpus.put(cpu)
        with multiprocessing.Pool(args.workers, initializer=pin, initargs=(cpus,)) as pool:
            def run(tasks):
                jobs = ((job, launcher, binaries[job[1]], root / cases[job[0]]["path"],
                         cases[job[0]]["expected"]) for job in tasks)
                return list(pool.imap(measure, jobs))

            pending = study(run, args.output, cases, binaries, metadata, scored_only=args.scored_only)
    if pending:
        raise SystemExit(f"Unconfirmed answers: {pending}")


if __name__ == "__main__":
    main()
