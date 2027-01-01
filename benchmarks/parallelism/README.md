# Can Santa split a user-defined map across cores?

Start with an eager List of independent records. Run one **whole callback**
on a record, keep its private state local, restore input order and leave
the consumer alone. The callback may use a fold, a recursive helper or
even its own memo table. The difficult question is which state can be
observed outside that invocation.

This feasibility study describes `d7392b5`. Rudolph now supports a subset
of the design for eager List callbacks. See the
[current implementation](../../implementations/rudolph/ARCHITECTURE.md#automatic-parallel-execution)
and the [paired CPU benchmarks](../multicore.md#opt-in-reductions-and-independent-rows).
The observations below refer to the earlier revision.
The [language rules](../../language/specification.md) still govern every
observation, including termination (§1), identity (§4), captures (§6),
demand (§8), callback order (§9) and diagnostics (§11).

## Where the original kernels reached

[Rudolph](../../implementations/rudolph/ARCHITECTURE.md#automatic-parallel-execution)
outlines certain checked integer range reductions into frame-free native code.
Separately, an eager List map can dispatch the actual `upper`, `lower` or
`md5` builtin over owned UTF-8 buffers. Neither route runs arbitrary Santa
code in a worker.

[Survey](survey.py) takes explicit local source files. With Python 3.10+,
Dancer and Rudolph built on Linux, try the public examples from the root.

```sh
python3 benchmarks/parallelism/survey.py examples/advent-of-code/*.santa
```

On the nine public examples the survey found seven files with matching
chains and five with a direct part-level chain ending in sum, min, max or
count. None emitted a parallel range call.

The shared parser reads each file as data. The survey follows pipes,
composition, saturated calls and simple name bindings. It counts distinct
(file, scope, inside a lambda or not, chain) signatures. A chain ends with
one or more of `map`, `filter`, `filter_map`, `flat_map` feeding a terminal.
The broad terminal set also includes folds, searches, size and Boolean
queries. Only top-level declarations and part bodies contribute. Tests
and input sections are skipped. Shadowing, destructuring, indirect calls,
unreachable code and unknown collection types can all distort this count.
Unsupported parser output or failed compilation stops the survey.

| Local solution survey | Files out of 158 | Signatures |
| --- | ---: | ---: |
| Any matching chain | 91 | 168 |
| Directly in a part, outside lambdas | 56 | 86 |
| Ending in sum, min, max or count | 73 | 109 |
| Both restrictions | 44 | 66 |

The table describes a separate local source sample. Its counts measure
syntactic opportunities only. The survey also compiles each whole file
with `--emit-llvm`, including tests, without running it. All 158 compiled.
**Zero** contained a call to `st_parallel_range`. A million-item
filter/map/sum control emitted one. This counts actual call instructions,
excluding declarations. It cannot see runtime text dispatch or determine
whether an emitted kernel would cross its scheduling threshold. For
example, the surveyed 2023 Day 6 uses binary search, unlike the exhaustive
[race benchmark](../multicore.md).

| Reviewed shape | Where to split and where to stop |
| --- | --- |
| 2020 Day 18 | The map lives inside a helper, outside the 44-file screen. Copy the fixed precedence table once per worker. Keep both expression folds and stack operations in order within each line. |
| 2023 Day 12 | A partial fixes the copy count. Each line creates a memoized recursive counter. Its keys are indices into that line's data. Recreate the table per invocation, even for consecutive rows on the same worker. |
| 2022 Day 19 | A search mutates a local best score. Different blueprints can own separate cells. Splitting branches within one search would change pruning. With three blueprints the second part can use at most three such tasks. |
| 2021 Day 11 | The 100 grids are successive states. Only the final counts over the materialized prefix are independent. Their cost can be too small to repay copying grids. |
| 2018 Day 5 | The 26 alternatives share an immutable input but the map is over a range. Keep it serial under the first List-only design. |

## Test isolation with real callbacks

```sh
python3 benchmarks/parallelism/probe.py rudolph
python3 benchmarks/parallelism/probe.py cupid dancer rudolph donner prancer comet vixen
```

[The probe](probe.py) generates 64 synthetic lines and runs
[one script](rows.santa) on all lines, then on four contiguous groups of
16 in fresh CLI processes, at most two concurrently. Each process has a
30-second wall deadline. Every vector, group sum and control is checked
against Python before reassembly. Counting placements of k nonadjacent
marks in n slots has a closed form, C(n − k + 1, k). A second traversal
counts distinct recursive keys. The expression fold evaluates a short
postfix program with known result (n + 2) × 3. Both shapes are reduced
examples. No personal inputs or expected puzzle answers are involved.

Each of the seven desktop CLIs passed one run. The Rudolph release used
the multicore sources in `d7392b5` except for a test-only addition.
Both independent computations retained every row and total. The local
memo miss counts matched too. Two deliberately incorrect transformations also
produced the predicted differences.

| Reset at a group boundary | Changed rows | Reason |
| --- | ---: | --- |
| Counter reached through a function in an immutable Dictionary | 48/64 | Each group restarted at position 1. |
| Shared `memoize(list)` | 32/64 | Sets with opposite insertion orders are Equal. A hit returns the first cached List, whose head depends on the first call. |

Purity of the wrapped function alone cannot justify cloning its cache.
The memo table in the placement counter has a different lifetime. Even
its mutable instrumentation counter is private to one row.

The measured number of memo misses ranged from **17 to 989** per row,
25,410 in total. The following model assigns one unit to each miss.
It deliberately clusters expensive rows. Equal blocks divide the rows
once. Dynamic assignment gives the next contiguous block to the first
free lane, up to eight blocks per lane on average.

| Lanes | Largest equal-block load | Dynamic grain in rows | Largest dynamic load |
| ---: | ---: | ---: | ---: |
| 1 | 25,410 | 8 | 25,410 |
| 2 | 21,832 | 4 | 13,772 |
| 4 | 14,238 | 2 | 7,149 |
| 8 | 7,119 | 1 | 3,637 |

Both load columns count **modelled misses on the busiest lane**.
The model omits hits, dispatch, allocation, copying and contention.
Process isolation checks semantics. Neither experiment measures speedup.

## Admission and failure protocol for a prototype

1. Evaluate operands once in normal order. At saturation verify the actual
   distributed map, a concrete List, and the callback target and arguments.
   Begin with owned strings or tagged integers and integer results.
   Keep lazy sources, Set deduplication, Dictionary traversal and dynamic
   Break transfers on the existing path.
2. Summarise reads, writes, allocation and escape for each lexical binding.
   Propagate through partials, compositions and known callees to a fixed
   point for recursive groups. Check actual captures and supplied arguments
   transitively, including nested containers. Reject uninitialised cells,
   external mutable locations, existing memo tables, unknown calls, imports,
   host effects and escaping identities. Permit a local mutable cell or
   table only when all aliases stay within the row. Rebuild recursive
   self-references inside its execution context.
3. Never send a live Rudolph frame, reference-counted Santa value or store
   handle to a helper. Use owned data and stable code references. Give each
   worker a private store, roots, diagnostic frames and checked stack with
   the caller's remaining depth budget. The existing
   [pool](../../implementations/rudolph/src/parallel.rs) uses ordinary
   helper stacks. [Santa calls](../../implementations/rudolph/src/stack.rs)
   need a separate stack setup. Join before unloading generated code.
4. Start with statically bounded callbacks. Recursive cases need a proof
   of finite work or interruptible speculation. A later divergent row must
   never delay an earlier error forever. Budget instructions, stack,
   allocation and native operations. Decline any operation that cannot
   yield or be bounded. On guard failure, worker error or exhausted budget,
   cancel, join, discard private results and replay the original map
   serially from the saved operands. Only a proven isolated region can
   safely replay. Preserve the original error site, stack and control flow.
5. Publish in source order after the eager map succeeds. The probe checks
   that mapping nil then a division by zero over a List raises
   `ZeroDivision` before sum runs. Over a lazy range sum sees nil first
   and raises `Type`. Even a late Decimal requires ordered addition from
   the beginning. Keep the existing consumer until a separate proof permits
   combining exact Integer partial sums.

## Scheduling and the next measurement

Reuse the pool's busy and single-CPU fallbacks, caller participation and
eight-thread cap. Bound in-flight **bytes and live stores** as well as
chunk count. Avoid nested submissions. Estimate work from previous
successful calls at the same code site or retain a normally executed
prefix. Sampling must never repeat effects or serve as a purity proof.
Prefer serial work when the estimated saving cannot cover copying,
dispatch and joining. A byte threshold designed for text conversion will
miss short inputs with expensive recursion.

For a VM prototype, [Dancer](../../implementations/dancer/ARCHITECTURE.md)
can classify bytecode and isolate register stacks and cell/cache pools.
Its process allocator budget must cover all workers. Keep browser Wasm
serial. [Vixen](../../implementations/vixen/ARCHITECTURE.md) owns its heap
per invocation. Test a desktop-only pool before considering the ESP32.
[Donner](../../implementations/donner/ARCHITECTURE.md) needs separate
Sessions and a bounded executor. [Prancer](../../implementations/prancer/ARCHITECTURE.md)
could use monitored child processes within a loaded module, accounting for
message copies and combined heap limits. Its [launcher](../../implementations/prancer/tools/launch)
pins BEAM to one scheduler. [Cupid](../../implementations/cupid/ARCHITECTURE.md)
would need independent interpreter stores and a multicore OCaml runtime.
[Comet](../../implementations/comet/ARCHITECTURE.md) journals writes to
shared cells. Concurrent rollback on those cells is unsafe.

Instrument dispatches, declined guards, work per chunk, copied bytes,
peak live tables and replays. Test short and skewed inputs, nested maps,
early errors followed by divergence and forced budget misses. Compare
one and multiple CPUs on an idle host using the
[multicore protocol](../multicore.md), recording compilation, elapsed
time, aggregate CPU and memory separately. The scored corpus pins one
CPU. Extra workers cannot improve its score through parallel execution.
