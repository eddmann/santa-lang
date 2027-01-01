---
name: santa-benchmarks
description: Profile a Santa runtime or puzzle, measure CPU, elapsed time and memory, compare cold and warm builds, investigate timeouts or calculate Advent of Code Silver and Gold scores. Use for performance work and benchmark refreshes.
---

# Compare Santa builds fairly

## Establish the experiment

Read `benchmarks/README.md` and the target architecture guide. Identify the
actual source and binary revisions, build flags, launcher payloads, host, CPU
affinity, repetitions and limits. Save the baseline **before** rebuilding.
Preserve reports per run. Compare the same workloads and host conditions.
When solutions and engines both change, measure each change independently.

Check expected results first. A timeout leaves correctness unresolved. A
correct result above budget verifies that result but misses the target. Keep
wrong answers, execution failures, timeouts and unavailable inputs distinct.

## Choose the smallest useful measurement

- `micro` isolates runtime operations. `stdlib` measures composed library
  functions. `aoc` contains public kernels. Whole solutions require a separate
  corpus. `make scaling IMPL="$id"` probes growth as input sizes increase.
- Set `BEFORE` and `AFTER` to release executable paths and `OUT` to a fresh
  report directory. This example assumes Linux and a C compiler.

```sh
mkdir -p "$OUT"
python3 benchmarks/run.py --case range-map --repeat 3 --rss --report "$OUT/before.json" -- "$BEFORE"
python3 benchmarks/run.py --case range-map --repeat 3 --rss --baseline "$OUT/before.json" --report "$OUT/after.json" -- "$AFTER"
```

- Capture startup separately from repeated execution. Use the same `--batch`
  and `--metric warm_ms` for both warm runs. Record compilation separately
  where the AOT protocol is supported. Keep CPU time, elapsed time and peak
  RSS in their stated units. Report the largest observed child RSS separately from total memory usage.
- Profile a reduced case. Check retained aliases, repeated copying, hashing,
  sequence pulls, temporary values, callback overhead and compilation cost.
  Verify the theory with a size sweep or counter. Keep the fast path general.
  Add a regression and rerun the affected conformance and library modes.

## Whole Advent of Code solutions

Identify the intended AoC checkout, branch and source hashes, including local
edits. Inventory solutions and declared parts. Reconcile missing inputs and
omissions against the requested corpus. Never assume a historical count.
Keep the private manifest and inputs outside the public tree. Use trusted
expected answers, independent of the implementation under test.

Use the local manifest format in `benchmarks/README.md`. Set `MANIFEST` and
`PUZZLES` to the private paths and `OUT` to a private results directory.
With all desktop engines built, run the cold study and inspect its scorecard.

```sh
mkdir -p "$OUT"
python3 benchmarks/corpus.py "$MANIFEST" "$PUZZLES" --repeat 3 --budget 12 --report "$OUT/cold.json"
python3 benchmarks/scorecard.py "$OUT/cold.json" --output "$OUT/scores.json"
```

Review nonzero statuses even when a report exists. Repeat `--engine` or
`--case` for diagnosis. Run the failing sample or part independently when
possible. A score uses the complete original program, including startup.
Use `benchmarks/study.py` for the documented longer retries. Preserve the
first scored attempts. For matched grids use the scorecard's `--baseline`.

Check `benchmarks/scorecard.py` for the current fleet. Silver requires every
trial under 12 CPU seconds on every standard desktop engine. Gold requires
every trial under 5 CPU seconds on Rudolph. State numerator, denominator,
unscored programs and partial coverage. Use `benchmarks/experiments.md` for
Interpreting Santa, and `benchmarks/results/README.md` for dated public refreshes.
Keep the nine-engine single-trial comparison distinct from the repeated
seven-engine scorecard. Check both source commits and the scope of the
receipts in `benchmarks/candidate.py` before updating site measurements.
