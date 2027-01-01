# Executing and proving Santa in Lean

[Santa 2.0](../../language/specification.md) has an executable model of single-file Core in Lean 4.14.0.
Start with a Santa program, examine its syntax tree, then run that tree in a
pure evaluator with an explicit store. The model loads the [shared Santa parser](../../shared/santa/frontend/parser.santa)
directly, without loading either interpreter. The value representation, environments, calls, lazy cursors,
pattern matching and evaluation rules are Lean code.

## Run a program

Use Python 3.10+, a **trusted local** build of Santa, Linux, GNU coreutils
and [elan](https://lean-lang.org/install/). Run from the repository root.
The toolchain version is pinned here. There is no Mathlib dependency.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
reference/interpreter/run --ast -e 'let double = |x| x * 2; double(21)'
python3 reference/lean/model.py -e 'let double = |x| x * 2; double(21)'
python3 reference/lean/model.py --trace examples/fundamentals/squares.santa
python3 reference/lean/model.py -e 'let mut n=0; n=n+1' -e 'n'
```

The first command shows the tree. The second produces 42. The third reports
220 and the number of unfolded producer steps, including steps in the
library. In the last command the first expression returns 1 and the second
has a Name error. Each program starts from the same immutable post-library
snapshot. Multiple files or expressions share startup time. With no arguments
the driver reads standard input. A first build can take several minutes.
Subsequent runs reuse local Lean module artifacts under `build/lean/`,
keyed by compiler version and source content.

File linking belongs to Interpreting Santa and the nine desktop engines. Lean checks
the entire syntax tree before evaluating an expression. Even this untaken
branch reports `{"unsupported": "imports", "pulls": 0}` and exits with status 1.

```sh
python3 reference/lean/model.py -e 'if false { import "./absent.santa" } else { 42 }'
```

## Read the machine

| Source | Rule to follow |
| --- | --- |
| [Values.lean](Values.lean) | Exact Integers, rounded Decimals, tag-sensitive equality, truth, hashability, traversal order and Display |
| [Machine.lean](Machine.lean) | A scope maps names to store locations. Errors, Return and Break retain prior effects. Unfold performs one producer call at a time. |
| [Patterns.lean](Patterns.lean) | Mandatory and conditional bindings, guards, nested destructuring, shared observations across failed arms and frozen lazy suffixes |
| [Supply.lean](Supply.lean) and [Apply.lean](Apply.lean) | Slot filling, variadic capacity, identity, closures, composition, memo tables, primitive dispatch and the tail-call trampoline |
| [Eval.lean](Eval.lean) | Declaration reservations, lexical lookup, evaluation order and the depth-indexed dispatcher |
| [Unicode.lean](Unicode.lean) | Extended grapheme rules and case mappings using the existing Unicode 15.1 property data in [Dancer](../../implementations/dancer/unicode/) |
| [Regex.lean](Regex.lean) | Parsing and ordered backtracking over scalar positions, with capture restoration |
| [Main.lean](Main.lean) | The input protocol, trusted library bootstrap and external digest service |

The first input line of Main is the tagged-list tree for [standard.santa](../../stdlib/standard.santa).
Each subsequent line is a program tree. The Python driver changes Santa nil
tokens outside strings to JSON null and preserves numeric literal spellings.
The standard library runs over the public service bindings and operators.
The legacy digest service obtains the answer from the local `md5sum` utility
on demand. The evaluator consumes input and output pairs and can resume by
replaying from the unchanged start state. This interface makes that external
dependency explicit.

A Decimal is an integer multiple of the smallest binary64 unit. Arithmetic
rounds exact intermediate ratios to nearest with ties to even. Mixed ordering
compares magnitudes without promoting the Integer to a rounded Decimal.
The ordering and equality rules can therefore give different answers.

## Verify the implementation and proofs

```sh
python3 reference/lean/check.py --cli "$SANTA"
python3 reference/lean/corpus.py --host "$SANTA" --match '^sequence[.]' --report /tmp/lean-sequence.json
(ulimit -s 65536 && python3 reference/lean/corpus.py --native --host "$SANTA" --report /tmp/lean-core.json)
```

For large comparisons, `--native` compiles the same Lean modules with
`leanc` in a temporary directory. Long tail-recursive cases run much faster
this way. The subshell gives the native program a 64 MiB stack.
Omit the flag to use `lean --run`.

The proof checker rebuilds every module with warnings treated as errors,
checks each requested axiom report and prints the dependencies of the
selected theorems. It permits only `propext` and `Quot.sound` and fails if
a report is missing. With a CLI it also compares example
results to known answers and runs the [Santa witnesses](witnesses.santa).
Repeat `--cli` for other built implementations.

`make verify-lean` runs those checks and the native comparison. By default
`corpus.py --scope single-file` accounts for every selected Core fixture.
Of the 5,084 Core fixtures, 4,963 are evaluated here. Another 81 are parser-only
cases (76 `Syntax`, 3 `Section`, 2 `Numeric`) that the shared parser rejects before
a tree exists, and 38 import files and are excluded. The remaining two are
inconclusive. [limits.json](limits.json) names them with the bound they
exceed: 100,000 nested calls against the depth budget, and a String of
200,002 units whose traversal needs about 20 GB in a store that never frees
a cell. The second is not run. An unlisted inconclusive case fails the
command, and so does a listed case that completes.
The report lists import trees as `lean_excluded` and separates parser
rejections (`parser_pass`) from Lean evaluations (`lean_pass`). Quote
all the numbers together. Only a completed comparison can count as a
pass. Mismatches, unlisted inconclusive results and a selection consisting entirely
of excluded cases all fail the command. The comparator independently
searches the parsed tree for an import node. Only an import tree rejected
before any pull may be excluded. A spurious exclusion on a single-file
case fails the command even when all other cases pass.

The report records the Git revision when available, the Lean version
and digests of the model files, Unicode data, parser bundle, host
executable, standard library and selected fixtures.

For a strict comparison, run `make verify-lean OPTIONS="--scope all"`.
This counts unsupported imports as inconclusive, so the full Core corpus
currently exits with a failure. Both scopes compare Display and error code.
Neither scope compares diagnostic locations, stacks, Runner sections or CLI
transport. Front-end rejections come from the shared parser. This model
evaluates a single parsed tree. File resolution, module identity and
the module cache are outside its scope. Use the [desktop engines](../../README.md#implementations) to
exercise multi-file programs. Parsing, placeholder expansion and the conversion of
source literals into tree values are outside the Lean proofs.

The evaluator bounds expression depth and probes per suffix scan (default 2,048 each),
individual pattern depth (512), tree decoding (1,024), tail transfers per call (4,000,000),
and regular expression transitions per search (1,000,000). The wrapper
allows 1,024 new digest requests per program. Exhaustion is reported as
inconclusive. These are implementation budgets. Long or infinite runs and
large data can still exhaust host memory. Use trusted programs only.

## Laws about the executable evaluator

[Laws.lean](Laws.lean) checks that zero demand and stream construction
do not pull a producer, a leading false short-circuits conjunction, nil
coalescing distinguishes false from nil, a dynamic handler consumes Break,
and pulling a List containing nil yields an item. Two further laws track
effects through the store. Leaving a scope restores the caller's names
and retains all writes even on an error or control transfer. With `??`,
the right side sees the store left by the left side exactly when its
value is nil. These equations refer
to the same definitions that execute programs. The separate optimization
models below state additional assumptions.

[Operational.lean](Operational.lean) adds sixteen machine-checked results.
The statements quantify over the actual operations in the model. Follow
the proofs alongside [the executable examples](witnesses.santa).

| Question | What Lean checks |
| --- | --- |
| Can an infinite range serve a finite request? | `rangePrefix` proves the exact prefix for every start and quota with at least quota + 1 levels of dispatch. `unfoldEnd` accounts for the last producer call and retains its effects. |
| Can another arm read the same input? | `cachedProbe` and `cachedEnd` preserve the store and cache on a hit or a request beyond a recorded end. `probeFailure` propagates a failing first pull unchanged. |
| What remains after a partial call? | `remaining` counts old holes left unfilled plus newly supplied holes before padding. `excessArguments` rejects overflow before invocation even if some positions are holes. |
| Which binding changes? | `shadow` proves a local name wins over existing and forward bindings. `readAfterWrite` describes the addressed cell, its write permission and every other cell. |
| What is checked before what? | `composeOperands` runs the right operand of `>>` before either side must be a Function. `memberBeforeNext` rejects an unhashable item of a Set spread before asking for another. `rangeNeedsIntegers` gives Type for a Decimal endpoint without converting the Integer. |
| Which `memoize` is special? | `memoizeInstalled` finds the standard binding at the location a declaration tests. `aliasNotStandard` rejects every location allocated later, even one holding the same function. |
| Which additions can disappear? | `foldLiteralAdd` equates two literal Integer nodes with their folded result when both children can execute. `addZero` preserves the effects of the Integer left operand when the right returns Integer zero without changing the store. |

The last two proofs give conditions a compiler must establish. They say
nothing about Decimal reassociation, replacing an effectful zero, or whether
a particular backend correctly detects the conditions. The pattern laws
concern the probe operation. They do not prove every arm chooses the right
path through a nested pattern.

## When can a pipeline become one loop?

```santa
xs |> map(f) |> limit(n) |> fold(seed, g)
```

[LazyFusion.lean](LazyFusion.lean) models the reference pipeline as nested cursors,
then defines a different loop that reads directly from the original cursor. The
`lazyFusion` theorem proves they return the same answer or error and final world
for every nonnegative quota, initial cursor, seed and world. The world is arbitrary.
It can include mutable cells and a log of producer, mapper and reducer calls.
A break from any of the three stages reaches the fold boundary. A yielded nil
is distinct from exhaustion. The outer fold needs at most n + 1 requests,
including the final check of the limit. The source may be infinite.

The input must be lazy, the operations must resolve to the standard bindings,
and argument evaluation and validation must already have succeeded. Each
individual call must terminate, possibly with an error or break. The proof
covers a single traversal and leaves divergence and shared cursor reuse open.

The lazy condition matters. With `limit(0)` a lazy pipeline never calls the
mapper. Starting from `[1, 2]`, eager map calls it twice even though the final
fold returns the same seed. The first effect example in the Santa file checks
this distinction.

## Can partial arguments be regrouped?

[Supply.lean](Supply.lean) formalizes the slot-filling step of §7.2. `capacity`
counts positions before padding and checks, even if a new argument is a hole.
`regroup` proves that filling a batch of concrete values first and then filling
the remaining positions agrees with combining the batches. This result is
about slots alone. It assumes already evaluated arguments and gives no license
to move effects, errors, padding or invocation across call boundaries.

`explicitHole` proves a counterexample to unrestricted regrouping. For unary
`id`, `id(_)(42)` yields 42, while `id(_, 42)` raises `Arity`. The first call's
placeholder reserves a slot for the duration of that call. A real nil fills a slot.

## Can a List edit copy one page?

[PagedList.lean](PagedList.lean) takes a normalized nonnegative index and an
arbitrary value, including nil. It compares the simple reference List update
with a two-level page table. `assocPreserves` proves the new length and every
read agree, including all gaps when extending the List. `otherPage` proves
the new table returns exactly the old page function on every untouched page.
The invariant can be reused after each edit. It requires unallocated positions
to read as nil. This is one reason to keep the fill extent of a repeated List.

The table is functional. Negative-index normalization, mutable buffers, integer
overflow, ownership and reclamation remain implementation obligations.

## Scope of the claims

Lean checks the stated mathematical properties of these definitions. A
passing fixture is evidence for a particular observation. We have no
general proof of agreement with the prose specification, the Santa parser
or any native backend. A next proof could connect the abstract fusion
theorem to a transformation on the expression trees consumed by Eval.
