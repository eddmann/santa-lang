# Vixen

Vixen implements Santa 2.0 in C++20. The desktop executable and
[ESP32-S3 firmware](firmware/README.md) compile the same engine in
`vixen.cpp`. It compiles source directly into an in-memory instruction
table and evaluates that table with a heap-backed stack. Each invocation
owns its code, module cache, library bindings and garbage-collected heap.

Read [How Vixen works](ARCHITECTURE.md) for instructions, suspended
computations and memory management.

## Desktop

From the repository root, build the CLI and the shared [Tinsel](../../tooling/tinsel/)
helper. The desktop command looks for Tinsel beside itself and then on PATH.

```sh
make build IMPL=vixen
implementations/vixen/build/santa --version
implementations/vixen/build/santa check -e '1..=5 |> sum'
echo '1+2' | implementations/vixen/build/santa fmt
make test IMPL=vixen
make conformance IMPL=vixen
make compare-core IMPL=vixen
```

For a device build, use `make firmware IMPL=vixen` from an activated
ESP-IDF environment. Use `make emulate IMPL=vixen` with Espressif QEMU
to run the smoke suite. Both targets have a separate build directory.
See the [firmware guide](firmware/README.md) for hardware requirements,
serial requests and the complete Core and Runner checks. Tinsel runs on
the development machine.

### Scaling

Vixen shares List slices and can extend some Lists in place. Large
Sets, Dictionaries and memo caches use hash indexes. Indexed writes to
large Lists and Dictionaries can share unchanged pages. Prepending to a
List or removing an interior Set member still copies the remaining elements,
so repeating either operation can take quadratic time. From the repository
root, run `make scaling IMPL=vixen` and inspect
`build/scaling/vixen.log`. Timing thresholds and timeouts are
advisory for Vixen. Add `OPTIONS=--strict` to enforce them.
Program errors and conformance failures always fail their checks.

### Standalone build

Use a POSIX host, a C++20 compiler and standard library with floating-point
`std::to_chars`, Python 3.10+, Make and libcurl development files (7.85+
for `CURLOPT_PROTOCOLS_STR`). Keep exceptions enabled and floating-point
contraction disabled. The engine does not depend on libcurl.

Run these commands in the Vixen directory.

```sh
make
build/santa -e '1.. |> map(_ * 2) |> take(4)'
build/santa -o json -e 'let twice = _ * 2; twice(21)'
printf 'part_one: 42\ntest: { part_one: 42 }\n' | build/santa -t -o jsonl
build/santa --help
```

The first command after the build prints `[2, 4, 6, 8]`. The CLI accepts
a file, inline source or standard input. Add `-t` for tests, `-s` with
`-t` for slow tests and `-o text|json|jsonl` for output. Exit codes are
0 for success, 1 for invocation or input failure, 2 for a language error
and 3 for a completed test run with mismatches.

The build defaults to `SANTA_ROOT=../..` and `BUILD=build`. Point
`SANTA_ROOT` at an unpacked implementer's kit to build independently.
Use the same overrides on each Make invocation.

```sh
make SANTA_ROOT=/absolute/path/to/kit BUILD=/absolute/path/to/out
```

### Host access

The desktop CLI provides `puts` and `read`. A file can import relative
Santa modules. Inline and stdin programs have no import resolver. Local
reads are relative to the entry directory or, without an entry file, the
working directory. File access uses the invoking user's permissions and
is limited to regular files. This CLI is suitable for trusted programs.
It can access local files and the network.

Remote reads use libcurl over HTTP(S) with a 20-second timeout per hop.
URL user information is disallowed. Ordinary reads follow up to five
HTTP(S) redirects without puzzle credentials. Puzzle reads check the
local cache first. An uncached `aoc://YEAR/DAY` request uses a nonempty
`SANTA_CLI_SESSION_TOKEN` only at the Advent of Code HTTPS origin and
declines redirects. The CLI exposes no hardware I/O bindings, extra
sections or interactive REPL.

`build/santa-core` selects the Core entry point, rejects sections and
omits the host functions. It accepts the same script transport as the
CLI, including `-o json FILE`.

## Verification

```sh
make regression
make test
make test-cli
python3 tests/presentation.py build/santa ../.. build/cli.json
```

* `regression` checks library selection with deliberately changed source,
  partial application, text, persistent collections and test isolation.
* `test` runs both Core modes including the section rejections. The reports
  are `core-source.json` and `core-optimized.json` in the build directory.
* `test-cli` runs the complete ordinary CLI profile, including Runner and
  Core, and writes `cli.json`. The presentation script replays the text
  cases that this report marks for human review.
* The default test settings are `JOBS=2 TIMEOUT=60` in seconds per case.
  Increase the timeout on a heavily shared host. A timeout is inconclusive.

For the eleven extra transport probes, use an isolated test environment
with public egress denied and IPv4 loopback available.

```sh
make test-transport
```

This builds a **test-only** `build/santa-transport` with
`VIXEN_TEST_TRANSPORT` and runs the kit's `--mock-aoc` group. Only that
build uses `SANTA_CONFORMANCE_AOC_ORIGIN` to route the expected puzzle
origin to the local fixture server. Do not set a real session token for
testing or deploy the test binary. The result is `build/transport.json`.

## Embedding

Include `vixen.hpp`, build `build/generated.hpp` with Make, add the build
directory to the include path and compile `vixen.cpp` once. The engine API
works with UTF-8 source and returns a §11.3 JSON result.

```cpp
vixen::Options options;
options.core = true;
std::string json;
int status = vixen::run("let f = _ * 2; f(21)", options, json);
```

Use a nonempty entry basename in `options.filename` with an
`options.load` callback to resolve imports. The callback receives
normalized entry-relative names and fills the source buffer. A virtual
file host must reject paths that escape its root, including leading
`../`. With `options.external` enabled, `options.read` supplies the host
read policy. The optional progress and text callbacks receive synchronous
output without a final LF. See the [firmware guide](firmware/README.md)
for board settings, serial framing and emulator instructions.

## Implementation notes

`compiler.inc` scans UTF-8, parses expressions and patterns, and lifts
placeholder regions. `runner.inc` checks sections and links all reachable
modules before user code runs. The evaluator in `vm.inc`, `execute.inc`,
`call.inc` and `pattern.inc` represents calls, pulls and matches as
resumable frames. Tail calls reuse an application frame. Match probes
remember observations at each structural path. Branch snapshots record
and roll back cell writes, memo entries and module-cache changes.

`values.inc` contains the tagged values and iterative tracing collector.
Short List literals and pairs produced by traversal use three-word slots
in reusable pages. The collector traces their members and recycles
unreachable slots. A zero-argument closure that reads one name can hold the
live binding alone. This lets the collector reclaim the rest of its frame.
Strings retain a grapheme index across unit-aligned substring operations.
Small integer arithmetic promotes to signed arbitrary-precision decimal
digits before overflow. Decimal arithmetic uses binary64.

`collections.inc` implements append-only stores, persistent page trees
and hash tables for ordered collections. A List slice records an offset
and length. A Dictionary index records key offsets in insertion order.
Memo caches use the same indexed lookup, with argument Lists as keys.

`generate.py` embeds the released `stdlib/standard.santa` source plus
argument descriptions for diagnostics. At startup Vixen installs the
eleven operators and eleven public services and evaluates the library
definitions in order. The default engine can step `uncons` directly,
answer `size` for stored collections, strings and bounded ranges,
perform in-bounds List writes for `assoc` and test Set and Dictionary
membership directly for `includes?`. A membership test leaves the shared
insertion order available for a subsequent `push`. An explicit
`SANTA_CONFORMANCE_LIBRARY` path selects source mode and disables
these shortcuts, including when it names identical source.
An unreadable override fails the invocation.

Unicode 15.1.0 property and case data are included in `unicode.inc`
under the [Unicode license](UNICODE-LICENSE.txt). Normal builds are
offline. To reproduce the tables, run the command below with internet
access or pass a directory containing the six UCD files by basename.
The generator verifies their SHA-256 checksums.

```sh
python3 unicode_tables.py > build/unicode.inc
cmp unicode.inc build/unicode.inc
```

## Resource limits

| Limit | Desktop | ESP32-S3 |
| --- | ---: | ---: |
| Active user calls after tail elimination | 2,048 | 256 |
| Parser nesting units across expressions, patterns and bodies | 512 | 72 |
| Nested import edges | 256 | 24 |
| Nested regex groups | 128 | 128 |

These are upper bounds. Available heap and native stack can impose
earlier limits, particularly on a microcontroller. Use PSRAM for the
firmware. The desktop CLI targets the §7.2 nesting requirement. The
embedded entry point has a lower limit. Source offsets, instruction
indices and collection extents use signed 32-bit indices. Unbounded
traversals can run indefinitely. The caller supplies any wall-clock
or process memory limit. The implementation does not provide isolation
from resource exhaustion.
