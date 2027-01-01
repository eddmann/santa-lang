# Santa engines

Each directory contains one implementation of the [same language](../language/).
Use the lower-case name from the [registry](engines.json) for `IMPL`,
`./santa --impl`, report keys and Inside Santa chapters. The registry also
records executable paths, targets, preview status and scaling policy.

From the repository root on Linux, install Make, Python 3.10+, Rust and Cargo
for Tinsel plus the selected toolchain below. Follow each engine's README
for exact versions and native dependencies.

| Engine | Additional toolchain | Inside the engine |
| --- | --- | --- |
| [Dasher](dasher/) | WAT + Node.js | [WasmGC evaluator over linked IR](dasher/ARCHITECTURE.md) |
| [Dancer](dancer/) | Rust | [Register bytecode VM](dancer/ARCHITECTURE.md) |
| [Prancer](prancer/) | Erlang / OTP | [BEAM compiler](prancer/ARCHITECTURE.md) |
| [Vixen](vixen/) | C++20 | [Portable VM](vixen/ARCHITECTURE.md) |
| [Comet](comet/) | SBCL | [Common Lisp compiler](comet/ARCHITECTURE.md) |
| [Cupid](cupid/) | OCaml | [Tree-walking interpreter](cupid/ARCHITECTURE.md) |
| [Donner](donner/) | Java 25 | [JVM compiler](donner/ARCHITECTURE.md) |
| [Blitzen](blitzen/) | Racket | [Racket language compiler](blitzen/ARCHITECTURE.md) |
| [Rudolph](rudolph/) | Rust + LLVM | [Native compiler](rudolph/ARCHITECTURE.md) |

```sh
make build IMPL=dancer
./santa --list
./santa --impl dancer examples/fundamentals/double.santa
./santa --impl dancer -t dialects/sleigh/examples/aoc2022_day01.sleigh
"$(make -s cli-path IMPL=dancer)" --version -o json
```

`make build` selects Dancer. `IMPL=standard` builds seven engines.
`IMPL=all` includes the Dasher and Blitzen previews. Each desktop command
is named `santa`. The repository launcher forwards Santa programs to that
command and translates Sleigh using the selected host. Set `SANTA_IMPL`
to choose a default for the launcher. Use `make cli-path` with one engine
to locate its CLI directly. Every build installs [Tinsel](../tooling/tinsel/)
beside the executable for `fmt` and `check`.

## Different targets

- Dancer also builds to WebAssembly for the [playground](../website/).
  Dasher implements evaluation in hand-written WAT. Its host supplies I/O.
  [Compiling Santa](../reference/compiler/) generates WebAssembly in Santa
  and shares [runtime modules](../shared/wasm/) with Dasher.
- [Vixen firmware](vixen/firmware/) runs on the ESP32-S3. The board and
  emulated UART have separate builds and checks from the desktop CLI.
- The [reference projects](../reference/) have their own verification
  targets. Sleigh is a [dialect](../dialects/sleigh/) available across engines.

## Verify a build

`make test IMPL=dancer` runs local tests and checks the language suite.
Use `make smoke` for selected fixtures, `make conformance` for all profiles
and `make compare-core` to check both library paths. Each accepts the same
selector. The [build guide](../tooling/) describes CI and the full Linux
checks. For a new implementation, start with the [standalone kit](../language/)
and add the registry entry and [integration checks](../.agents/skills/santa-integrate-engine/SKILL.md)
once its own adapter can run the suite.
