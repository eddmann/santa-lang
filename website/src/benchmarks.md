## How to read the chart

**CPU time** adds user and system time, including work done by children the CLI waits for. **Elapsed time** measures the wait from launch to exit. **Peak RSS** records the largest resident memory measurement for a process, including waited-for children. The peak does not sum concurrent processes.

Each source row includes startup. Cupid walks an expression tree, Dancer runs bytecode, Rudolph uses LLVM, Donner starts a JVM and Olive compiles a BEAM module. The last bar runs a prebuilt Rudolph executable. Its one-time build cost appears separately. Small workloads can spend much of their time starting the runtime.

Both studies used a C launcher to measure time and memory on shared Linux x86-64 hardware with four CPUs available. All {{readings}} measured answers from the public programs matched. In {{reversals.count}} of the {{reversals.total}} engine and program pairs, the larger input used less CPU time. Startup, caching and scheduling can all affect short runs. Inspect the individual readings before drawing conclusions from small differences.

[Download CPU, elapsed time and memory](../results/cli.csv) · [Measurement notes](../results/README.md)

## Correctness

All five independent engines passed **{{checks.total}} automated cases each** at revision [`{{checks.revision[:8]}}`]({{repo}}/tree/{{checks.revision}}). We also checked the same **{{checks.core}} Core cases** on each engine with the shared Santa library and with native optimisations. Those checks cover the same rules in two execution modes.

[Conformance results](../results/conformance.csv) · [Verification record](../results/verification.json) · [Read the specification](../specification/) · [Compare the engines](../implementations/)

## Reproduce the public comparison

With the five engines built on Linux, run these commands from the repository root. The first command writes a fresh comparison under `build/` and leaves the website snapshot alone.

```sh
python3 benchmarks/site_results.py --measure --output build/comparison
make compare-core IMPL=all
make conformance IMPL=all
```

The [benchmark guide]({{repo}}/tree/main/benchmarks) covers individual programs, in-process repeats and scoring your own puzzle files. [Prancer](../implementations/prancer/) runs inside a host engine, so its time includes that host. We keep it out of the five-engine comparison. The [Lean model](../inside/lean/) evaluates syntax trees for studying the rules.
