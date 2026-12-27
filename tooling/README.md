# Project tools

[Tinsel](tinsel/) is the shared Rust developer toolchain for 2.0. Its formatter and [checker](tinsel/CHECKING.md) share syntax and diagnostics across all five CLIs and the playground. [Formatting Santa](../language/formatting.md) defines its layout, safety checks and command interface. [Writing Santa](../language/writing.md) covers the choices that stay with the author.

[engines.py](engines.py) reads the [implementation registry](../implementations/engines.json), provides the Makefile's `cupid`, `dancer`, `rudolph`, `donner` and `olive` selectors and coordinates independent builds, tests, examples, conformance and benchmarks. It contains no language semantics. Use `make compare-core IMPL=all` for [paired library checks](../conformance/README.md#comparing-library-execution) or select a single engine.
