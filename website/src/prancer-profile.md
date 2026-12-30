**Hosted tree-walking interpreter · Santa**

Prancer reads Santa source and evaluates it using Santa functions. Look inside a working interpreter, change a rule and see what happens to the same program. In your browser, Dancer runs Prancer in a fresh WebAssembly worker.

[Build Prancer in 15 lessons](../../inside/prancer/) · [Run a program](../../inside/santa-in-santa/) · [Trace a pipeline](../../inside/?engine=prancer#trace)

## Follow a pipeline

{{double.santa}}

The scanner records the words and their positions. The parser groups the range before the pipes and represents the function as a List tagged `"lambda"`. Evaluating that List produces a closure. On Dancer, the callback doubles 1 through 6 before the sum adds the results. The answer is **42**.

[Inspect the tree](../../inside/prancer/trees/) or [edit how closures capture a scope](../../inside/prancer/closures/).

## Run locally

From the repository root on Linux, use Bash and a built Santa host. These examples use [Dancer](../dancer/).

```sh
make build IMPL=dancer
export SANTA="$PWD/implementations/dancer/target/release/santa"
implementations/prancer/run -e '6 * 7'
implementations/prancer/run --ast -e '2 + 3 * 4'
implementations/prancer/run --walk examples/fundamentals/double.santa
implementations/prancer/run --stdlib examples/fundamentals/double.santa
implementations/prancer/run --self examples/fundamentals/double.santa
implementations/prancer/run -t implementations/prancer/sections.santa
```

The default interpreter prepares simple function bodies as reusable closures. `--walk` follows the tree directly. `--stdlib` evaluates all 72 Santa definitions over 11 public services. `--self` gives the interpreter its own source before it hands the program to the inner copy. All three pipeline runs return 42.

## Explore the modules

Start with [interpreter.santa](../../prancer/interpreter.santa). Its imports trace the route from [parser](../../prancer/parser.santa) through [module resolution](../../prancer/modules.santa) to [evaluation](../../prancer/evaluator.santa). The [last lesson](../../inside/prancer/self/) includes a downloadable project with all the interpreter dependencies.

## What belongs to the host?

Prancer implements scanning, parsing, pattern matching, calls, environments and puzzle isolation. Its host supplies the underlying values, arithmetic, collections and execution of Prancer itself. The local launcher expects trusted source. It implements Core and the puzzle Runner with limited diagnostics and host I/O. The [speed comparison](../../benchmarks/) covers the independent engines.

## Check the implementation

`make check-prancer` checks examples, the plain tree walk, self-interpretation and isolation. `make verify-prancer` also runs the Core fixtures in both library modes and the Runner fixtures. The [Lean model](../../inside/lean/) consumes Prancer's trees and evaluates them independently.

[Interpreter](../../interpreter.santa) · [Runner](../../runner.santa) · [Architecture](../../prancer-architecture.md)
