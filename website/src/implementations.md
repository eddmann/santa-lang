Santa has **six implementations**. Five run independently. [Prancer](prancer/) uses one of them to interpret Santa in Santa.

**[Try Dancer in the browser](../playground/#example=double.santa)** to run your first pipeline. For a local build, choose an engine based on how you want to run or study your program.

| Engine | How it runs | Why choose it | Cost to consider |
| --- | --- | --- | --- |
| [Cupid](cupid/) | OCaml walks an expression tree | Trace evaluation or run short scripts | Repeated tree traversal and dynamic calls in loops |
| [Dancer](dancer/) | Rust compiles to register bytecode | Use the same VM on the CLI and the web, inspect bytecode | Instruction dispatch and dynamic values |
| [Rudolph](rudolph/) | LLVM runs native code in memory or emits a standalone program | Inspect Santa and LLVM IR or reuse one binary many times | Compilation and linking on x86-64 Linux |
| [Donner](donner/) | Java 25 emits JVM class files | Inspect methods or distribute an executable JAR | JVM startup, garbage collection and warmup |
| [Olive](olive/) | Erlang/OTP compiles a BEAM module | Study closures, process isolation and garbage collection | Starting the VM and compiling a module for each CLI invocation |
| [Prancer](prancer/) | Santa interprets its own syntax tree | Learn by editing a working interpreter | Requires a host engine and adds interpretation overhead |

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

Both runs produce `42`. Try `rudolph`, `donner` or `olive` next. All five use [Tinsel](../tinsel/) for `santa fmt` and `santa check`.

## What changes when you switch?

The parser, execution model and memory management change. The language, all 83 library functions and the puzzle Runner contract stay the same. Each engine supplies 11 public services and can evaluate the other 72 definitions directly from Santa. Optimised paths must preserve their behaviour.

[Inside Santa](../inside/) follows the same six-number pipeline through all six implementations. Compare how each represents the function, traverses the range and computes the sum.

## How can I check a rule?

[Run Prancer](../inside/santa-in-santa/) or [edit it as you learn](../inside/prancer/). [Santa in Lean](../inside/lean/) evaluates its trees independently and proves properties about the evaluator. The five independent engines each have their own parser and production CLI.

## What about speed?

At [Santa `{{measured.santa[:8]}}`]({{repo}}/tree/{{measured.santa}}), each engine started a fresh CLI, doubled 8,000 integers and summed the results. The answer was `64008000`. Each figure is the [median of three runs](../benchmarks/#how-to-read-the-chart) on shared hardware.

| From source | CPU | Elapsed | Peak RSS |
| --- | ---: | ---: | ---: |
{% for e in engines -%}
{% set run = pipeline[e.id] -%}
| [{{e.name}}]({{e.id}}/) | {{run.cpu.median|reading}} ms | {{run.wall.median|reading}} ms | {{run.peak.median|reading}} MiB |
{% endfor %}
Startup can dominate short scripts. If you run the same program repeatedly, compare a prebuilt Rudolph executable or explore [Donner’s persistent JVM](donner/).

[Change the workload](../benchmarks/) or [compare whole puzzles](../benchmarks/#puzzles) from [Advent of Code `{{measured['advent-of-code'][:8]}}`](https://github.com/eddmann/advent-of-code/tree/{{measured['advent-of-code']}}).

## Implementation guides

Each guide lists its dependencies, build commands and a worked pipeline.
