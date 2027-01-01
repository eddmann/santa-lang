**Hosted tree-walking interpreter · Santa**

The interpreter reads Santa source and evaluates it using Santa functions. Look inside a working interpreter, change a rule and see what happens to the same program. In your browser, Dancer runs the interpreter in a fresh WebAssembly worker.

[Build an interpreter in 15 lessons](../../inside/interpreter/) · [Run a program](../../inside/santa-in-santa/) · [Trace a pipeline](../../inside/?engine=interpreter#trace)

## Follow a pipeline

{{double.santa}}

The scanner records the words and their positions. The parser groups the range before the pipes and represents the function as a List tagged `"lambda"`. Evaluating that List produces a closure. On Dancer, the callback doubles 1 through 6 before the sum adds the results. The answer is **42**.

[Inspect the tree](../../inside/interpreter/trees/) or [edit how closures capture a scope](../../inside/interpreter/closures/).

## Run locally

From the repository root on Linux, use Bash and a built Santa host. These examples use [Dancer](../../implementations/dancer/).

```sh
make build IMPL=dancer
export SANTA="$PWD/implementations/dancer/target/release/santa"
reference/interpreter/run -e '6 * 7'
reference/interpreter/run --ast -e '2 + 3 * 4'
reference/interpreter/run --walk examples/fundamentals/double.santa
reference/interpreter/run --stdlib examples/fundamentals/double.santa
reference/interpreter/run --self examples/fundamentals/double.santa
reference/interpreter/run -t reference/interpreter/sections.santa
```

The default interpreter prepares simple function bodies as reusable closures. `--walk` follows the tree directly. `--stdlib` evaluates all 72 Santa definitions over 11 public services. `--self` gives the interpreter its own source before it hands the program to the inner copy. All three pipeline runs return 42.

## Explore the modules

Start with [interpreter.santa](../../reference/interpreter/interpreter.santa). Its imports trace the route from [parser](../../shared/santa/frontend/parser.santa) through [module resolution](../../reference/interpreter/modules.santa) to [evaluation](../../reference/interpreter/evaluator.santa). The [last lesson](../../inside/interpreter/self/) includes a downloadable project with all the interpreter dependencies.

## What belongs to the host?

The interpreter implements scanning, parsing, pattern matching, calls, environments and puzzle isolation. Its host supplies the underlying values, arithmetic, collections and execution of the interpreter itself. The local launcher expects trusted source. It implements Core and the puzzle Runner with limited diagnostics and host I/O. The [speed comparison](../../benchmarks/) covers the independent engines.

## Check the implementation

`make check-interpreter` checks examples, the plain tree walk, self-interpretation and isolation. `make verify-interpreter` also runs the Core fixtures in both library modes and the Runner fixtures. The [Lean model](../../inside/lean/) reads trees from the same parser and evaluates them independently.

[Interpreter](../../interpreter.santa) · [Runner](../../runner.santa) · [Architecture](../../interpreter-architecture.md)
