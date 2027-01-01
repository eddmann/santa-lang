"""Profile native allocator traffic separately from timing on Linux with glibc."""
import argparse
import json
import os
from pathlib import Path
import re
import tempfile

import run
import workloads
from scorecard import standard

ROOT = Path(__file__).resolve().parents[1]


def parse(stderr):
    text = re.sub(r"\x1b\[[0-9;]*m", "", stderr.decode(errors="replace"))
    summary = re.findall(r"heap total: (\d+), heap peak: (\d+)", text)
    if len(summary) != 1:
        raise ValueError("expected one glibc libmemusage summary for the runtime")
    totals = dict(native_bytes=int(summary[0][0]), native_peak_bytes=int(summary[0][1]))
    for name in ("malloc", "calloc", "realloc"):
        calls = re.findall(rf"^\s*{name}\|\s*(\d+)", text, flags=re.M)
        if len(calls) != 1:
            raise ValueError(f"missing or ambiguous {name} count")
        totals[name] = int(calls[0])
    return totals


def profile(engine, binary, workload, size, folder, timeout):
    source = folder / "sample.santa"
    source.write_text(workload.source(size))
    # The JVM, BEAM and Lisp launchers exec a different binary. Filter out the
    # shell and its helper processes, otherwise their summaries get mixed in.
    program = {"donner": "java", "prancer": "beam.smp", "comet": "comet"}.get(engine, binary.name)
    env = {k: v for k, v in os.environ.items() if not k.startswith("MEMUSAGE_")}
    env.update(LC_ALL="C", LD_PRELOAD="libmemusage.so", MEMUSAGE_PROG_NAME=program)
    _, stdout, stderr = run.execute([binary, "-o", "json", source], timeout, env=env)
    run.validate(stdout, workload.expected(size))
    return dict(engine=engine, suite=workload.suite, case=workload.name,
                n=size, **parse(stderr))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--implementations", type=Path, default=ROOT / "implementations")
    parser.add_argument("--engine", action="append")
    parser.add_argument("--case", action="append")
    parser.add_argument("--suite", action="append", choices=workloads.SUITES)
    parser.add_argument("--timeout", type=float, default=90)
    parser.add_argument("--report", type=Path, required=True)
    opts = parser.parse_args()
    engines = json.loads((opts.implementations / "engines.json").read_text())
    results = []
    try:
        selected = workloads.select(opts.suite, opts.case, False)
        with tempfile.TemporaryDirectory() as tmp:
            for engine in opts.engine or standard(engines):
                binary = opts.implementations / engine / engines[engine]["binary"]
                for w in selected:
                    results.append(profile(engine, binary, w, 4 * w.base,
                                           Path(tmp), opts.timeout))
                    print(engine, w.name, results[-1]["native_bytes"], flush=True)
    except (OSError, KeyError, ValueError) as exc:
        parser.error(str(exc))
    opts.report.write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    main()
