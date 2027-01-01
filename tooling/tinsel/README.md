# Tinsel

Tinsel is the shared Rust developer toolchain for Santa 2.0. It offers
[canonical formatting](../../language/formatting.md) and
[static checking](CHECKING.md). Both use the same lossless parser and
one-based Unicode source locations. Neither evaluates the program.

## Build and run

With Rust 1.85+ and Cargo, from the repository root, run

```sh
make tinsel
export PATH="$PWD/tooling/tinsel/target/release:$PATH"
echo 'let result=xs|>map(_*2)|>sum' | tinsel fmt
tinsel check --types -e 'let double = |Integer(x)| x * 2'
```

For a standalone installation use `cargo install --locked --path tooling/tinsel/crates/cli`.
The locked dependencies must be available for a first build. Both tools work offline.

`make build IMPL=dancer` builds the engine and installs a sibling `tinsel`.
Use `make tinsel IMPL=dancer` to refresh just the tools. Use `IMPL=all` to
target all nine desktop engines. Each engine forwards an initial
`fmt` or `check` to the sibling executable, falling back to `tinsel` on PATH.
Use `santa -- fmt` or `santa -- check` for source files named after commands.

| Standalone command | Through any engine | Effect |
| --- | --- | --- |
| `tinsel fmt` | `santa fmt` | Format stdin to stdout |
| `tinsel fmt solution.santa` | `santa fmt solution.santa` | Print a formatted copy |
| `tinsel fmt --check .` | `santa fmt --check .` | List files that would change |
| `tinsel fmt --diff .` | `santa fmt --diff .` | Print unified diffs |
| `tinsel fmt --write .` | `santa fmt --write .` | Atomically replace changed files |
| `tinsel check .` | `santa check .` | Report static diagnostics |
| `tinsel check --types file.santa` | `santa check --types file.santa` | Include inferred types |
| `tinsel check --json .` | `santa check --json .` | Produce a machine-readable report |

Use `tinsel fmt --help` or `tinsel check --help` for options. Both read stdin by
default. Earlier formatter invocations such as `tinsel --check .` still work.
Use `tinsel fmt -- -day.santa` to format a name starting with a hyphen.

Formatting takes one path. Directory modes include hidden directories,
skip symlinks and visit regular `.santa` files in sorted order. An explicit file
can have any extension. Status 0 means success, 1 means differences in
check or diff mode or findings in static analysis, and 2 indicates an error.
Invalid files remain untouched. Directory runs continue after formatting errors.
`--write` keeps a file's owner and permission bits. It reports and leaves alone
read-only files and files with other hard links, which replacing would detach.

Preview the standard library with `tinsel fmt --diff stdlib/standard.santa`.
Even whitespace changes its digest. Follow the [library change procedure](../../language/README.md#changing-a-rule)
when adopting a new canonical copy.

## Libraries and browser

The [architecture guide](ARCHITECTURE.md) describes the seven workspace crates.
Use `tinsel_fmt::format_bytes(&[u8])` for verified UTF-8 layout, or
`tinsel_check::check(&str, bool)` for diagnostics and optional inferred types.
For a source file use `tinsel_check::check_with` with its path and a file
reader. The WebAssembly export `check_files(types)` accepts a JSON project
such as `{"entry":"main.santa","files":{"main.santa":"42"}}` through the
same buffer interface as `check_source(types)`. It returns the entry's file
report. With the
`wasm32-unknown-unknown` target installed, `make tinsel-wasm` produces
`website/public/tinsel.wasm`. The [website](../../website/) loads this module
in a worker for both commands. File traversal and replacement stay in the CLI.

## Verification

```sh
make check-tinsel
make check-tools
make tinsel-wasm
node tooling/tinsel/tests/parity.mjs /path/to/solutions
python3 tooling/tinsel/tests/corpus.py --cupid --solutions /path/to/solutions
```

`make check-tinsel` runs workspace tests, including a comparison with Rudolph's
parser on random programs, checks canonical examples, library and source
fixtures, and compares static findings with every conformance result. `make check-tools`
adds production CLI tests. Select one with `IMPL=cupid` or use `IMPL=all` for all nine.
The Node 18+ test compares the seven standard launchers and standalone Tinsel against
WebAssembly, including diagnostics, inferred types, verified bytes and a second
formatting pass. Omit the directory to test the repository examples.
The Python driver optionally compares independent OCaml syntax trees with
Cupid. Both drivers format only disposable copies of local solutions.

Use the [engine suite](../../conformance/README.md) to test runtime semantics.
