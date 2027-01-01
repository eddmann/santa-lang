# Project tools

[Tinsel](tinsel/) is the shared Rust developer toolchain for 2.0. Its formatter and [checker](tinsel/CHECKING.md) share syntax and diagnostics across all desktop CLIs and the playground. [Formatting Santa](../language/formatting.md) defines its layout, safety checks and command interface. [Writing Santa](../language/writing.md) covers the choices that stay with the author.

[engines.py](engines.py) reads the [implementation registry](../implementations/engines.json), provides the Makefile's `IMPL` selectors and coordinates independent builds, tests, examples, conformance and benchmarks. It contains no language semantics. Its `test` action also runs each shipped command outside a UTF-8 locale and checks failures in fresh processes. Use `make compare-core IMPL=all` for [paired library checks](../conformance/README.md#comparing-library-execution) or select a single engine.

Run `make help` for the full list. [Registry selectors](registry.py) default to
Dancer. Use `IMPL=standard` for seven engines or `IMPL=all` to include the
Dasher and Blitzen previews. Choose a single engine for `make cli-path`.
The [engine guide](../implementations/) lists toolchains and targets.

| Target | Scope |
| --- | --- |
| `make check-spec` | Validate the specification, fixtures and benchmark harness without an engine |
| `make check` | Build and test the selected engines, Tinsel and local orchestration |
| `make spec` | Produce the [standalone implementer kit](../language/#distribution) |
| `make verify` | Run the full Linux checks including [reference projects](../reference/), [Sleigh](../dialects/sleigh/), [website](../website/) and firmware |
| `make clean` | Remove generated output from the checkout |

Full verification requires every toolchain, browser dependencies and the
[device environment](../implementations/vixen/firmware/). The transport tests
use a separate adapter with synthetic credentials. The Linux isolation step
requires unprivileged user and network namespaces, iproute2 and setpriv.
Keep loopback up with external networking disabled for that step.

## Continuous integration

[ci.py](ci.py) selects the desktop matrix and related checks for each pull
request. A launcher change runs its engine's tests, examples, Inside Santa
exercises, Tinsel dispatch, conformance and [performance checks](scaling.py).
Changes to a capture tool select its engine's examples and the site. Changes
to Vixen's shared VM also build both [ESP32-S3 targets](../implementations/vixen/firmware/)
and run Core and Runner over emulated UART. Firmware-only changes run the
device job plus a site check if a chapter quotes the source.

`make scaling IMPL=all` records CPU growth for four times the input size.
CI uploads each log separately. For Comet, Vixen and the previews, slow growth and
timeouts in this measurement are advisory. Execution errors still fail the
job. Use `make scaling IMPL=all OPTIONS=--strict` to enforce timing limits
on every engine. All desktop engines have the same mandatory conformance checks.

Pushes to main and manual runs select every job, including firmware. A
manual publish from main also requires combined desktop evidence and a
successful build of the website for the current revision.
