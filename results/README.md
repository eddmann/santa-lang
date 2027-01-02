# Santa 2.0 measurements

## Nine-engine cold comparison

[candidate.csv](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/candidate.csv) records one launch for each of 158 programs
on all nine desktop engines at Santa
[`0ea69d0`](https://github.com/eddmann/santa-lang/tree/0ea69d0b561c6a42aadb879671164ead19f4d47a).
[candidate.json](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/candidate.json) compares
the medians of CPU time and peak resident memory on exactly the programs
that returned the expected answers in under 12 CPU seconds on every engine.
The [312 puzzle parts](https://github.com/eddmann/advent-of-code/tree/9cb6b4249b2c67750ec257ea3061e76abb40995f)
come from the same sources as the medal study and its two additional
long programs. No 1.x programs are included.

**114 of 158 programs** finished within budget on all nine engines.
Counting correct late returns, 117 finished on all nine and 156 on at
least one. Only 2016 Days 5 and 14 timed out everywhere.

Of 1,422 launches, 1,300 matched the expected answers within budget and
11 matched after the cutoff. There were 108 CPU timeouts and three
elapsed-time limits. Each of those three had already consumed more
than 12 CPU seconds. No program returned a wrong answer or execution
error.

The Linux x86-64 worker had a four-CPU quota. The tools were OCaml
5.3.0, Rust 1.85.1, LLVM 19, Java 25, Erlang/OTP 27, SBCL 2.5.2, GCC
14.2, Racket 8.16 CS and Node.js 24.22.3. Up to three puzzle workers
each used one logical CPU alongside other verification jobs. Elapsed times
include waiting. A timeout leaves correctness unresolved. `over` means a
correct answer at or above the CPU threshold. CPU limits can fire late.
`wall` records the separate elapsed-time guard. Any `error` or `wrong`
result requires investigation. The full table includes observed peaks
for interrupted processes, but only common successful runs contribute
to the medians. One trial cannot establish Silver or Gold.

[Reproduction instructions](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/README.md#repeat-the-nine-engine-comparison)
cover the inputs and commands. The exporter hashes the sorted launchers and
runtime files listed in [candidate.py](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/candidate.py), plus an aggregate
of program source checksums by case ID. No puzzle input, answer or private
manifest is published.

## Archived seven-engine study

The seven standard engines at Santa `869920fe166d011c260c272118c0d9b09c42da4b` ran
[these Advent of Code solutions](https://github.com/eddmann/advent-of-code/tree/9cb6b4249b2c67750ec257ea3061e76abb40995f).
The archived Santa hash identifies a local revision. All measured puzzle
sources match the original AoC revision `6a3c899200952eb17dada7730f0f8ede67ead66d`
byte for byte. The BEAM series
uses its current name, Prancer, throughout the tables. Its historical
name was Olive. The receipt preserves the original file paths and checksums.
[revisions.json](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/revisions.json) pins both checkouts. Comet used SBCL on
Linux. Vixen ran as a Linux process. The timings do not predict ESP32-S3
performance. Interpreting Santa is hosted and has a [separate comparison](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/experiments.md).

The shared Linux x86-64 host had a four-CPU quota. The toolchains were
OCaml 5.3.0, Rust 1.85.1, LLVM 19, Java 25, Erlang/OTP 27, SBCL 2.5.2 and
GCC 14.2. CPU time includes user and system time of the CLI and children
it waited for. Elapsed time includes scheduling delays. The [C launcher](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/peak.c)
uses Linux wait4 to record peak resident memory in KiB, excluding the Python
driver. Peaks from separate processes are never added together.

### Public programs

[cli.csv](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/cli.csv) covers five workloads at two sizes. Seven series start
the CLI from source. The eighth runs a prebuilt Rudolph executable and
records compilation separately. Each measurement starts a fresh process.
All 240 measured results and 80 warmups matched the expected answers.

Each row records three CPU and elapsed times in milliseconds and three
peak RSS readings. The website displays medians and lets you inspect all
three trials. We measured one public command at a time on a single logical
CPU. In 14 of 40 comparisons, the larger input took less median CPU time.
Startup and machine load affect short programs. Repeat on your own hardware
before drawing conclusions from small differences.

After building all engines on Linux with a C compiler available, run

```sh
python3 benchmarks/site_results.py --measure --output build/comparison
```

Raw reports stay in `build/site-results/`. After review, use
`--reports build/site-results` without the output override to update the CSV.

### Whole programs

[puzzles.csv](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/puzzles.csv) contains three cold CLI trials for each of the
156 files listed in [programs.txt](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/programs.txt) on each engine, including
two solutions for Rope Bridge. Times are in seconds and peak RSS is in KiB.
All engines used the same inputs. Each fresh invocation ran in its source
directory. We shuffled work within engine groups, with up to four pinned
workers alongside other verification jobs. We limited each Vixen process to
1,800 MiB of address space. Scheduling particularly affects elapsed time.
Compare broad magnitudes and allow for variation near the thresholds.

The SHA-256 digest of the 156 source checksums is `83b0a2409eab04703f8831209a43f6fa96621b3bb4137ff07417d30419a8191a`.
Sort the repository-relative program paths, emit one `sha256sum` line
per file with two spaces before the path and an LF terminator, then hash
that list. The repository contains no private input or answer manifest.

- Silver requires three correct runs under 12 CPU seconds on each of
  **seven** engines. Gold requires all three Rudolph runs under 5 CPU seconds.
  The snapshot has **122 Silver, 152 Gold and 122 meeting both**.
  The website compares typical time and memory on the same Silver subset
  for every engine.
- Of 3,276 scored trials, 3,071 finished within budget and 203 timed out.
  The other two returned correct answers after the 12-second cutoff.
  Linux CPU limits can take effect slightly before or after the requested
  second. No run returned a wrong answer or execution error.
- **1,026 of 1,092 engine and program pairs** produced the expected answers
  at least once. **125 of 156 programs** did so on every engine. The
  remaining 66 pairs timed out on every attempt. This was a fixed-budget
  comparison. A timeout leaves an answer unknown. We report a median
  only when all three runs finished.

[extra.csv](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/extra.csv) adds one separate 12 CPU-second trial per engine
for two long programs. These and the legacy file are outside the medal study.

- 2015 Day 4. Cupid, Dancer, Donner, Prancer and Rudolph verified both answers.
  Comet and Vixen reached the time limit.
- 2016 Day 5. All seven reached the time limit.
- 2020 Day 25. The Santa 1.x solution received static checks only.

See [the study instructions](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/README.md#repeat-the-seven-engine-medal-study)
for the private manifest format, worker selection and `--scored-only`.

### Collection changes

The previous seven-engine run at `cbbea473` used the same programs, inputs
and budgets. Only Comet and Vixen changed. Each row below compares the
programs that produced correct answers on all three attempts in **both**
runs for that engine. For each program we take the median CPU time and
peak RSS across three cold launches. We sum those CPU medians and take
the median of the memory figures. These matched sets differ from the
seven-engine Silver set on the website.

| Engine | Under 12 s before → after | Matched | Total CPU before → after | Typical peak RSS before → after |
| --- | ---: | ---: | ---: | ---: |
| Comet | 113 → 130 | 113 | 187.6 → 111.0 s | 77.2 → 76.5 MiB |
| Vixen | 106 → 122 | 106 | 153.8 → 127.1 s | 7.0 → 7.0 MiB |

The under-12-second count covers all 156 programs. Comet gained 17 passes
and kept every previous pass. Vixen also gained 17 but lost one. On 2016
Day 7, Vixen returned correct answers in 7.35, 10.82 and 12.64 CPU seconds.
The last run cost that program Silver. Small differences on the five
unchanged engines illustrate the variation between runs.

The largest memory change was outside the matched set. On 2020 Day 15,
Vixen's highest observed RSS fell from 1,150.9 to 15.8 MiB. Comet's rose
from 324.9 to 326.7 MiB. Both engines timed out on every attempt in both
runs, so these peaks cover only the work done before the cutoff.

### Conformance

[conformance.csv](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/conformance.csv) records 6,021 automated cases per engine.
Each Core column covers the same 5,084 cases, once with the Santa library
and once with optimisations. The automated total counts each ID once.
[verification.json](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/benchmarks/results/verification.json) records the tested revision,
case ID digests and hashes of the executable and runtime payloads.

Run `make conformance IMPL=standard` and `make compare-core IMPL=standard`, then
`python3 benchmarks/site_results.py --checks build`.

We also reviewed the 22 text outputs per engine flagged for presentation.
Both help forms matched, each version named the engine and 2.0.0, test
totals agreed and partial results appeared in order before an error.
These checks add no extra cases to the automated total.
