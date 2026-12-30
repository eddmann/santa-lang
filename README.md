<p align="center"><img src="website/public/hat.svg" width="76" alt=""></p>

# santa-lang 2.0

**Do a lot with a little.** Santa is a functional language for solving [Advent of Code](https://adventofcode.com/) puzzles. Compose ordinary functions into a vocabulary for the problem at hand.

```santa
let square = |n| n * n

1..
  |> filter(|n| n % 2 == 0)
  |> map(square)
  |> take(5)
  |> sum
```

The answer is `220`. The open range produces only the values needed for the first five even squares.

[Getting started](#run-santa) · [Language guide](language/README.md) · [Writing Santa](language/writing.md) · [Formatting Santa](language/formatting.md) · [Specification](language/specification.md) · [Standard library](stdlib/) · [Examples](examples/) · [Idiomatic puzzle solutions](examples/advent-of-code/) · [Contributing](CONTRIBUTING.md)

## Run Santa

Pick one implementation. For a build with Tinsel, you need Make, Python 3.10+, Rust 1.85+, Cargo and the toolchain listed in its guide. For Dancer on Linux, install Rust 1.85.1+, Cargo, a C compiler, pkg-config and development headers for libcurl, OpenSSL and zlib. Then run from this checkout.

```sh
make build IMPL=dancer
export PATH="$PWD/implementations/dancer/target/release:$PATH"
santa -e '1..=6 |> map(_ * 2) |> sum'
santa examples/fundamentals/squares.santa
santa -t examples/advent-of-code/floors.santa
```

## Use another file

The standard library is always in scope. To share your own code, return a
value from a file and [import it](language/specification.md#33-file-imports)
relative to the file that uses it.

```santa
// math.santa
let double = _ * 2
#{double}
```

```santa
// main.santa
let #{double} = import "./math.santa"
1..=6 |> map(double) |> sum
```

Run `santa main.santa` to get `42`. Santa checks dependencies before
execution. The first use evaluates the module and later uses share the result.

## Format and check with Tinsel

Every `make build` installs [Tinsel](tooling/tinsel/) beside the selected engine.
Both commands work offline and leave your code untouched unless you use `fmt --write`.

```sh
santa fmt --check examples/
santa fmt --diff examples/
santa check examples/
santa check --types -e 'let double = |Integer(x)| x * 2'
santa check --json examples/fundamentals/groups.santa
```

Use `fmt --check` to check layout and [`check`](tooling/tinsel/CHECKING.md) to
find likely errors without running a program. Use `make tinsel` to build
standalone `tinsel fmt` and `tinsel check`. The [playground](website/) offers
the same **Format** and **Check** actions in your browser.
Read [Writing Santa](language/writing.md) for idioms and
[Formatting Santa](language/formatting.md) for layout rules.

## Six implementations

Five engines can run a Santa program on their own. The sixth, **Prancer**, is written in Santa and runs on one of the others. All six can evaluate the same [72 Santa definitions](stdlib/standard.santa) over 11 public services.

| Reindeer | Build selector | Execution model | Read the code |
| --- | --- | --- | --- |
| [Cupid](implementations/cupid/) | `cupid` | Tree-walking interpreter in OCaml | [Evaluator](implementations/cupid/ARCHITECTURE.md) |
| [Dancer](implementations/dancer/) | `dancer` | Register bytecode VM in Rust, also compiled to WebAssembly | [VM](implementations/dancer/ARCHITECTURE.md) |
| [Rudolph](implementations/rudolph/) | `rudolph` | Rust and LLVM compiler that executes native code in memory or emits an executable | [Code generation](implementations/rudolph/ARCHITECTURE.md) |
| [Donner](implementations/donner/) | `donner` | Java 25 compiler targeting JVM bytecode | [Class files and JARs](implementations/donner/ARCHITECTURE.md) |
| [Olive](implementations/olive/) | `olive` | Erlang compiler targeting BEAM | [Modules](implementations/olive/ARCHITECTURE.md) |
| [Prancer](implementations/prancer/) | Hosted | Interpreter in Santa with a puzzle Runner | [Tree walker](implementations/prancer/ARCHITECTURE.md) |

For the five independent engines the lowercase reindeer name is the directory, `IMPL` selector, report key and website route. Build and test commands default to all five. Each builds a CLI called `santa`. Run `santa --version` to see which one is on your path, or use `santa --version -o json` for the `reindeer` and `version` fields.

```sh
make build IMPL=rudolph
implementations/rudolph/target/release/santa --version
make test IMPL=cupid
make smoke IMPL=olive
make build IMPL=donner
```

[Implementation names and executable paths](implementations/engines.json) are shared by the build tooling and website. All five share Tinsel for formatting and checking.

## Build Santa in Santa

Start with a calculator and work up to an interpreter that can read its own source.
Follow the [website setup](website/README.md#build-from-the-repository-root), run `make serve` and open [Building Santa in Santa](http://localhost:3000/inside/prancer/).
In 15 lessons you can inspect a program’s tokens, change the parser,
watch the tree change and try your own code. Each lesson adds a file to
a runnable project. Shared edits follow you between lessons in this tab.
Download a chapter to run the same files locally.

For the [local version](implementations/prancer/), build Dancer on Linux and try
the same expression through the parser and the evaluator.

```sh
make prancer OPTIONS='--ast -e "2 + 3 * 4"'
make prancer OPTIONS='--walk -e "2 + 3 * 4"'
```

The tree puts multiplication under addition, giving `14`. Change the binding
powers in [lesson 4](http://localhost:3000/inside/prancer/precedence/) and try it again.

## Compare the engines

[Read the measurements](benchmarks/results/) or run `make serve` and open
[/benchmarks/](http://localhost:3000/benchmarks/). The chart separates fresh
CLI runs from a prebuilt Rudolph executable. Switch between CPU time, elapsed
time and peak memory, inspect all three trials or run the program yourself.

The puzzle comparison covers 156 complete programs. Silver requires all five
engines to finish correctly under 12 CPU seconds in each of three trials.
Gold requires Rudolph to finish correctly under 5 CPU seconds in each trial.
The [scorecard](benchmarks/README.md#repeat-a-local-puzzle-corpus) explains how to measure your own solutions.

## Explore the repository

- [Language](language/) defines the grammar, semantics, standard library contract and style guides.
- [Standard library](stdlib/) contains the shared Santa source and public service catalog.
- [Examples](examples/) include [ASCII drawings](examples/ascii/) and [worked puzzles](examples/advent-of-code/).
- [Implementations](implementations/) contains all six reindeer. The [reference guide](reference/) connects Prancer to the executable Lean model and proofs.
- [Conformance](conformance/) checks observable behaviour. [Benchmarks](benchmarks/) measure performance separately.
- [Tooling](tooling/) includes Tinsel and the build commands for all five engines.
- [Website](website/) brings these sources together with a browser playground.

## Two ways to study a rule

[Prancer](implementations/prancer/) reads a program, builds its syntax tree and evaluates it in Santa. Give it its own source to run the interpreter twice. [Santa in Lean](reference/lean/) takes the same tree and evaluates it with a separate store, primitives and pattern matcher. See [the proof guide](reference/lean/#laws-about-the-executable-evaluator) for properties of those operations.

With Dancer built on Linux, try the same open range both ways. The result is `220`. The Lean command needs the pinned Lean toolchain and also reports the number of producer calls.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
implementations/prancer/run --self examples/fundamentals/squares.santa
python3 reference/lean/model.py --trace examples/fundamentals/squares.santa
```

## Work in the monorepo

An exported `SANTA` selects a host for Prancer and Lean. The engine checks
use `IMPL` unless you pass an adapter explicitly on the Make command line,
for example `make compare-core SANTA=/absolute/path/to/santa-core`.
Use `make verify-lean OPTIONS="--scope all"` to inspect unsupported cases as well.
This strict comparison fails while multi-file evaluation remains outside the model.

| Command | Outcome |
| --- | --- |
| `make cli-path IMPL=dancer` | Print the absolute path to the selected CLI without building it |
| `make check-tinsel` | Test both tools against source fixtures, examples and the standard library |
| `make check-tools` | Also verify both commands through production engine CLIs |
| `make check-spec` | Validate grammar, catalog, fixtures and harnesses with Python alone |
| `make test IMPL=dancer` | Check the suite, run native tests, verify the shared examples and check that common puzzle shapes scale |
| `make smoke IMPL=dancer` | Check all library successes, a syntax case, Runner, CLI, Core API and mock transport |
| `make conformance IMPL=dancer` | Run all 5,975 automated cases and write reports to `build/conformance/` |
| `make compare-core IMPL=all` | Check the source library and optimised execution against the same 5,071 Core cases per engine |
| `make benchmark IMPL=dancer OPTIONS="--suite stdlib --rss"` | Measure micro, stdlib or aoc workloads under `build/benchmark/` |
| `make spec` | Export the [implementer packet](language/README.md#distribution) |
| `make website` / `make serve` | Build or serve the [website](website/) with Node 18+, Dancer and Tinsel in WebAssembly |
| `make check-prancer` · `make verify-prancer` | Run the interpreter examples or the full Core and Runner comparison |
| `make check-lean` · `make verify-lean` | Check the proofs and examples or also compare single-file Core fixtures |
| `make check-website` | Check links, guides, playground, worked puzzles and benchmark comparisons in Chromium |

See [the fixture protocol](conformance/), [benchmark methodology](benchmarks/), [design principles](language/philosophy.md) and [the reasons behind the rules](language/decisions.md). The language edition is 2.0. The conformance suite and all five engines use version `2.0.0`. The [changelog](CHANGELOG.md) summarises the changes in 2.0.

## License

The santa-lang source code, specification, documentation and examples are available under the [MIT License](LICENSE). Third-party materials, including Unicode data and website fonts, retain their own licenses.
