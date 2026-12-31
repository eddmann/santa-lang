# Santa 2.0 measurements

[Santa 5b652652](https://github.com/eddmann/santa-lang/tree/5b652652a4073c5304793212bd720996c96356dc)
ran the programs at [Advent of Code de1bd244](https://github.com/eddmann/advent-of-code/tree/de1bd2446ef5e933d5792524bc2b3a409813a884).
[revisions.json](revisions.json) supplies these links to the website.
All five engines used the same inputs within each comparison.

The shared Linux x86-64 host had a four-CPU quota. The toolchains were
OCaml 5.3.0, Rust 1.85.1, LLVM 19, Java 25 and Erlang/OTP 27. CPU time
includes user and system time of the CLI and children it waited for.
Elapsed time includes scheduling delays. The [C launcher](../peak.c) uses
Linux wait4 to record peak resident memory in KiB, excluding the Python
driver. Peaks from separate processes are never added together.

## Public programs

[cli.csv](cli.csv) covers five workloads at two sizes. Five series start
the CLI from source. The sixth runs a prebuilt Rudolph executable and
records compilation separately. Each measurement starts a fresh process.
All 180 measured results and 60 warmups matched the expected answers.

Each row records three CPU and elapsed times in milliseconds and three
peak RSS readings. The website displays medians and lets you inspect all
three trials. We measured one public command at a time on a single logical
CPU. In 8 of 30 comparisons, the larger input took less median CPU time.
Startup and machine load affect short programs. Repeat on your own hardware
before drawing conclusions from small differences.

After building all engines on Linux with a C compiler available, run

```sh
python3 benchmarks/site_results.py --measure --output build/comparison
```

Raw reports stay in `build/site-results/`. After review, use
`--reports build/site-results` without the output override to update the CSV.

## Whole programs

[puzzles.csv](puzzles.csv) contains CPU seconds, elapsed seconds and peak
RSS in KiB. Three shuffled rounds timed the same 156 files listed in
[programs.txt](programs.txt), including two solutions for Rope Bridge.
The inventory excludes 2015 Day 4, 2016 Day 5 and the Santa 1.x program
for 2020 Day 25. Each fresh invocation ran in its source directory.
Three workers used one logical CPU each. Other verification jobs ran on
the same host. Compare broad magnitudes and allow for variation near the
thresholds. The previous snapshot used different engine and puzzle
sources, a different worker count and a memory measurement that included
the Python driver's resident size.

The SHA-256 digest of the 156 source checksums is `83b0a2409eab04703f8831209a43f6fa96621b3bb4137ff07417d30419a8191a`.
Sort the repository-relative program paths, emit one `sha256sum` line
per file with two spaces before the path and an LF terminator, then hash
that list. The repository contains no private input or answer manifest.

- Silver requires three correct runs under 12 CPU seconds on each of
  the five engines. Gold requires all three Rudolph runs under 5 CPU
  seconds. The snapshot has **150 Silver, 152 Gold and 148 meeting both**.
- Of 2,340 scored trials, 2,306 finished within the budget, five completed
  with the correct answers over budget and 29 timed out. Linux CPU limit
  enforcement can lag. A timeout has no verified answer. A group missing a
  completed run has no median.
- Nine engine and program pairs still needed an answer after scoring.
  Further trials used budgets of 60, 120 and 300 CPU seconds, stopping at
  the first completed result per pair. The 13 follow-ups leave the scores
  unchanged. **All 780 pairs produced the expected answers** at least once.

See [the study instructions](../README.md#repeat-the-website-puzzle-study)
for the private manifest format, worker selection and retry procedure.

## Conformance

[conformance.csv](conformance.csv) records 6,021 automated cases per engine.
Each Core column covers the same 5,084 cases, once with the Santa library
and once with optimisations. The automated total counts each ID once.
[verification.json](verification.json) records the tested revision,
case ID digests and hashes of the executable and runtime payloads.

Run `make conformance IMPL=all` and `make compare-core IMPL=all`, then
`python3 benchmarks/site_results.py --checks build`. The Donner source
comparison was repeated with a 240-second per-case deadline after two
deep List cases exceeded the initial 45 seconds.

We also reviewed the 22 text outputs per engine flagged for presentation.
Both help forms matched, each version named the engine and 2.0.0, test
totals agreed and partial results appeared in order before an error.
These checks add no extra cases to the automated total.
