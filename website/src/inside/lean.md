## What a producer call counts

Lean counts every call to an [unfold](../../library/#fn-unfold) step, including library work and the call that reports the end. In **Double and sum**, [map](../../library/#fn-map) produces six doubled values and one end signal. Inside [sum](../../library/#fn-sum), a second map checks the numeric types. That adds another seven calls, giving 14 in total.

Select **Zero demand** above. The outer [limit](../../library/#fn-limit) receives one request and immediately reports the end. The mapped division is never evaluated.

The count belongs to this model. A production compiler can fuse the pipeline and eliminate intermediate sequences while preserving the result and observable effects.

## From a tree to a result

Lean and [Interpreting Santa](../santa-in-santa/) use the same [Santa parser](../../shared/santa/frontend/parser.santa). Lean models single-file evaluation. It leaves file resolution and module caching to the implementations. Lean receives the tree, loads the same 72 library functions and evaluates the program with its own store, closures, pattern matcher and lazy cursors. Each run starts from the same library snapshot.

The [model]({{repo}}/tree/main/reference/lean) scans the entire tree before evaluation. An import inside an untaken branch still needs linking. Lean reports that program as unsupported. The single-file Core report counts those exclusions separately from parser rejections and Lean results. It compares values and error codes. Exceeding an execution budget gives an inconclusive result. Unicode properties come from Dancer’s tables and the legacy digest service uses a local utility.

## What the proofs establish

The [nine evaluator laws](../../Laws.lean) cover specific behaviours. For example, leaving a scope restores the caller’s names while keeping mutations. The [operational proofs](../../Operational.lean) follow the same evaluator into lazy ranges, pattern matching and partial calls.

Suppose a lazy producer emits one `nil` and stops. The first match arm asks for three items and the next asks for two. Both fail. A third arm matches `[nil]`. How many times should the producer run? **Twice**. One call yields the item and one reports the end. The proofs show when a later arm can reuse either observation. A producer error still escapes the match.

Another proof checks a compiler shortcut. If `bump()` returns an Integer, replacing `bump() + 0` with `bump()` must keep the increment. The theorem compares the result and the store after evaluation. It requires an Integer on the left and an effect-free Integer zero on the right.

These results apply to the Lean definitions. A real engine still needs to demonstrate its behaviour against the shared tests. The interpreter and Lean also share a parser, so a second evaluator alone cannot detect every parsing mistake.

## Reproduce a result

On Linux with Dancer built and the pinned Lean toolchain installed through elan, run these commands in the monorepo. The example returns `220`.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
python3 reference/lean/model.py --trace examples/fundamentals/squares.santa
make check-lean
make verify-lean
```

The first Make command checks the proofs and witnesses. The second also compares single-file Core fixtures. The report lists excluded imports separately. For a strict comparison, run `make verify-lean OPTIONS="--scope all"`. That command currently fails because imports remain unsupported. Download the [recorded results](../../observations.json) or [read the guide]({{repo}}/tree/main/reference/lean).
