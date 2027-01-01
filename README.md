<p align="center"><img src="website/public/hat.svg" width="76" alt=""></p>

# santa-lang

**Do a lot with a little.** Santa is a functional language for solving [Advent of Code](https://adventofcode.com/) puzzles.

Three reindeer take turns visiting the even-numbered houses. Who visits the first five?

```santa
let team = cycle(["Dasher", "Dancer", "Prancer"])

1..
  |> filter(_ % 2 == 0)
  |> zip(_, team)
  |> take(5)
  |> dict
```

```text
#{2: "Dasher", 4: "Dancer", 6: "Prancer", 8: "Dasher", 10: "Dancer"}
```

Both the house numbers and the rotating team go on forever. `take(5)` asks for just five deliveries.

## Try it

On Linux, install Make, Python 3.10+, Rust 1.85.1+, Cargo, a C compiler,
pkg-config and the development headers for libcurl, OpenSSL and zlib.

```sh
make build
./santa examples/fundamentals/deliveries.santa
./santa -t examples/advent-of-code/floors.santa
./santa check examples/
./santa --list
```

Dancer is the default. Try `make build IMPL=prancer` and `./santa --impl prancer`
with the same file to run it on BEAM. See [the engine guide](implementations/)
for the required toolchains.

## Explore Santa

- [Write Santa](language/writing.md) through [worked puzzles](examples/advent-of-code/). [Tinsel](tooling/tinsel/) checks programs and applies [Santa formatting](language/formatting.md).
- Read the [philosophy](language/philosophy.md), [specification](language/specification.md) and [standard library](stdlib/standard.santa). The [conformance suite](conformance/) has 5,084 Core cases and 6,021 across all profiles.
- Try [Sleigh](dialects/sleigh/), a Lisp dialect with hygienic macros and a compiler written in Sleigh.
- Build an [interpreter](reference/interpreter/) or a [WebAssembly compiler](reference/compiler/) in Santa. Explore the [executable model in Lean](reference/lean/).

## Nine engines, one language

| Engine | Host | How it runs Santa |
| --- | --- | --- |
| [Dasher](implementations/dasher/) (preview) | WAT + Node.js | WasmGC evaluator over linked IR |
| [Dancer](implementations/dancer/) | Rust | Register bytecode VM |
| [Prancer](implementations/prancer/) | Erlang / OTP | BEAM compiler |
| [Vixen](implementations/vixen/) | C++20 | Portable VM |
| [Comet](implementations/comet/) | SBCL | Common Lisp compiler |
| [Cupid](implementations/cupid/) | OCaml | Tree-walking interpreter |
| [Donner](implementations/donner/) | Java 25 | JVM compiler |
| [Blitzen](implementations/blitzen/) (preview) | Racket | Racket language compiler |
| [Rudolph](implementations/rudolph/) | Rust + LLVM | Native compiler |

[Website and playground](website/) · [Benchmarks](benchmarks/) · [Build and verification](tooling/) · [MIT licence](LICENSE)
