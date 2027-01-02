## What a producer call counts

A producer can yield a value or signal the end. In **Double and sum**, [map](../../library/#fn-map) yields six doubled numbers. One more call finds the end. Inside [sum](../../library/#fn-sum), another map checks that the values are numeric. Seven calls for each map give fourteen in total.

The count tracks calls to [unfold](../../library/#fn-unfold) in this model. A compiler can fuse the pipeline and use fewer operations while preserving the result and observable effects.

In **Zero demand**, the outer limit gets one request and reports the end immediately. The model never divides by zero.

## What the proofs establish

The [evaluator laws](../../Laws.lean) and [operational proofs](../../Operational.lean) establish properties of the Lean definitions. For instance, later pattern arms can reuse values and end signals observed by earlier arms. A producer error still escapes the match.

The model and [Interpreting Santa](../interpreter/) share the parser. A parsing error could affect both. The Lean evaluator has its own closures, store, pattern matcher and lazy cursors. Each run starts from a snapshot with the library loaded.

## Reproduce a result

Use a Linux checkout with [Dancer](../dancer/) built and the [pinned Lean toolchain]({{repo}}/tree/main/reference/lean/) installed through elan. The trace reports the result and producer count.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
python3 reference/lean/model.py --trace examples/fundamentals/double.santa
make check-lean
make verify-lean
```

The first check verifies proofs and witnesses. The second compares single-file Core cases. Imports are unsupported even in branches that never run. The report separates those exclusions from budget limits and mismatches.

[Recorded observations](../../observations.json) · [Evaluator source]({{repo}}/tree/main/reference/lean/)
