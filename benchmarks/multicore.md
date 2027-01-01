# Rudolph across CPU counts

Compare two optimized releases on an idle Linux host with Python 3.10+, a C
toolchain and executable temporary storage. This study has its own inputs.
It leaves the public suites and the Silver and Gold scorecards unchanged.

Build each revision with `cargo build --locked --release` from
`implementations/rudolph`. Preserve **both** `target/release/santa` and
`target/release/libsanta_runtime.a` together for each revision. Record the
commits, toolchain versions and host. Set `BEFORE` and `AFTER` to those two
executables and `OUT` to a new directory. From the repository root, run

```sh
mkdir -p "$OUT"
python3 benchmarks/multicore.py "$BEFORE" "$AFTER" --repeat 5 \
  --report "$OUT/source.json"
python3 benchmarks/multicore.py "$BEFORE" "$AFTER" --repeat 5 --aot \
  --report "$OUT/native.json"
python3 benchmarks/multicore.py "$BEFORE" "$AFTER" --repeat 5 --aot --batch 3 \
  --report "$OUT/warm.json"
```

The driver uses the first 1, 2, 4 and 8 available logical CPUs, limited by
the inherited affinity and the quota in `/sys/fs/cgroup/cpu.max` if present.
It always allows a single CPU. Check parent cgroups, SMT placement and
competing processes. For a smaller selection, append `--cpus 1 2`. Use
`taskset` on the driver to choose a different set of CPUs. Repeat `--case`
to select workloads. Use `--timeout` to change the 90-second wall limit per
process. The driver clears Rudolph's cache and diagnostic overrides.

For each program the two builds receive the same source and CPU mask,
alternating which runs first. Each execution starts a fresh process. Source
runs include LLVM compilation. With `--aot`, each release compiles once
under the original affinity, recorded separately. Its executable is reused
for every CPU count. With `--batch N` each process evaluates the workload
once, then checks N more evaluations in the same process. See the
[timer definitions](README.md#separate-startup-from-repeated-work).
`warm_ms` is elapsed time per repeated evaluation. Millisecond rounding can
give zero on small inputs.

The console shows medians. JSON keeps the raw measurements, checksums,
source and binary hashes, CPU masks, quota and compilation costs. A timeout,
execution error or wrong answer fails the run. Compare matching modes and
counts, starting with one CPU. Wall time and aggregate CPU time cover the
entire invocation, including the launcher. [Peak RSS](README.md#measuring-peak-memory)
is the largest high-water mark of the child or any waited-for descendant.
It excludes the launcher. An increase in CPU time can accompany a drop in
wall time. No speed threshold is required.

| Workload | What the answer checks |
| --- | --- |
| `startup` | Minimal script returning 1. Use an unbatched run for startup. |
| `short`, `sum`, `fold` | Integer filter and projection with a Python sum as the oracle. The short input is a serial control. The longer cases compare `sum` and `fold(0, +)` on identical inputs. |
| `race-sample`, `race` | Winning hold times for the [2023 Day 6](https://adventofcode.com/2023/day/6) part-two example and a synthetic 40-million-tick race with exact integer roots. |
| `md5-5`, `md5-50`, `md5-10000`, `upper-5000` | Eager map over the indicated number of pairs of distinct strings. Python verifies the digest of all joined outputs, including Unicode case expansion. Input construction, joining and the final checksum are timed too. |

The synthetic race is a kernel. Use [whole solutions](README.md#repeat-a-local-puzzle-corpus)
to assess a puzzle corpus.

## Opt-in reductions and independent rows

These cases use the same paired release harness. Select them explicitly
to leave earlier default comparisons reproducible. For example, on a host
with at least four available CPUs, run

```sh
python3 benchmarks/multicore.py "$BEFORE" "$AFTER" --repeat 5 --aot --cpus 1 4 \
  --case seeded-fold --case reduce --case row-filter-map --case row-count \
  --report "$OUT/reductions-and-rows.json"
```

| Workload | Input and independent check |
| --- | --- |
| `seeded-fold` | Filter out multiples of three from 1 through 67,108,864 and project each item modulo 997. The sum must include the seed 11 exactly once. |
| `reduce` | Traverse the same number of inputs in descending order, project modulo 997 and reduce with addition. Python checks both range totals by counting repetitions of their short periods. |
| `row-filter-map` | Keep scores at even indices and sum them. Python computes each score iteratively. |
| `row-count` | Count even scores on the same input, including repeated indices. Python checks the predicate over one block and scales by the number of blocks. |

The [row input](parallelism/independent.santa) repeats the 32 indices
from 32 through 63. Here `n` is the number of blocks, so 32 blocks give
1,024 rows. Each call builds a private memoized Fibonacci function and
counter. Its score is the Fibonacci number plus one. The row callbacks
discard the visit count. The [isolation study](parallelism/README.md)
checks the observability of local state separately.

Compare the two revisions at one CPU first, then compare one and four
CPUs within each revision. These are synthetic kernels. A correct answer
does not prove a particular path ran. Rudolph's
[range](../implementations/rudolph/tests/range_chunks.rs) and
[row](../implementations/rudolph/tests/rows.rs) tests check kernel
eligibility, worker dispatch and replay without timing assertions.
