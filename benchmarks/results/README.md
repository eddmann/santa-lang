# Santa 2.0 measurements

The website shows two different experiments. All five engines used the same
source within each comparison. The public programs are small enough to try
in the playground. The whole-puzzle study measures complete CLI commands.

## Public programs

[cli.csv](cli.csv) covers five public workloads at two sizes on Cupid, Dancer,
Rudolph, Donner and Olive. A sixth series reuses a compiled Rudolph executable.
All 180 timed answers and the warmup answers were checked. The program text,
size and expected answer come from the benchmark workload definitions.

Each row gives three CPU and elapsed times in milliseconds and three peak
resident sizes in KiB, paired by trial. The chart uses their medians. The last
two columns record one separate compilation for each prebuilt executable.
The Linux wait4 launcher measures the resident high-water mark. Compiler
children can contribute to the peak. Memory is not summed across processes.

The measured Santa source tree is recorded in commit `eeb7fa1a10abe623f150177c2a9b3134cdc53afe`. The local
toolchains were OCaml 5.3.0, Rust 1.85.1, LLVM 19, Java 25 and Erlang/OTP 27.
The host ran Linux x86-64 with a shared quota of four CPUs. We measured one
public command at a time with a 180-second deadline while other tests ran.

**These times are from an earlier build.** Every engine's optimisations have changed
since `eeb7fa1`, so both timing studies need to be repeated.

**These times are noisy.** In 16 of the 30 engine and workload pairs, the median
CPU time is lower for the input four times larger. In 23 of the 60 rows, the
slowest trial used at least twice the CPU of the fastest, and up to 9.6 times.
Elapsed times include scheduling delays as well. Each engine ran all its
workloads before the next one started, so a busy spell counts against a single
engine. Compare orders of magnitude, and measure again on an idle host before
you rank engines. The memory columns come from the small C launcher and vary
much less.

After building all five engines, run from the repository root on Linux with
Python 3.10+, a C compiler and the engine toolchains on your path.

```sh
python3 benchmarks/site_results.py --measure --output build/comparison
```

The raw reports remain in `build/site-results/`. To refresh the tracked
snapshot after reviewing them, pass `--reports build/site-results` without
the output override. The site build validates the source digests, answers,
sizes and engine coverage.

## Whole programs

[puzzles.csv](puzzles.csv) contains CPU seconds, elapsed seconds and peak RSS
in KiB. Three shuffled rounds covered 156 files, including two solutions to
the same puzzle. The timed set omits 2015 Day 4, 2016 Day 5 and the
legacy 2020 Day 25 file. Three migrated programs have only slow tests.
The study includes one of those three, 2016 Day 14, because it measures
the puzzle command separately from the test runner.
Each CLI invocation ran from its source directory on one logical CPU. Four
workers shared the host with other builds and checks. Elapsed times include
scheduling delays and should only be compared within this experiment.
The same load affected CPU times. Of the 780 engine and program pairs, 23
finished under 12 CPU seconds in some trials and missed it in others, so a
few Silver and Gold results could change in a quiet repeat.
The benchmark used local inputs.

[corpus.py](../corpus.py) runs one program at a time, so this snapshot comes from
merged reports. The repository has no step that merges several reports or builds
the retry tables, and the committed tools alone cannot repeat the study as it
was run. For a comparable new one, make a single serial run over the whole corpus.

**Peak RSS has a floor of 16,260 or 16,464 KiB.** The study started each engine
directly from Python, and Linux counted Python's resident memory in the reading.
Most Cupid and Dancer trials show exactly one of those two values, so read
them as upper bounds. The website marks them with “≤”. `corpus.py` has since
moved to the C launcher that the public programs use, so a new study will not
have this floor. Do not mix readings from the two.

[programs.txt](programs.txt) lists the 156 timed programs from the Santa 2.0
Advent of Code branch. The website checks results against that list. The SHA-256
digest of the 156 source checksums is `f67ad642b6fed6a4ec3dd81b63b6d01d4e59ca31322e18e0ae6a7d61a9e06e6a`.
To reproduce it, sort the repository-relative program paths, emit one
`sha256sum` line per file with two spaces before the path and an LF terminator,
then hash that list. Inputs and puzzle answers stay out of the results.

- Trials 1–3 count toward Silver and Gold. Silver requires every run on every
  engine to return the correct answers under 12 CPU seconds. Gold requires all
  three Rudolph runs under 5 CPU seconds. Each completed run was verified
  against the expected answers for all declared parts.
- An `over` row completed correctly after the budget. A `timeout` was
  interrupted and has no final answer. Limit enforcement can lag. Incomplete
  groups have no median. Their peak still shows the memory reached before the
  interruption, subject to the floor above.
- The main run also imposed a 90-second wall limit. A process interrupted
  after consuming its CPU budget counts as a timeout even if the wall limit
  stopped it first. A completed run above the target still counts as over.
- Trial 4 allows 60 CPU seconds for unconfirmed pairs. Trial 5 allows 120 CPU
  seconds for any still unresolved. Trial 6 raises the limit to 300 CPU seconds.
  These checks never change the scores. Limits use Linux RLIMIT_CPU and
  enforcement can lag substantially on a shared host. The table records
  measured consumption, including any overrun.

The benchmark guide describes how to run your own local corpus. To refresh
the puzzle snapshot, `--puzzles DIRECTORY` reads a three-trial `cold.json`
report plus `followups.csv`, `extended.csv` and the optional `additional.csv`
for the three retry budgets.

## Conformance

[conformance.csv](conformance.csv) summarises the five saved automated suite
reports. The two Core columns count the same cases with the Santa source
library and native optimisations. Each case counts once in the automated total.
Run `make conformance IMPL=all` and `make compare-core IMPL=all` in a clean
build directory, then `python3 benchmarks/site_results.py --checks build`.

[verification.json](verification.json) records the engine revision, digests of
the selected case IDs and hashes of the executables and runtime files.
The 13 text presentations per engine received a separate review against the
binaries of revision eeb7fa1. Their output is unchanged in this snapshot, and two
cases added since are checked automatically. Both help forms agreed, all version forms named the engine and
2.0.0, script output preserved quoting and line order, and the two parts
appeared in order. Pass, skip and failure summaries agreed with their totals.
The division error went to stderr with a location and a top-level frame.
This review adds no extra cases to the automated total.

In this snapshot, 780 of 780 engine and program pairs returned every
expected answer at least once across the three scored trials and 24
follow-up runs. No completed run returned an incorrect answer.
