# Cupid · santa-lang 2.0 in OCaml

A tree-walking interpreter for [santa-lang 2.0](../../language/specification.md)
with Core, Advent of Code Runner and CLI support. Cupid targets conformance
revision `2.0.0`. See
[Architecture](ARCHITECTURE.md) for the evaluation model and optimisations.

The symlinks in `stdlib` let Dune track the
[shared library](../../stdlib/standard.santa) and its
[argument types](../../stdlib/arguments.txt) as build dependencies.
Use a checkout with symbolic links enabled.

When a file imports `"./math.santa"`, Cupid resolves it beside that file,
checks its dependencies and evaluates its body on first use. Run the
entry file by path to enable resolution. Every file inherits the shared
library automatically.

An error inside an imported file names it, as in
`Type error in lib/grid.santa, line 4, column 9`.
Structured results put the same path in the `file` field of the location and
of each frame. It is relative to the entry file's directory and absent for
the entry itself.

## Build and run

Run these commands from `implementations/cupid/`. Use OCaml 5, Dune 3.6 or newer, Zarith with GMP, Yojson and Make. The
verified build used OCaml 5.3.0, Dune 3.17.2 and Zarith 1.14 on 64-bit
Linux. With an active OCaml 5 opam switch, run

```sh
opam install dune zarith yojson
make
make check
./santa -e 'let product = fold(1, *); 1..=6 |> product'
printf 'part_one: 6 * 7\npart_two: 77\n' | ./santa -o json
./santa --test --slow --output jsonl -e 'part_one: input + 1; test: {input: 41; part_one: 42}'
```

Run `./santa --help` for supported input, output, version and testing options.
With a source file, place the path last. The exit statuses are 0 for success,
1 for invocation errors and failed output, 2 for language errors and 3 for completed tests
with mismatches. The native executables can be moved after building. Keep
the dynamic system libraries (including GMP) available. Network reads
also need `curl` 7.55 or newer on PATH.

## Format and check

Run `make tinsel IMPL=cupid` from the monorepo root to install the optional
[Tinsel tools](../../tooling/tinsel/) beside Cupid. From this directory,
use `./santa fmt file.santa` to print formatted source and
`./santa check --types file.santa` to inspect inferred types without running
the program. Run either command with `--help` for options.

The production CLI looks for `tinsel` beside `santa`, then on PATH.
It passes the subcommand and arguments through and preserves Tinsel’s exit
status. Use `./santa -- fmt` or `./santa -- check` to run files with those names.

## Entry points and bootstrap

- `santa` is the production CLI. It provides the standard external
  functions `puts` and `read`.
- `santa-core` is the section-free adapter. It rejects all sections before
  evaluation and omits CLI externals. Its output follows the same script
  protocol. For embedding, call
  `Santa_lang.Runner.core ~standard:Santa_lang.Standard.source source`
  and use `Santa_lang.Value.display` on the result. Static failures raise
  `Syntax.Static`, dynamic failures `Value.Error`.
- `santa-mock` is solely for the authenticated transport tests. Run it
  with external networking disabled and only synthetic credentials. It
  rewrites the exact puzzle HTTPS origin to a loopback HTTP origin from
  `SANTA_CONFORMANCE_AOC_ORIGIN`. The production CLI ignores that variable.

Dune places the exact contents of `standard.santa` into the executable.
Every fresh interpreter parses and evaluates it in order using only the
11 operators and 11 public services as initial bindings. Its 72 definitions
stay in the captured standard environment.

The Core adapter supports two library modes.

- **Optimized** runs the embedded library with guarded specializations.
  Leave `SANTA_CONFORMANCE_LIBRARY` unset for this mode.
- **Source** reads the file named by `SANTA_CONFORMANCE_LIBRARY` and executes
  the Santa definitions without library specializations. This applies even
  when the file is byte-for-byte identical to the embedded library. An
  unreadable file fails the invocation. For the same behavior when embedding,
  pass `~optimized:false` to `Runner.core`.

The production CLI and mock transport always use the embedded library and
ignore this test-only variable.

## Performance checks

Run the shared public benchmarks after `make`. On Linux, the following
command records CPU, elapsed time and peak resident memory for numeric loops,
snapshot-preserving edits and two large indexed workloads at scaled sizes.

```sh
python3 ../../benchmarks/run.py --rss --case numeric-loop --case constant-fill \
  --case aoc-2020-15 --case aoc-2020-23 --report /tmp/cupid-profile.json -- ./santa
```

See [the benchmark guide](../../benchmarks/README.md) for fixed stress sizes
and baseline comparisons. [The architecture guide](ARCHITECTURE.md) explains
when the interpreter can use sealed numeric pages or skip callback dispatch.

## Sequences

The two public sequence operations are `uncons(xs)` and `unfold(seed, step)`.
A step returns `[item, next_state]` to produce an item, or `nil` to finish.
The item may itself be `nil`. A complete traversal follows the stream until
the step finishes. A fresh traversal restarts from the original state.

```sh
./santa -e 'unfold(0, |i| if i < 3 { [i,i+1] }) |> list'
./santa -e '1.. |> map(_ * 2) |> limit(5) |> sum'
./santa -e '1..=3 |> flat_map(|x| [x,x]) |> list'
```

These return `[0, 1, 2]`, `30` and `[1, 1, 2, 2, 3, 3]`. Replace the old
third argument to `unfold` with a call to `limit`, which creates a lazy
prefix. Use `take` to materialize a prefix. The former `bound` function
and `Unbounded` error have been removed. A call to `size` on a lazy
sequence evaluates the actual elements and can run indefinitely.

Demand is observable. For each row, `zip` reads its inputs left to right
until it encounters an exhausted input. Effects from earlier columns of
that unfinished row still occur. A suffix after Rest in a bracket pattern,
negative indexing and spread may all need to read to the end. Use a finite
prefix or external resource limits when running an open source.

## Access and resource limits

Run only trusted programs with the CLI or provide a sandbox. Local reads
use the process's access rights and resolve relative to the source file
or, for inline and stdin input, the working directory. Ordinary HTTP(S)
reads require a working curl installation. The host's TLS trust store,
proxy environment, DNS and network restrictions apply. The timeout is
30 seconds per hop. The adapter checks redirect destinations, allows up
to five ordinary redirects and declines redirects on authenticated reads.

A cache miss for a valid `aoc://YEAR/DAY` needs a nonempty
`SANTA_CLI_SESSION_TOKEN` without whitespace, ASCII controls or semicolons.
The cookie goes only to the exact puzzle origin through the curl process's
standard input. The token is removed from that process's environment.
The HTTP implementation uses no shell evaluation. A successful cache
write uses a temporary file and a hard link in the same directory, so a
filesystem without hard links may leave the input uncached.

Integer arithmetic and range indices use arbitrary precision. A product or
left shift beyond 268,435,456 bits raises `Resource`. The CLI gives the
interpreter 64 MiB of stack, which holds about 200,000 simple nested calls,
fewer when calls pass through library callbacks. Exhausting it with runaway
recursion, deeply nested values or nested syntax also raises `Resource`.
Text diagnostics then show both ends of the stack. Structured results keep the
innermost 4,096 frames and the top level.

A program that needs too much memory also ends in `Resource`. The limit is
4 GiB, or less where the machine has under 8 GiB or a container or
`ulimit -v` allows less. Set `SANTA_CUPID_MEMORY` to a number of MiB to
change it. Values can take at least five eighths of it. The rest leaves room
for garbage between collections. The stack comes on top. For embedding, pass
a limit in bytes to `Santa_lang.Memory.limit`, such as `lazy (256*1024*1024)`.
Without that call there is none. The limit covers evaluation and parsing.
Reading an endless source file still fills the machine. OCaml string and
array sizes and native indices bound materialized collections as well.

Lazy traversal and tail recursion can still run indefinitely. Regex searches
allow 1,024 nested groups and ten million repetition transitions per search.
Exceeding these explicit regex limits raises Resource. The implementation
adds no language extensions, REPL or extra section handlers.

## Verification

`make check` runs independent OCaml regression tests for numeric round
trips, persistent storage, closures, transfers, source-level library
behavior, sequence tails, errors, section rejection and nested snapshot
isolation. Other tests run `santa` with a limit of 64 MiB on programs that
grow without end. Differential tests also compare the specialized library
against the ordinary Santa source. The tests inspect the cursor produced by
`map(id, 1..=3)` to check that the two modes use distinct paths. The
production binaries do not depend on the conformance suite or Python.

From the repository root, run `make compare-core IMPL=cupid` to check both
modes against the same Core fixtures.

Run `dune exec tests/memory.exe` for a CSV comparison of the same
mutation and memoization workload as a script and inside a Runner part.
It samples the OCaml heap after a major collection while the branch is
still open. The drop case returns nil. The retention control keeps every
closure and memo alive and calls them after sampling. Live word deltas
are observations and can be negative when the collector releases
unrelated objects. They measure OCaml heap usage, excluding native
allocations such as GMP storage.

[tools/verify.sh](tools/verify.sh) runs the process-level checks against
the shared [conformance suite](../../conformance/README.md). Optionally
pass the root of an unpacked specification archive as its first argument.
The script needs Python 3.10+, Linux user and network namespaces,
`unshare`, and `ip` for the isolated transport run. It records fresh reports
under `_build/verification/`. Alternatively, run individual checks directly.

```sh
./tools/verify.sh
python3 ../../conformance/run.py --profile core --core-api --library-mode source -- ./santa-core
python3 ../../conformance/run.py --profile core --core-api --dump | dune exec tests/bulk.exe
```

The last command is a fast development check for Core display values and
error codes within one process. Imports resolve only against the files
supplied by each fixture. For host behavior, use the official harness
and the [verified results](../../benchmarks/results/). The CLI profile includes
ordinary Core and Runner cases. The separate filtered reports cover the
three section-free checks and eleven isolated transport checks.
