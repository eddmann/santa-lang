# Santa 2.0 reference projects

Both projects below use the [language specification](../language/specification.md)
and the [shared library](../stdlib/standard.santa). They are optional and
keep the five production builds independent.

* [Prancer · Santa in Santa](../implementations/prancer/) is a reference interpreter with a Runner.
  Run the interpreter on itself or bootstrap the standard library from source.
* [Santa in Lean](lean/) takes the same parser's trees and evaluates them in
  a separate formal model. Inspect the rules, check theorems, and compare
  results to the [single-file Core fixtures](../conformance/).

Try one program through all three routes from a Linux checkout with Dancer built.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
example=examples/fundamentals/squares.santa
implementations/prancer/run --self "$example"
implementations/prancer/run --stdlib "$example"
python3 reference/lean/model.py --trace "$example"
```

All three compute 220, the sum of the first five even squares.

Prancer lives alongside the other five implementations. The old
`reference/santa-in-santa` path remains a link to it. See the
[architecture guide](../implementations/prancer/ARCHITECTURE.md) for
the path from program text to a tree and the two ways to evaluate calls.

## Choose a check

From the repository root, build Dancer with `make build IMPL=dancer` or set
`SANTA` to the absolute path of another trusted Linux host such as Cupid.
The interpreter uses Bash and Linux file descriptors. The Lean commands
also need Python 3.10+, GNU coreutils and the [pinned Lean toolchain](lean/lean-toolchain).
Install it with elan. The projects use local source and require no puzzle inputs.

| Command | What it checks |
| --- | --- |
| `make check-prancer` | Self-interpretation, standard library bootstrap, examples, errors and Runner isolation |
| `make verify-prancer` | All of the above, then Core with each library mode and the additional Runner fixtures |
| `make check-lean` | Proofs, reported theorem dependencies, model examples and witnesses on the host |
| `make verify-lean` | All of the above, then compile the evaluator and compare single-file Core fixtures by Display or error code |

The earlier names `make check-reference` and `make verify-reference` also work.
The verification commands write JSON reports under `build/reference/`. Use
`REFERENCE_OUT` to choose a different directory. To run a subset, try
`make verify-lean OPTIONS="--match ^sequence[.]"`. To run several interpreter
cases at once try `make verify-prancer OPTIONS="--jobs 2"`.

## What counts as evidence?

The [specification](../language/specification.md) defines the rules. Each
shared fixture checks an observable example. The interpreter and Lean
model share the parser in [parser.santa](../implementations/prancer/parser.santa). A front-end rejection
therefore counts separately from a Lean evaluation, and neither comparison
can expose a fault in that parser. Resource exhaustion is inconclusive.

The Lean model covers single-file Core evaluation. Before evaluation it
checks the whole tree for imports, even in branches that cannot run.
The 5,084 Core fixtures divide into four groups.

| Fixtures | Outcome |
| ---: | --- |
| 4,963 | Evaluated in Lean and compared |
| 81 | Rejected by Prancer's parser (76 `Syntax`, 3 `Section`, 2 `Numeric`). They never reach Lean and say nothing about the model. |
| 38 | Excluded because they import files. They are not checked by the model at all. |
| 2 | Inconclusive, because they exceed the model's depth or memory. [limits.json](lean/limits.json) names each one and the reason. |

`make verify-lean` prints the current split. Excluded and inconclusive fixtures never add to
the pass count. The strict comparison `make verify-lean OPTIONS="--scope all"`
counts imports as inconclusive too and currently exits with a failure.
Use Prancer and the five independent engines to check linking and Runner
behaviour.

The [evaluator laws](lean/Laws.lean) and [operational proofs](lean/Operational.lean) state their own hypotheses.
A proof about the model leaves open whether a production compiler
implements that rule. Use the [conformance suite](../conformance/) to
check implementations and the [benchmarks](../benchmarks/) to time them.
