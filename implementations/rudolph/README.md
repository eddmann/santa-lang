# Rudolph · santa-lang 2.0 LLVM compiler

Compile Santa 2.0 programs to native x86-64 Linux executables. The Rust
front end builds Santa IR, specialises collection operations and emits LLVM
IR. LLVM 19 verifies the module and generates native code in process. The
CLI uses ORC to run the program immediately. A standalone executable links
the runtime and [shared standard library](../../stdlib/standard.santa)
once and can run repeatedly without recompilation.

This implementation targets Core, Runner and CLI from the
[language specification](../../language/specification.md). Its conformance
revision is `2.0.0`. Read [the architecture guide](ARCHITECTURE.md)
to follow a pipeline through the compiler and inspect generated code.

## Build

From the monorepo root, `make build IMPL=rudolph` builds the compiler.
Run `make smoke IMPL=rudolph` for a short check or `make conformance IMPL=rudolph`
for the complete suite. Use `make compare-core IMPL=rudolph` to check the complete
Core suite in source and optimized library modes. Run all examples below from
`implementations/rudolph`.

Use a 64-bit x86 Linux system with Rust and Cargo 1.85 or later, a C toolchain
with `cc`, `ar` and an ELF linker, and the LLVM 19 shared library
(`libLLVM.so.19.1`, e.g. the Debian `libllvm19` package). Set `SANTA_LLVM`
to the library path at build and compilation time if needed. Set `CC` to
select the linker driver. Only the independent LLVM cross-check in
`cargo test` requires Clang 19, configurable with `CLANG`.
Cargo fetches the pinned packages on the first build. Network reads require curl 7.55 or later with HTTPS support.

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
santa --version  # Rudolph 2.0.0
santa -e '1..=6 |> map(_ * 2) |> sum'
santa examples/measurements.santa
santa --test --output jsonl examples/measurements.santa
```

The inline program prints `42`. The measurements example prints both parts,
70 and 12. A bare invocation reads UTF-8 source on stdin. Put switches before
a file name. Use `--` before a dash-leading path. Run `santa --help` for
the switch list. Text, batch JSON and streaming JSON Lines are selected by
`-o text`, `-o json` and `-o jsonl`. Tests use `-t`, with `-s` to include slow
tests. Exit statuses are 0 on success, 1 for invocation or compiler failures,
2 for language errors, and 3 for completed tests with mismatches. A run stops
with status 1 when its output cannot be written, silently if the reader closed
the pipe. Paths can contain any bytes. Other arguments must be UTF-8.

### Format and check source

Run `make tinsel IMPL=rudolph` from the monorepo root to install
[Tinsel](../../tooling/tinsel/) beside the compiler. The production CLI
looks there first, then on `PATH`. Both commands delegate to Tinsel
without loading LLVM or running the Santa program.

```sh
santa fmt examples/measurements.santa
santa check --types examples/measurements.santa
```

Use `santa fmt --help` and `santa check --help` for options. Use
`santa -- fmt` or `santa -- check` to run a file named after a command.

### Inspect the compiler

Choose a **new, distinct file** for each of `--emit-santa-ir`, `--emit-llvm`
and `--compile`. Rudolph refuses existing files, links and duplicate
destinations. An unsuccessful link leaves the other outputs unpublished.

```sh
santa --emit-santa-ir example.sir --emit-llvm example.ll -e '[1,2,3] |> map(_ * 2) |> sum'
grep 'map -> sum' example.sir
grep 'fused list' example.ll
santa --emit-llvm fold.ll tests/collections/fused-fold.santa
grep 'stages=2 sink=fold' fold.ll
santa --emit-santa-ir score.sir tests/collections/coordinate-score.santa
grep '^scalar ' score.sir
santa --emit-santa-ir recursion.sir --emit-llvm recursion.ll tests/functions/direct-recursion.santa
grep '^; inferred' recursion.sir
grep 'call i64 @direct' recursion.ll
santa --emit-llvm edits.ll tests/collections/whole-edits.santa
grep -E 'whole integer each|edit_index = phi' edits.ll
```

The first file shows the checked Santa instructions and their control flow.
The second shows the LLVM module before native optimisation. Both switches
stop before execution. See [Santa IR](ARCHITECTURE.md#santa-ir) for the
meaning of the operands, source positions and fallback paths.

[Whole-program inference](ARCHITECTURE.md#whole-program-inference-and-direct-calls)
guides native call selection and pair construction. Look for `take` where
a caller can transfer ownership of a single-use argument. The runtime can
store coordinate Lists in packed pages and index integer or coordinate
keys in Sets and Dictionaries directly.

### Create a standalone executable

```sh
santa --compile ./measure --emit-llvm measure.ll examples/measurements.santa
./measure
./measure -o json -t
```

Each output switch also works independently. The executable embeds the compiled
program, compiled library and runtime. It accepts test, slow, output, version
and help options. No Santa source, compiler or LLVM installation is needed
to run it. It contains the text of the program and its imports, because a
diagnostic quotes the source line. The LLVM IR contains it too. When moving the compiler itself, keep `libsanta_runtime.a` beside
`santa` to support linking. On Linux the standalone linker discards unreachable
sections and removes dependency debug information while keeping symbols
for sampling. The emitted IR can also be linked manually.

```sh
clang -O2 -fPIC measure.ll target/release/libsanta_runtime.a -lm -ldl -lpthread -o measure-manual
```

A one-shot run needs neither a linker subprocess nor temporary files.
LLVM emits a position-independent object into memory. ORC resolves the
runtime symbols in the current process. The optional cache uses linked
shared objects, which need a linker and temporary storage that permits
executable mappings. Without them the program runs as if there were no cache.

### Import a Santa file

In a file, `let double = import "./double.santa"` binds the last value of
`double.santa` in the same directory. That file could end with `|n| n * 2`.
Each nested import resolves from its own file. Imported sources may use the
standard library and their own imports. Only the entry program has access
to CLI services and puzzle sections. Standalone builds include the linked
bodies and need no dependency files at runtime.

Inline source, stdin and the source-only compiler APIs have no resolver.
For embedding, `compiler::compile_with_resolver(source, entry, core, reader)`
takes an entry path and a callback receiving normalized paths and returning
`Option<Vec<u8>>`. The host decides which files it exposes.

### Reuse compiled modules

Set `SANTA_RUDOLPH_CACHE` to an absolute path under a trusted private
directory to reuse a shared object between CLI runs. For example, on Linux
with a private home directory and an existing `~/.cache` directory, run

```sh
export SANTA_RUDOLPH_CACHE="$HOME/.cache/santa-rudolph"
santa examples/measurements.santa
santa examples/measurements.santa
```

Rudolph creates the final directory with mode 0700. It ignores a directory
owned by a different user or accessible by group or others. Treat the cache
as executable code. Only use storage you control. Generated IR contains
program literals. Cache entries also contain the original source. The cache
has no automatic eviction. Each entry records the length and digest of its
module, and Rudolph replaces one that does not match. You can discard entries between runs or unset
the variable to disable it.

The driver bypasses this single-source cache when the text contains
`import` to ensure edits to dependencies are always visible.
A hit skips parsing, lowering, LLVM and linking. Every execution starts with
fresh bindings and reads its input again. The cache compares the complete
UTF-8 source, compilation mode, compiler executable metadata and
`SANTA_LLVM` setting. Solving a puzzle and running its embedded tests use
distinct entries. Explicit IR exports and standalone builds bypass the cache.
Clear it if you replace LLVM in place. Standalone binaries continue to run
without a cache. Set `SANTA_RUDOLPH_GENERAL=1` to compare
the CLI with integer inlining, scalar entry points, collection word access
and fusion disabled. This development check still uses library specializations.
Use Core conformance in source mode to exercise every Santa library body
without those replacements.

## Sequences

`uncons(xs)` returns nil at the end or a List of the next item and the
remaining iterable. `unfold(seed, step)` creates a lazy sequence. Each call
to step takes one state and returns nil to finish or a List of the item
and next state. A nil item is valid. These are the two public traversal
operations.

```santa
let xs = unfold(1, |n| if n <= 3 { [n,n+1] })
xs |> flat_map(|n| [n,n]) |> list  // [1, 1, 2, 2, 3, 3]
1.. |> limit(3) |> sum             // 6
```

Use `limit(n, xs)` for a lazy prefix and `take(n, xs)` to materialize a
prefix. A complete traversal, negative index, spread or pattern suffix
can run indefinitely on an open source. Apply a prefix limit before those
operations when appropriate. A filter that never finds a match can still
block the first pull.

Each traversal runs the producer independently. Zip reads columns left
to right and stops at the first exhausted column. Earlier columns may have
already run their callbacks for a discarded row. Skip and by can also
invoke callbacks on discarded items.

## Host access and limits

The CLI provides `puts` and `read`. It has the process's local file permissions
and HTTP(S) connectivity. Relative files and puzzle caches use the source
file's directory, or the working directory for inline source, stdin, and
standalone executables. Ordinary requests go through curl with system trust,
a 30-second timeout per hop and up to five redirects. Puzzle requests use
`SANTA_CLI_SESSION_TOKEN` only for a canonical Advent of Code URL on cache
miss. The token must be a single nonempty cookie value without whitespace,
control characters or semicolons. It travels to curl via a pipe. Authenticated
redirects are declined. Use OS isolation for untrusted programs.

The compiler limits nested syntax and operator chains to 256. The runtime
limits nested non-tail calls of user functions to 4,096. Library functions
and lazy stages between them do not count. All of them share a thread stack
of 1 GiB. Where `ulimit -v` allows less than 8 GiB it is an eighth of that,
but at least 64 MiB. The system commits its pages as a program reaches them.
The full stack leaves 1 MiB for each of 1,024
nested user calls, enough for a function of several thousand lines. A program
that would exceed the stack gets a `Resource` error like any other limit.
Proper tail transfers reuse the dispatcher. Repetition with `*` permits up
to 16,777,216 output bytes or list elements, and joining two Strings with `+` up
to 1 GiB. A product or left shift can have at most 33,554,432 bits. Repeating a single packable
integer or nil in a List supports up to 33,554,432 elements. All single-element
repetitions of 128 elements or more share a uniform page until an update
needs a distinct page. Repeated integer writes can switch a uniquely
edited list to a dense array. Its
first split into independent versions may temporarily retain both the
array and the persistent pages. See [execution and storage](ARCHITECTURE.md#execution-and-storage).
Regex limits are 256 levels of
groups, 100 million search steps, and 128 MiB of logical saved state.
Resource exhaustion beyond these checks is subject to the operating system
and toolchain. A location promoted into a long-running caller can remain
until that caller exits or reaches a tail collection. Changed older
locations and tables are conservative roots for the entire call. A reachable
memo table keeps all its entries. String slices retain the backing string
and its grapheme table.
Hashing a composite key still visits its elements, down to 1,024 levels of
nested Lists. Data can nest as deeply as memory allows for equality, display
and release. Only a Set inside Sets is limited, to 1,000 levels. Very large
programs and expensive source-level traversals can be costly.

## Verification

These scripts use this implementation's `target/release/santa` and matching
runtime archive, even when the environment sets a shared Cargo target path.

```sh
cargo build --release --locked --target-dir target
cargo test --release --locked --target-dir target
tests/standalone.sh
python3 tests/checked.py
python3 tests/ownership.py
```

The differential check generates integer expressions and traversals, verifies
loop eligibility, and compares both ORC and linked output, console effects, and
diagnostics with the general emitter. Each case must succeed or report its
declared error code. The check also compares specialized calls with
the same Santa definitions loaded as ordinary user closures. Use Python 3.10
or later. The ownership checks compare peak and final store counts while
varying repetition count. They retain a thousand escaping readers as a
control and exercise nested writes, lazy tails, memoization, recursion,
Break and Runner snapshots under forced tail collection.

Compare two release builds on nine function workloads or twenty-four
[collection workloads](tests/collections). The script checks
each answer and prints median whole-process CPU milliseconds over seven
paired runs. It excludes compilation and includes process startup.
The collection cases include [memoized List keys](tests/collections/memo-rows.santa),
[packed List equality](tests/collections/packed-equality.santa),
[balanced List growth](tests/collections/packed-growth.santa),
[read-only dense scans](tests/collections/dense-scan.santa),
[whole-loop dense edits](tests/collections/whole-edits.santa),
[a scalar accumulator](tests/collections/whole-accumulator.santa),
[ordered vector keys](tests/collections/vector-index.santa),
[range skipping](tests/collections/skip-range.santa),
[repeated regex searches](tests/collections/captures.santa),
[partial callbacks](tests/collections/partial-callback.santa) and
[packed writes with a live snapshot](tests/collections/packed-access.santa).
Keep each compiler next to its own `libsanta_runtime.a` when comparing releases.

```sh
python3 tests/functions/bench.py /path/to/previous/santa target/release/santa
python3 tests/functions/bench.py --collections /path/to/previous/santa target/release/santa
```

The [shared conformance suite](../../conformance/README.md) checks the
production CLI, the section-free Core API and a loopback-only transport
adapter. Write reports into the ignored Cargo build directory.

```sh
python3 ../../conformance/run.py --profile cli --library-mode optimized \
  --report target/cli.json -- "$PWD/target/release/santa"
python3 ../../conformance/run.py --profile core --core-api --match '^coreapi[.]' --library-mode optimized \
  --report target/core.json -- "$PWD/target/release/santa-core"
python3 ../../conformance/run.py --profile cli --mock-aoc --library-mode optimized --match '^transport[.]' \
  --report target/transport.json -- "$PWD/target/release/santa-transport"
```

`santa-core` has no CLI external bindings. Without `SANTA_CONFORMANCE_LIBRARY`
it uses the bundled library with native replacements enabled. Setting the
variable to a file requests source mode. Every library function then runs
its Santa definition, including `assoc` in assignments. Rudolph reads the
file and reuses the compiled definitions when the bytes match the bundled
source. A different file is compiled and loaded separately. Missing or
unreadable files fail. The production CLI ignores this variable.

`santa-transport` is a test executable. It accepts only numeric
loopback HTTP destinations and maps the exact puzzle origin to the loopback
port configured in `SANTA_CONFORMANCE_AOC_ORIGIN`. The production CLI ignores
this variable. Run mock transport checks with public network access denied.
