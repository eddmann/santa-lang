# Compare nine desktop engines and Interpreting Santa

The CLI comparison starts one fresh process per input. The nine desktop
engines use their paths from [the registry](../implementations/engines.json).
[Interpreting Santa](../reference/interpreter/) runs as a Santa program on Dancer.

## Run the desktop comparison

Build the engines you want to compare first. From the repo root on Linux,
with a C compiler for the memory launcher, run

```sh
make build IMPL=comet
make build IMPL=vixen
python3 benchmarks/experiments.py --only comet vixen
```

For the standard comparison, build the seven standard engines with
`make build IMPL=standard` and omit `--only`. To include both previews,
build with `make build IMPL=all`, then pass
`--include-previews`. Use `--only dasher blitzen` to run just the previews. Interpreting Santa runs through its default
Python adapter and Dancer. The driver runs one command at a time. To pin
each process to one available CPU, prefix the command with
`taskset -c 0` or select another permitted CPU number.

To compare every public workload at both sizes, use `--full`. For example,
the following command measures three fresh processes per size without a warmup.

```sh
python3 benchmarks/experiments.py --only dasher blitzen rudolph --full --warmup 0 --timeout 120
```

By default the driver uses the same workloads as the website's public measurements.
These measurements are separate from Silver and Gold scoring. Each workload has two sizes.

| Workload | What it exercises |
| --- | --- |
| Range map | A range, partial multiplication, lazy traversal and sum |
| Callback map | The same transformation through a user closure |
| Lazy prefix | Finite demand on an open-ended stream |
| Dictionary | Repeated immutable updates and lookup |
| Memory Game | An Advent of Code recurrence with indexed List updates |

By default one warmup and three timed **fresh processes** must all produce the
independently computed answer. The CLI loads the program from a file.
Startup, parsing, compilation, execution and JSON output all count.
The table sums ten per-input medians for CPU and wall time. The last column
is the median of the ten per-input median peak resident sizes, in MiB.
Memory includes the runtime and its libraries. RSS for a multi-process
launcher is a high-water mark, not a sum of simultaneous allocations.
Raw trials and error logs are in `build/experiments/`. A failed answer or
timeout makes the command fail. No partial timing contributes to a total.

## Check language behaviour separately

Use `make conformance IMPL=all` for all nine desktop CLIs, `make compare-core IMPL=all`
for both library modes and `make verify-interpreter` for the hosted interpreter.
See the [suite guide](../conformance/) for required manual review and timeout reporting.

## Embedded comparison

Build for the memory interface of the intended module. A host pass is
useful evidence about the algorithm but cannot establish what fits on
a 32-bit device. The firmware accepts fresh Core programs over UART.
Use the probe to compare returned values and diagnostics on the emulator
or hardware. A reset, timeout or out-of-memory reply is an incomplete
check. Record these separately from an observed semantic disagreement.
The desktop process timings above are unsuitable for estimating board speed.
