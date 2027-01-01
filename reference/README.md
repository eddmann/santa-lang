# Santa 2.0 reference projects

These projects explore the [specification](../language/specification.md)
from three directions. The two Santa projects use an existing engine to
get started. Their results are reported separately from the desktop matrix.

* [Interpreting Santa](interpreter/) reads and evaluates Santa in Santa.
  Follow a [program](../examples/fundamentals/squares.santa) through the
  [parser](../shared/santa/frontend/parser.santa) and [evaluator](interpreter/ARCHITECTURE.md).
* [Compiling Santa](compiler/) generates WebAssembly in Santa. Follow its
  [bootstrap](compiler/ARCHITECTURE.md) from host execution to a compiler
  that can reproduce its own module.
* [Santa in Lean](lean/) evaluates the shared parser's trees in a formal
  model with executable examples and proofs.

Try one program through all three routes from a Linux checkout with Dancer built.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
example=examples/fundamentals/squares.santa
reference/interpreter/run --self "$example"
reference/interpreter/run --stdlib "$example"
python3 reference/lean/model.py --trace "$example"
```

All three compute 220, the sum of the first five even squares.

## Choose a check

From the repository root, build Dancer with `make build IMPL=dancer` or set
`SANTA` to the absolute path of another trusted Linux host such as Cupid.
The interpreter uses Bash and Linux file descriptors. The Lean commands
also need Python 3.10+, GNU coreutils and the [pinned Lean toolchain](lean/lean-toolchain).
Install it with elan. The projects use local source and require no puzzle inputs.

| Command | What it checks |
| --- | --- |
| `make check-interpreter` | Self-interpretation, standard library bootstrap, examples, errors and Runner isolation |
| `make verify-interpreter` | All of the above, then Core with each library mode and the additional Runner fixtures |
| `make check-compiler` | Bootstrap with Dancer and run focused compiler tests using Node.js 24 and wasm-tools |
| `make verify-compiler` | Source bootstrap, Core in both modes, Runner and CLI under `build/wasm/`. Use the separate isolated transport check for the mock adapter |
| `make check-lean` | Proofs, reported theorem dependencies, model examples and witnesses on the host |
| `make verify-lean` | All of the above, then compile the evaluator and compare single-file Core fixtures by Display or error code |

Interpreter and Lean verification write JSON reports under `build/reference/`. Use
`REFERENCE_OUT` to choose a different directory. To run a subset, try
`make verify-lean OPTIONS="--match ^sequence[.]"`. To run several interpreter
cases at once try `make verify-interpreter OPTIONS="--jobs 2"`.

## What counts as evidence?

The [specification](../language/specification.md) defines the rules. Each
shared fixture checks an observable example. The interpreter and Lean
model share the parser in [parser.santa](../shared/santa/frontend/parser.santa). A front-end rejection
therefore counts separately from a Lean evaluation, and neither comparison
can expose a fault in that parser. Resource exhaustion is inconclusive.

The Lean model covers single-file Core evaluation. Before evaluation it
checks the whole tree for imports, even in branches that cannot run.
The 5,084 Core fixtures divide into four groups.

| Fixtures | Outcome |
| ---: | --- |
| 4,963 | Evaluated in Lean and compared |
| 81 | Rejected by the shared parser (76 `Syntax`, 3 `Section`, 2 `Numeric`). They never reach Lean and say nothing about the model. |
| 38 | Excluded because they import files. They are not checked by the model at all. |
| 2 | Inconclusive, because they exceed the model's depth or memory. [limits.json](lean/limits.json) names each one and the reason. |

`make verify-lean` prints the current split. Excluded and inconclusive fixtures never add to
the pass count. The strict comparison `make verify-lean OPTIONS="--scope all"`
counts imports as inconclusive too and currently exits with a failure.
Use Interpreting Santa and the nine desktop engines to check linking and Runner
behaviour.

The [evaluator laws](lean/Laws.lean) and [operational proofs](lean/Operational.lean) state their own hypotheses.
A proof about the model leaves open whether a production compiler
implements that rule. Use the [conformance suite](../conformance/) to
check implementations and the [benchmarks](../benchmarks/) to time them.
