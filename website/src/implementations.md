Santa has **nine desktop engines**. A plain `make build` builds Dancer. Choose `make build IMPL=standard` for the seven standard engines or `make build IMPL=all` to include [both previews](#preview-engines).

**[Try Dasher in the browser](../playground/#example=double.santa)** to run your first pipeline. For a local build, choose an engine based on how you want to run or study your program.

| Engine | How it runs | Why choose it | Cost to consider |
| --- | --- | --- | --- |
| [Cupid](cupid/) | OCaml walks an expression tree | Trace evaluation or run short scripts | Repeated tree traversal and dynamic calls in loops |
| [Dancer](dancer/) | Rust compiles to register bytecode | Use the same VM on the CLI and the web, inspect bytecode | Instruction dispatch and dynamic values |
| [Rudolph](rudolph/) | LLVM runs native code in memory or emits a standalone program | Inspect Santa and LLVM IR or reuse one binary many times | Compilation and linking on x86-64 Linux |
| [Donner](donner/) | Java 25 emits JVM class files | Inspect methods or distribute an executable JAR | JVM startup, garbage collection and warmup |
| [Prancer](prancer/) | Erlang/OTP compiles a BEAM module | Study closures, process isolation and garbage collection | Starting the VM and compiling a module for each CLI invocation |
| [Comet](comet/) | SBCL compiles generated Common Lisp into native code | Study closures and shared List storage | Compiling each new script and loading a Lisp image |
| [Vixen](vixen/) | A C++ VM runs on a computer or ESP32-S3 | Explore memory limits or send source over a serial link | Instruction dispatch and a limited device heap |
| [Dasher](dasher/) · preview | WebAssembly text implements the compiler and runtime | Download a compiled module from the playground | Needs a modern Wasm engine and host imports |
| [Blitzen](blitzen/) · preview | A Racket language reader and compiler | Trace Santa calls in Racket or use `#lang santa` | Racket startup and compilation |

## Switch engines

Each independent engine builds a command named `santa`. Use the lowercase reindeer name to select it. From the repository root, try the same program with two engines.

```sh
for engine in cupid dancer
do
  make build IMPL="$engine"
  cli=$(make -s cli-path IMPL="$engine")
  "$cli" --version
  "$cli" examples/fundamentals/double.santa
done
```

Both runs produce `42`. Try `rudolph`, `donner`, `prancer`, `comet` or `vixen` next. All nine desktop builds use [Tinsel](../tinsel/) for `santa fmt` and `santa check`.

## Preview engines

Use an explicit selector to try either compiler from a Linux checkout. Both can run Santa and [Sleigh](../learn/sleigh/). Follow [Dasher’s Wasm calls](../inside/?engine=dasher#trace) or [Blitzen’s Racket forms](../inside/?engine=blitzen#trace) in Inside Santa. See [all nine engines on Advent of Code](../benchmarks/#candidate). The historical pipeline comparison below covers seven.

```sh
make build IMPL=dasher
./santa --impl dasher examples/fundamentals/double.santa
make build IMPL=blitzen
./santa --impl blitzen examples/fundamentals/double.santa
```

## What changes when you switch?

The parser, execution model and memory management change. The language, all 83 library functions and the puzzle Runner contract stay the same. Each engine supplies 11 public services and can evaluate the other 72 definitions directly from Santa. Optimised paths must preserve their behaviour.

[Inside Santa](../inside/) follows the same six-number pipeline through the nine engines and a hosted interpreter. Compare how each represents the function, traverses the range and computes the sum.

## How can I check a rule?

[Run the reference interpreter](../inside/santa-in-santa/), [build an interpreter](../inside/interpreter/) or [compile Santa to WebAssembly in Santa](../inside/compiler/). [Santa in Lean](../inside/lean/) evaluates its trees independently and proves properties about the evaluator. Each of the nine independent engines has its own parser and CLI.

## What about speed?

At [Santa `{{measured.santa[:8]}}`](../results/revisions.json), each standard engine started a fresh CLI, doubled 8,000 integers and summed the results. The answer was `64008000`. Each figure is the [median of three runs](../benchmarks/#how-to-read-the-chart) on shared hardware.

| From source | CPU | Elapsed | Peak RSS |
| --- | ---: | ---: | ---: |
{% for e in engines if e.id in pipeline -%}
{% set run = pipeline[e.id] -%}
| [{{e.name}}]({{e.id}}/) | {{run.cpu.median|reading}} ms | {{run.wall.median|reading}} ms | {{run.peak.median|reading}} MiB |
{% endfor %}
Vixen’s measurements use its desktop CLI. Startup can dominate short scripts. If you run the same program repeatedly, compare a prebuilt Rudolph executable or explore [Donner’s persistent JVM](donner/).

[Change the workload](../benchmarks/) or [compare whole puzzles](../benchmarks/#puzzles) from [Advent of Code `{{measured['advent-of-code'][:8]}}`](https://github.com/eddmann/advent-of-code/tree/{{measured['advent-of-code']}}).

## Implementation guides

Each guide lists its dependencies, build commands and a worked pipeline.
