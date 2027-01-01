# Performance regression suite

Measure a release build before and after a change on the same idle Unix host. Use Python 3.10 or later. The workloads use no personal puzzle inputs or network access. Each checks a known answer in a fresh process. Timing is independent of language conformance.

## Compare the engines

[The website measurements](results/) distinguish the nine-engine cold
comparison from the archived seven-engine medal study.
[Include Interpreting Santa](experiments.md) to compare the hosted interpreter too. Follow the [refresh instructions](results/README.md#public-programs)
to measure the public programs on your own machine. The same page documents
the separate whole-puzzle study and its retry budgets.

## Compare CPU counts

Use the [Rudolph multicore study](multicore.md) to compare two release builds on identical CPU affinities. It measures wall time, CPU and peak RSS separately from the scored suites.

The [closure study](parallelism/) checks when a user-defined map can be split into independent groups. It includes synthetic counterexamples and a compile-only survey.

## Choose a suite

| Selector | What it measures |
| --- | --- |
| `--suite micro` | 20 focused measurements, including calls, arithmetic, shadowed bindings, memo keys, iteration, immutable edits and Unicode text |
| `--suite stdlib` | Eight compositions of standard functions, including record parsing, counting, sorting, scan, joining, set algebra and lazy pipelines |
| `--suite aoc` | Four public puzzle kernels with independent answers. Use [the local corpus](#repeat-a-local-puzzle-corpus) for whole solutions and Silver and Gold scoring. |

Omit the selector to run all three or repeat it to combine suites. A
`--case` filter must fall within the selected suites. The selectors work
with the top-level Make target and with the standalone driver.

```sh
make benchmark IMPL=cupid OPTIONS="--suite micro --rss"
make benchmark IMPL=dancer OPTIONS="--suite stdlib --batch 5 --metric warm_ms"
make benchmark IMPL=rudolph OPTIONS="--suite aoc --repeat 3 --rss"
```

## Run

Use a lowercase reindeer name to build an implementation and record its measurements. For example, `make benchmark IMPL=dancer OPTIONS="--case range-map"` writes `build/benchmark/dancer/results.json`. Omit `IMPL` to use Dancer. Use `IMPL=standard` for the seven standard engines or `IMPL=all` for all nine, including Dasher and Blitzen. The Make target compiles each Rudolph workload once before timing the executable. [Measurement notes](results/README.md) also show how to time Rudolph from source.

The existing CI command `make check-spec` includes the performance harness unit tests. Actual timings run separately on your chosen host.

From the repository root or the unpacked implementer packet, use a Santa CLI that accepts `-o json FILE`.

```sh
make check-performance
python3 benchmarks/run.py --label before --report before.json -- ./santa-before
python3 benchmarks/run.py --label after --baseline before.json --report after.json -- ./santa-after
```

For a compiler that accepts `--compile OUTPUT SOURCE` and produces an executable with `-o json`, pass `--aot` on both runs. Each program is compiled once. Compilation time is stored separately and excluded from execution time.

```sh
python3 benchmarks/run.py --aot --case range-map --case callback-map \
  --repeat 5 --label rudolph --report native.json -- ./santa
```

Use `--case` repeatedly for a subset, `--scale 2` to double both input sizes, and `--timeout 120` to adjust the per-process wall deadline in seconds. The default is 90 seconds. A writable executable temporary directory is needed for AOT. Set `TMPDIR` if necessary. The CLI can include fixed arguments after the separator. Use a trusted executable.

## Separate startup from repeated work

The default is a fresh process per measurement. With `--batch N`, a
generated two-part Santa program evaluates the workload once in part one
and N more times in part two. Each call recreates local state. The driver
checks the first answer and the batch count. A Santa assertion checks
every answer inside the batch. This uses the ordinary Runner, including
its isolation between parts. The same engine process runs both parts.

```sh
python3 benchmarks/run.py --suite stdlib --batch 10 --metric warm_ms \
  --repeat 3 --report warm.json -- ./santa
```

`first_ms` is the first part's elapsed time. `warm_ms` divides part two's
elapsed time by N, including loop and assertion overhead. These use the
CLI's millisecond timer. Increase the batch or scale if timings round to
zero. Neither is a startup estimate. CPU, elapsed time and RSS still cover
the entire invocation. A finite batch need not reach JIT steady state.
`--warmup` separately discards whole process invocations. Compare like
batch sizes, and run without a batch to measure cold command latency.

## Measuring peak memory

On Linux, pass `--rss` to collect peak resident memory in MiB alongside each timing. Use `--metric peak_mib` to compare median memory directly. This enables `--rss` and uses `--noise-mib` (default 8 MiB) with the usual relative threshold. Use the same launcher on both sides of a comparison. The optional measurement compiles [peak.c](peak.c) with `cc` once per suite invocation. It forks each program from a small process to avoid inheriting Python’s memory footprint. It reports the peak even if the program fails or reaches a limit. CPU and wall time include the launcher. RSS is the kernel high-water mark for a child, including the largest waited-for descendant, and excludes the sum of concurrent processes. Compilation has its own measurements.

```sh
python3 benchmarks/run.py --case constant-fill --stress --repeat 1 \
  --metric peak_mib --report fill.json -- ./santa
```

The fixed check creates 8,388,608 zeros, keeps a snapshot and updates slots 1,024 apart plus the final slot. The checksum compares both versions. It exercises sparse and copy-on-write storage even on a machine where a full puzzle run would take minutes.

## Native allocation diagnostics

On Linux with glibc, run an additional, untimed pass over the large input
of each selected workload. This requires `libmemusage.so` and trusted,
locally built CLIs. Omit `--engine` to profile the seven standard engines. Use
`--implementations PATH` to select the earlier checkout for a comparison.

```sh
python3 benchmarks/allocations.py --engine dancer --case structural-key \
  --case histogram --case aoc-2020-15 --report allocation.json
```

The profiler records native malloc, calloc and realloc calls, total
requested bytes and peak live bytes for the named runtime. It validates
answers and rejects ambiguous or missing profiler output. Counts include
startup, exclude separate child programs and miss memory obtained outside
these allocator calls. They cannot count individual objects inside managed
heaps. Use them to compare versions of one implementation. Keep these
measurements separate from timed runs and OS peak RSS.

## Interpret

Each workload runs at n and 4n. Compare the large input first. The report stores all samples, their median, the source hash, expected answer and the large-to-small ratio (`growth_4x`). Near-linear work often approaches 4× and quadratic work approaches 16× once execution dominates startup. These are diagnostic hints. Startup, cache behavior, collection sizes and host noise all affect ratios.

- The default metric is process CPU time in milliseconds, including user and system time and any waited-for children. Use `--metric wall_ms` for elapsed time. Both include CLI startup. Three runs are recorded by default. Use `--warmup 1` for one extra verified run per size that is excluded from the median. Each run creates a fresh process, including warmups.
- A baseline must have the same execution mode, workload IDs, input sizes, source hashes and expected answers. Use the same build flags, hardware, system load and repetition settings. Store baselines outside the source tree. An invalid baseline is rejected.
- The default regression gate requires both a ratio greater than 1.5 and an increase greater than 25 ms. Tune `--factor` and `--noise-ms` on a stable machine. Repeat flagged measurements before drawing conclusions. Inspect the separate compile timings if compiler speed matters.
- Exit 0 means all answers matched and any requested comparison passed. Exit 1 means a regression, bad output, timeout or execution failure. Exit 2 means invalid options or an incompatible baseline. No machine-specific speed threshold is part of santa-lang 2.0.

## Collection design

The [immutable collections and memory design](collection-model/README.md) proposes implementation techniques and includes two runnable Santa checks. It is advisory and adds no language requirements.

## Coverage

| Workloads | What to look for |
| --- | --- |
| startup | Cold CLI floor for a minimal script, including library initialization and JSON output |
| numeric-loop, range-map, callback-map, fold, count | Loop fusion, cost of an extra function call, boxed arithmetic and callback dispatch |
| shadow-loop, shared-key, structural-key | Local shadowing, repeated immutable rows and short composite memo keys |
| parse-records, histogram, ranked | Composition of line splitting, parsing, updates, ordering and bounded selection |
| scan-prefix, chunk-join, overlap | Lazy accumulation, chunking, text assembly and set intersection |
| constant-fill | Repeated values, sparse writes and snapshot isolation |
| list-build, list-walk | Repeated append and consuming tails |
| set-lookup, dictionary, dictionary-walk, stored-size | Persistent updates, membership, ordered traversal and repeated cardinality queries |
| text-walk, text-window, grapheme-window | Repeated segmentation, slicing and multiscalar grapheme boundaries |
| lazy-prefix, zip-shortest | Demand through nested transformations, termination with an infinite input |
| big-integers | Arithmetic above the machine integer range |

The workload registry lives in [workloads.py](workloads.py). Add deterministic workloads whose answer can be computed independently. Run the [conformance suite](../conformance/README.md) separately to check callback effects, order, shadowing, error timing and all other observable semantics.

## Advent of Code regressions

The puzzle suite includes four scaled kernels at 2,000 and 8,000 work units. Three also have fixed stress cases. To run just those three at the ordinary sizes, use this command.

```sh
python3 benchmarks/run.py --case aoc-2018-14 --case aoc-2020-15 \
  --case aoc-2020-23 --report puzzles.json -- ./santa
```

For larger regression checks, use the opt-in fixed sizes. The pair-append case targets a specific vector-merge failure. The two 2020 cases use the full part-two public examples. Allow for long runtimes and substantial memory consumption. A resource limit, crash, timeout or wrong answer fails the corresponding check.

```sh
python3 benchmarks/run.py --stress --repeat 1 --timeout 300 \
  --report stress.json -- ./santa
```

| Case | Work unit and checked value | Fixed stress check |
| --- | --- | --- |
| aoc-2021-01 | Count increases between consecutive three-reading windows on synthetic data. | Scaled only |
| aoc-2018-14 | Generate scores with two indexed cursors and mixed single and pair appends. Check the last ten digits of the first n scores as an integer. | At 258,553 scores the next pair triggered an empty chunk panic on affected builds. Generate 258,555 and expect 1491758710. |
| aoc-2020-15 | Start with 0,3,6. Track the last turn in a nil-filled List, then check the number spoken on turn n. | 30,000,000 turns yield 175594. |
| aoc-2020-23 | Play n moves on labels starting with 389125467 and extending to max(9, floor(n/10)). Update three successor links per move and check the product of the two labels after 1. | 10,000,000 moves with 1,000,000 cups yield 149245887792. |

The programs in [puzzles.py](puzzles.py) use public sample data. The scaled answers come from Python reference functions. The fixed answers avoid a large additional reference allocation during timing. The kernels isolate the operations used by the solutions, so keep running the original puzzles separately. The recipe benchmark measures scoreboard construction and indexed access. It does not time the pattern search.

Combine `--stress` with a puzzle `--case` to isolate a failure, or with `--aot` for native compilation. Stress sizes are fixed, so `--scale` applies only to ordinary runs. An unfiltered stress report includes the constant-fill check and has one measurement size per selected workload and no growth ratio. Compare against a baseline generated with the same selection. To compare an older 16-workload report, measure that same selection explicitly or rerun the original build with the expanded suite.

## Files

The harness adds a binding for `n` to each Santa program. [Microbenchmarks](micro/) isolate one operation. [Workloads](workloads/) supply additional collection inputs. [Standard-library programs](stdlib/) exercise compositions. [Advent of Code](advent-of-code/) uses public puzzle data and independent Python answer calculations. The [recorded measurements](results/) include the revisions behind the website tables.

## Repeat a local puzzle corpus

Use `corpus.py` to measure trusted runner files with local inputs on Linux.
Build the CLIs first. Keep private inputs and answer manifests outside the
repository. The manifest is a JSON object keyed by case name. Each entry has
a source `path`, its SHA-256 `sha`, and an `expected` object containing the
SHA-256 of the UTF-8 CLI JSON `value` string for every declared part. Include
`input` and `input_sha` for a local data file. Paths are relative to the corpus
directory. The program itself reads the input. For example, this creates a
one-file corpus with a known answer.

```sh
mkdir -p /tmp/santa-corpus
python3 - <<'PY'
from hashlib import sha256
import json
from pathlib import Path
root = Path("/tmp/santa-corpus")
source = b"part_one: 6 * 7\n"
(root / "example.santa").write_bytes(source)
entry = {"path": "example.santa", "sha": sha256(source).hexdigest(),
         "expected": {"part_one": sha256(b"42").hexdigest()}}
(root / "manifest.json").write_text(json.dumps({"example": entry}))
PY
python3 benchmarks/corpus.py /tmp/santa-corpus/manifest.json /tmp/santa-corpus \
  --repeat 3 --budget 12 --report /tmp/santa-results.json
```

Use repeated `--engine` and `--case` arguments to select a subset. For a
second build tree, use `--implementations PATH` pointing at a directory with
`engines.json`. Preserve build revisions separately, since the report hashes
the launchers and a shell launcher may load a different runtime.

Each round shuffles the selected pairs with a reproducible seed. Each run
starts a fresh CLI from the source directory on one CPU (select with
`--cpu`). This includes startup and source compilation. The kernel CPU limit
is per process, with a separate wall deadline of at least 90 seconds. Use
launchers that exec their runtime. CPU includes waited-for children. Peak
RSS is the Linux wait4 high-water mark in KiB. Like the public suite, the
runner starts each program through [peak.c](peak.c), so it needs `cc` and
records none of Python's own memory. Keep the host idle. A busy one changes
CPU times as well as elapsed times. A wrong answer, failure or over-budget
trial makes the command exit nonzero. Only fully passing groups get medians.
The report contains measurements and digests, with no puzzle output.

## Repeat the nine-engine comparison

Use the private manifest above for the 156 cases in
[programs.txt](results/programs.txt) plus `aoc2015_day04` and `aoc2016_day05`.
Build all nine desktop engines. Keep their binaries intact until export.
Choose an available logical CPU. Supply full revisions for the measured
Santa build and the AoC sources that match the manifest.

```sh
make build IMPL=all
reports=$(mktemp -d)
for engine in $(python3 -c 'import json; print(*json.load(open("implementations/engines.json")))'); do
    python3 benchmarks/corpus.py "$MANIFEST" "$PUZZLES" --engine "$engine" \
        --repeat 1 --budget 12 --cpu "$CPU" --report "$reports/$engine.json" \
        || test -s "$reports/$engine.json" || exit 1
done
python3 benchmarks/candidate.py "$MANIFEST" "$reports" \
    --santa "$SANTA_REV" --aoc "$AOC_REV" --output build/comparison
```

The driver writes reports even when a process times out. The exporter
requires every row, the same manifest digest and the original launcher.
It produces `candidate.csv` and `candidate.json` and exits nonzero on any
execution error or wrong answer. Keep all private reports outside Git.
Review the two public files before updating [results](results/).

## Repeat the seven-engine medal study

Use the same private manifest format with [study.py](study.py) to run three
shuffled 12 CPU second rounds on all seven engines. The default is one
pinned worker. To match the saved comparison, pass `--workers 4` on a Linux
host with at least four available logical CPUs. Each worker uses one CPU.
The output directory must be new.

```sh
python3 benchmarks/study.py "$MANIFEST" "$PUZZLES" --workers 4 --scored-only --output build/puzzle-study
python3 benchmarks/site_results.py --puzzles build/puzzle-study --output build/comparison
```

The saved comparison uses `--scored-only` for a fixed budget. This
still exits nonzero for unconfirmed pairs and leaves the completed grid
in `cold.json`. To reproduce the additional unscored table, provide a
manifest containing just the two long programs. Run the following
commands and inspect any nonzero exit before publishing.

```sh
python3 benchmarks/corpus.py "$EXTRA_MANIFEST" "$PUZZLES" --repeat 1 --budget 12 --report build/extra.json
python3 benchmarks/site_results.py --extra build/extra.json --output build/comparison
```

The first three rounds determine the scores. Omit `--scored-only` for
longer verification. When all three trials for a program and engine time
out, that mode retries with 60 CPU seconds, then 120 and 300 if needed. A correct answer over budget verifies the solution.
Any wrong answer, execution error or wall timeout fails the study. Confirm
the complete program inventory, revision links and input checksums before
replacing the published CSV.

## Score whole solutions

Use the same manifest, budget, filters and repetition count on both
checkouts. The scorecard works on the JSON reports from `corpus.py`.
A deadline miss makes the runner exit nonzero but still produces a report.
Check the status of the actual runs before interpreting the scores.

```sh
python3 benchmarks/scorecard.py after.json --baseline before.json --output scores.json
```

Silver requires each selected program to return the expected answers in
**under 12 CPU seconds on all seven engines**. Gold requires the same in
**under 5 CPU seconds on Rudolph**. Every trial has to pass. These are
engineering targets for whole cold CLI runs, including compilation. A
partial engine selection leaves unavailable targets null. The count of
programs under 12 on any selected engine gives a separate coverage measure.
The denominator always reflects the selected files, so include that count
whenever quoting a score. A filtered run cannot establish fleet-wide
coverage for a larger corpus.

The comparison lists gains and losses. It calculates each engine's CPU
seconds, elapsed seconds and peak KiB as medians of per-program medians
on the same programs meeting the 12-second target in both builds.
Timeout durations are lower bounds and never enter those medians.

Add `--details` to include the trial counts by status, median CPU, elapsed
time and RSS, worst CPU and elapsed time, and highest observed RSS per
program and engine. A group with any unfinished run or incorrect result
has null medians and worst times. Its peak still records memory observed
up to termination. A verified result marked `over` has a measured duration
and remains subject to the strict thresholds above. The scorecard rejects
reports marked warm or batched. Keep first-call and repeated-work results
from the public workloads separate.

When changing the solutions themselves, record both manifests. Verify
that inputs and expected answers agree and rerun every changed program
on every engine. Score the two snapshots separately. The build comparison
deliberately rejects changes to the source manifest.
