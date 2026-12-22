# Performance regression suite

Measure a release build before and after a change on the same idle Unix host. Use Python 3.10 or later. The workloads use no personal puzzle inputs or network access. Each checks a known answer in a fresh process. Timing is independent of language conformance.

## Run

The existing CI command `make check-spec` includes the performance harness unit tests. Actual timings run separately on your chosen host.

From the repository root or the unpacked implementer packet, use a Santa CLI that accepts `-o json FILE`.

```sh
make check-performance
python3 performance/run.py --label before --report before.json -- ./santa-before
python3 performance/run.py --label after --baseline before.json --report after.json -- ./santa-after
```

For a compiler that accepts `--compile OUTPUT SOURCE` and produces an executable with `-o json`, pass `--aot` on both runs. Each program is compiled once. Compilation time is stored separately and excluded from execution time.

```sh
python3 performance/run.py --aot --case range-map --case callback-map \
  --repeat 5 --report native.json -- ./santa-llvm
```

Use `--case` repeatedly for a subset, `--scale 2` to double both input sizes, and `--timeout 120` to adjust the per-process wall deadline in seconds. The default is 90 seconds. A writable executable temporary directory is needed for AOT. Set `TMPDIR` if necessary. The CLI can include fixed arguments after the separator. Use a trusted executable.

## Interpret

Each workload runs at n and 4n. Compare the large input first. The report stores all samples, their median, the source hash, expected answer and the large-to-small ratio (`growth_4x`). Near-linear work often approaches 4× and quadratic work approaches 16× once execution dominates startup. These are diagnostic hints. Startup, cache behavior, collection sizes and host noise all affect ratios.

- The default metric is process CPU time in milliseconds, including user and system time and any waited-for children. Use `--metric wall_ms` for elapsed time. Both include CLI startup. Three runs are recorded by default. Use `--warmup 1` for one extra verified run per size that is excluded from the median. Each run creates a fresh process, including warmups.
- A baseline must have the same execution mode, workload IDs, input sizes, source hashes and expected answers. Use the same build flags, hardware, system load and repetition settings. Store baselines outside the source tree. An invalid baseline is rejected.
- The default regression gate requires both a ratio greater than 1.5 and an increase greater than 25 ms. Tune `--factor` and `--noise-ms` on a stable machine. Repeat flagged measurements before drawing conclusions. Inspect the separate compile timings if compiler speed matters.
- Exit 0 means all answers matched and any requested comparison passed. Exit 1 means a regression, bad output, timeout or execution failure. Exit 2 means invalid options or an incompatible baseline. No machine-specific speed threshold is part of RC1.

## Coverage

| Workloads | What to look for |
| --- | --- |
| range-map, callback-map, fold, count | Loop fusion, cost of an extra function call, boxed arithmetic and callback dispatch |
| list-build, list-walk | Repeated append and consuming tails |
| set-lookup, dictionary, dictionary-walk, stored-size | Persistent updates, membership, ordered traversal and repeated cardinality queries |
| text-walk, text-window, grapheme-window | Repeated segmentation, slicing and multiscalar grapheme boundaries |
| lazy-prefix, zip-shortest | Demand through nested transformations, termination with an infinite input |
| big-integers | Arithmetic above the machine integer range |

The benchmark programs and answer functions live together in [workloads.py](workloads.py). Add deterministic workloads whose answer can be computed independently. Run the [conformance suite](../conformance/README.md) separately to check callback effects, order, shadowing, error timing and all other observable semantics.
