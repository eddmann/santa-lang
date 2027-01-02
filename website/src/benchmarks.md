## How to read the chart

- **CPU time** adds user and system time, including children the CLI waits for.
- **Elapsed time** measures the wait from launch to exit.
- **Peak RSS** reports the largest resident memory measurement for a process, including waited-for children. Concurrent processes count separately.

Source runs include startup. The last bar reuses a compiled Rudolph executable and lists its build cost separately. Vixen ran on Linux. The ESP32-S3 has different hardware limits. Historical charts use current names, including Prancer for the BEAM engine formerly called Olive.

The public programs ran on shared Linux x86-64 hardware with four CPUs available. All {{readings}} answers matched. In {{reversals.count}} of {{reversals.total}} engine and program pairs, the larger input used less CPU time. Startup, caching and scheduling can outweigh small differences.

[Download the readings](../results/cli.csv) · [Measurement notes](../results/README.md)

## Correctness

At revision `{{checks.revision[:8]}}`, each of the seven measured engines passed **{{checks.total}} cases**. Each also ran **{{checks.core}} Core cases** with the shared Santa library and with native optimisations.

[Conformance results](../results/conformance.csv) · [Verification record](../results/verification.json) · [Specification](../specification/)

## Reproduce the public comparison

With the seven engines built on Linux, run these commands from the repository root. New measurements go to `build/comparison`.

```sh
python3 benchmarks/site_results.py --measure --output build/comparison
make compare-core IMPL=standard
make conformance IMPL=standard
```

[Benchmark guide]({{repo}}/tree/main/benchmarks) · [Compare engine architectures](../inside/#trace)
