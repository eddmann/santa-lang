# Immutable collections and memory in Santa

**santa-lang 2.0 · Implementation proposal**

Keep the Santa a puzzle author writes today. Make keeping an old version cheap, make discarding it useful, and give the runtime a way to tell the difference. A programmer should never have to choose a special collection type or learn a memory API to get a fast loop.

The authority remains `language/specification.md` §§4–10 and the ordinary definitions in `stdlib/standard.santa`. This proposal adds no syntax, types, services, hidden Santa helpers or conformance requirements. The layouts and cost targets below are engineering choices.

**Where I would start.** Pilot two changes in the Rust VM. Use the index for membership and reclaim unreachable local bindings. Measure them separately. Keep the existing persistent collections until we know which operations still dominate. The other three engines can pursue the same behavior using their own memory managers.

## 1. The model in one puzzle

Imagine an Advent of Code simulation updating one square in a grid.

```text
let mut board = [[0, 0], [0, 0]]
let before = board
let row = assoc(1, 7, board[0])
board = assoc(0, row, board)
[before, board]
```

The answer is `[[[0, 0], [0, 0]], [[0, 7], [0, 0]]]`. The runtime can keep **one copy of the unchanged row**.

```text
before ─── old board ─── old first row   [0, 0]
                     ╲
                      ├─ unchanged row   [0, 0]
                     ╱
board  ─── new board ─── new first row   [0, 7]
```

Three rules explain the design.

1. **A collection is a value.** A variable holds a reference to a version. Assignment changes the binding. It never changes a row visible through another version.
2. **Copy the changed path.** A large list is a tree of small blocks. A shared update creates a replacement block and the few nodes leading to it. All other blocks stay shared. An exclusively owned block can be reused when the old version can no longer be observed.
3. **Retain what the program can still reach.** Without `before`, the old version can die after the assignment if nothing else saved it. With `before`, both versions matter. A history containing every board really does cost memory. Its unchanged rows can still be shared.

A mutable binding is a location. Two closures capturing that binding see the same assignments within a branch. A list containing one of those closures preserves the closure's identity and access to that location. Freezing the entire object graph would give the wrong answer.

## 2. Where the puzzle time went

These are measurements from the earlier profiling investigation of 20 outstanding puzzle parts across four engines. The numbers below are medians of three **small Rust VM experiments** with controlled variants. They illustrate distinct causes. They are neither full puzzle timings nor predictions for the other engines.

| Workload | Observed change | Engineering implication |
| --- | --- | --- |
| 256 successful lookups in a 2,048-member set | CPU 7.72 s → 0.70 s using direct membership | Use the existing index. The reference union and equality check can walk a large set on a hit. |
| 2018 Day 9, 17 players, 350 marbles | CPU 1.98 s → 0.16 s with direct slices | Avoid reconstructing an existing list. Measure rotation and concatenation independently. |
| 2018 Day 6, 96 nearest-point queries over 50 points | Peak 45.92 → 14.50 MiB when known-dead sort scratch was released | Temporary bindings can keep previous work reachable. Discarding arbitrary slots would break escaped closures. |
| Same nearest-point experiment, one-pass selection | CPU 3.52 s → 0.43 s | A different puzzle algorithm is a separate improvement. The runtime cannot generally skip observable sort comparisons. |
| Six steps of the blizzard simulation | Peak 38.68 → 37.46 MiB and CPU 3.05 s → 3.77 s after replacing local mutable arithmetic | Removing `let mut` alone did little for this case. |

The short profiles also showed heavy copying in text workloads such as 2015 Day 10 and 2016 Day 16. Allocation traffic, bytes still reachable after collection, and peak resident memory answer different questions. A high allocation rate alone cannot tell us how often a whole collection was copied.

## 3. Choose a representation per operation

The common design is persistent values, ordered iteration, bounded temporary storage where possible and explicit reachability. Each host can implement it differently. The following costs are goals for general-purpose large collections, excluding user code, key construction and output that must be produced.

| Value | Recommended shape | Target |
| --- | --- | --- |
| List | Compact small list, then a balanced tree of blocks with subtree sizes | Constant stored size, logarithmic indexed read and replacement, linear walk |
| Set and Dictionary | Persistent lookup index paired with persistent insertion order | Expected shallow hashed lookup or logarithmic tree lookup, linear ordered walk |
| String | Flat UTF-8 storage with optional boundary offsets, buffered construction | Linear construction and first segmentation, constant indexed boundary lookup once indexed |
| Range | Start, endpoint or absence, inclusion and derived direction | Constant number of integer operations per step or membership test, independent of range length |
| LazySequence | Fresh identity, producer, state and captures | No eager traversal, only demanded work and reachable state |

### Lists and grids

Start with compact storage for tiny lists, especially coordinate pairs and dictionary entries. For larger lists, benchmark leaves of 16 and 32 values before choosing a size. Use a relaxed radix balanced vector where available, or a balanced concatenation tree with packed leaves. A small end block helps append. An indexed update copies at most one block per tree level when shared. Concatenation and splitting should rebuild boundary paths and share complete interior blocks. Preserve efficient bulk append and iteration when repeated random access is rare.

For a square grid of side n, a shared single-cell edit touches a path in the row and a path in the outer list. Work grows with the two tree heights. With only the latest board live, retained storage should settle near one board plus active work. With k saved single-cell edits, expect the initial board plus roughly k changed paths in the worst case, excluding payloads and history indexing. A full rewrite of every square still costs a board per retained generation.

Implement `assoc` by normalizing a negative index once. Raise `Domain` if still negative. Pad beyond the end with nil as specified. An internal repeated-nil block is possible if iteration, later edits and size stay equivalent. Check sizes before converting arbitrary-precision indices to host offsets. Avoid wrapping, silently truncating or allocating an entire range just to index it.

For traversal, walk leaves with a cursor. A local loop need not build a new Santa pair and tail for every step. A public `uncons` result must remain reusable. Share interior blocks of a returned tail and trim discarded subtrees. A tiny retained tail must not pin a giant parent through an offset. For a flat backing store, start by testing detachment below one eighth of a large backing allocation. Check the ratio at geometric thresholds so repeated tails do not copy the entire remainder on every step.

### Sets and dictionaries

Keep two views of the same logical entries. One answers “is this key present?” and the other answers “what comes next?”. A hash-array mapped trie and an ordered vector of entries are one choice. An ordered tree and a second index also work. Store live count separately where needed.

- On insert, validate hashability. Resolve collisions using Santa equality. For a new key append its representative to the order and install its index. For an existing key keep the original representative and position. Replace only its dictionary value.
- On deletion, remove the index entry and clear retained payloads in the new version. Reinsertion appends. If using holes, track dead slots and compact in order when they become a substantial fraction, for example half. Rebuild both indexes together in the new version. Benchmark repeated branching from a nearly full version before assuming amortized costs.
- Return presence separately from the value internally. `includes?(d, key)` can be true while `d[key]` is nil. Dictionary enumeration yields pairs. Reductions use values. Membership uses keys.
- Equal ignores set and dictionary order. A key of `#[2, 1]` followed by `#[1, 2]` must still display and enumerate as `#[2, 1]`. Conversely, replacing a **value** of `#[2, 1]` with `#[1, 2]` must expose the new order. Skipping an update merely because the values compare equal is unsafe.
- Hash with Santa tags. Integer and Decimal remain distinct. Equal Decimal zeros hash alike. Hash lists in order and sets independently of order. Only recursively hashable lists and sets can be compound keys. Cache validated hashes on immutable nodes if useful. A large new key still costs time to hash and collision checks may inspect its contents.

A dictionary literal validates each key before its value expression. An ordinary function call evaluates its arguments before dispatch. A fast insertion path needs both entry points to preserve the different timing of errors and effects.

### Text, ranges and sequences

Use a growable byte buffer for one construction, then publish a String. For `join`, preserve separator and input validation and the reference definition's materialization of items before conversion. Never repeatedly copy the accumulated prefix. Segment the resulting scalar sequence using Santa 2.0's Unicode rules. Appending a combining mark to an initial letter can turn two separately counted units into one. Never add old grapheme counts blindly. Equality, substring search and regex use scalars without normalization. Detach disproportionately small long-lived text slices too.

Keep ranges symbolic, including descending, empty and open ranges. Integer precision still scales with the number of bits. Avoid exposing a length requirement for other producers.

For `unfold`, each probe yields End, an item and a continuation, or an abrupt completion. A nil item is an item. Replaying the original can run effects again. Replaying a continuation starts at the saved state. Keep only the state and captures required for future work. Never cache the results of arbitrary probes globally. Share observations where Santa 2.0 explicitly requires it, including failed match alternatives and the already observed prefix of a captured rest.

A local loop can eliminate intermediate iterator objects if it preserves callback order, demand and identity. Taking zero items performs zero probes. Taking three stops on the third yield. Zip probes left to right, including earlier probes in an incomplete row. A filter might consume unbounded input before producing its first item. Never fuse two eager stages if that interleaves their effects or changes the first error.

## 4. When storage can be reused

Use three implementation paths, in order of increasing proof burden.

| Path | Safe condition | Example |
| --- | --- | --- |
| Persistent edit | Always available for a valid edit | Replace a row shared by two boards |
| Unpublished builder | No Santa value can reach the unfinished output | Collect a list, construct a set, concatenate text |
| Reuse an existing block | The old value is dead, the specific block is exclusive and no observer can see the edit | A consumed temporary with no alias to its edited path |

Start with persistent edits. Let a builder own only new storage. It can share immutable inputs and copy on first write. Seal it before a result escapes. If a callback interrupts construction, discard unpublished work and propagate the correct completion. Keep the callback's already-performed effects.

**The hardest case is an ordinary assignment.**

```text
let mut xs = [0, 1]
xs = assoc(1, xs, xs)
xs                    // [0, [0, 1]]
```

The old list is also the inserted value. Overwriting it in place could create a cycle. A compiler seeing the same variable on both sides of an assignment has proved nothing about who owns its contents. A slice, dictionary value, partially applied function, captured variable, pending call or Runner snapshot might also hold a reference.

The following is implementation pseudocode for `xs = update(k, f, xs)`. The ordinary assign and call rules still govern evaluation.

```text
destination = resolve_and_check_assignment(xs)
key, callback, original = evaluate_arguments_in_order()
validate_as_in_standard_update(key, callback, original)
old_item = lookup_or_nil(original, key)
new_item = call_normally(callback, old_item)
result = persistent_assoc(key, new_item, original)
write(destination, result)
return result
```

Keep the original, destination and arguments alive across user code. If the callback assigns a different list to `xs`, the edit still uses the captured argument. If it exits abruptly, the outer assignment does not run. Never hold an exclusive borrow across a call that might re-enter Santa. Release temporary borrows before collecting or calling out.

For optional destructive reuse, require a last-use proof or a consumed temporary plus an actual uniqueness check at **each node** to be edited. A unique parent may have a shared child. A runtime can also use an edit token identifying nodes owned by one unpublished builder. Copy other nodes before editing. Retire the token on publication. In a tracing host without cheap uniqueness tests, keep ordinary edits persistent and use fresh builders only.

`fold` passes each accumulator to arbitrary Santa code. The callback might stash it in a closure. An eager `scan` explicitly retains earlier accumulators. Neither operation grants ownership of its input. A runtime can still optimize the implementation of a particular proven-safe reduction.

### Keep the library ordinary

Start with direct operations whose behavior is easy to compare to Santa source.

| Existing Santa call | Equivalent implementation when applicable |
| --- | --- |
| `includes?` and `excludes?` on sets and dictionaries | Validate the key and query the index once |
| `list(xs)` for an existing List | Return the existing immutable value, preserving all contained identities |
| `size` on a stored collection | Read its cardinality |
| `assoc` on an existing list | Replace an indexed path or append and pad |
| `into`, `join` and concrete transformations | Build a fresh result in the specified order |
| `uncons` consumed immediately inside a known loop | Advance a cursor, materializing any visible continuation |

Recognize the **actual canonical binding and library version** after ordinary argument handling, including saturation of partials. Compilers can prove the same facts statically. A local function named `includes?` stays a local function. A different library body, unexpected argument shape or unsupported case falls back to ordinary evaluation before any effects. Never replay a partially executed operation. Preserve error kind and site, callback counts, control transfers, logical identities, demand and termination. For example, a host sort with a different comparator schedule cannot replace the specified merge order.

## 5. What stays alive

Think of the runtime as a graph. Most edges connect immutable objects. A smaller set points at locations whose contents can change. The graph has to support cycles such as a closure stored in a cell that the same closure captures.

| Kind of state | Where to put it | When to release it |
| --- | --- | --- |
| Non-escaping temporaries and bindings | Stack slots, registers or host locals | Last use, including exceptional exits and tail calls |
| Escaping immutable capture | Small closure environment holding the value | Last reachable closure or continuation using it |
| Escaping mutable or pending forward binding | Shared location with explicit uninitialized state | No live execution or snapshot can reach the location |
| Memo table | Owned by its wrapper and versioned per branch | Last reachable wrapper or snapshot using that version |
| Match observations, cursors and builders | Active operation, with escaping state promoted | End of the operation except for retained results and continuations |

### Closures and recursive groups

Resolve lexical references once where possible. Avoid allocating a heap cell for an immutable local function with no recursion, forward users or need for a shared location. Capture only the needed values and locations. Include needs propagated from nested functions. An immutable capture can still hold a closure pointing to mutable state.

A mutually recursive group can use one environment with indexed siblings and stable per-function identities. A user-visible function points to that environment. Internal sibling references can be indices, avoiding a strong self-cycle. Keep a separate location for assignable or unresolved members. Re-evaluating a declaration creates fresh identities. An early access to an uninitialized member still raises `Name`. Keep Santa 2.0's visible outer bindings, conditional definitions, redeclarations and memoized self-reference rules. Use the existing resolver for cases that cannot be proven statically.

### A concrete reclamation strategy

OCaml and BEAM already trace ordinary heap objects. Use that machinery. For the two Rust runtimes, keep reference-counted immutable data and use a small tracing store for locations and memo tables. Route every potentially cyclic back edge through a traceable handle. Direct strong cycles outside that store need a different representation. Reference counting alone cannot collect them.

1. Use generation-checked slot handles. Distinguish a live uninitialized reservation from a free slot. Keep logical function and sequence identity independent of slot reuse and addresses.
2. Start collection at explicit safe points with all live references reported. Include active and suspended frames, saved environments, pending arguments and return values, tail-call requests, active builders, match buffers, control values, host handles and Runner branches. Clear dead registers. A runtime helper holding a live local must register it or defer collection.
3. Follow every reachable edge, including through nested collections, partials, compositions, lazy states, captures and memo entries. Mark a reachable table's keys and results. Do not start from every allocated cell or table. Use an iterative worklist with visited nodes. Skip a subtree only when it is proven to contain no handles.
4. Trace locations in the appropriate branch. The same closure may reach different cell contents in two branches. Key the visited set by branch and node for branch-dependent edges, or trace each branch separately and union the live storage. Mark in-progress computations independently of completed memo entries.
5. Sweep unreachable slots, drop their payloads and reuse the slots with new generations. Trigger based on growth since the previous live size, with a minimum allocation budget. Measure pause time and peak before tuning. Stress-test collection at every safe point before enabling it by default.

Start with a complete trace. Measure before adding generational barriers or custom allocators. Large live graphs make repeated full traces expensive. Avoid tracing shared subtrees repeatedly within a collection. Check that reclamation itself cannot overflow the host stack on deep structures.

### Runner snapshots and memoization

After input, keep one frozen base of the reachable environment and store. Each part can share immutable roots and use an overlay for changed locations and memo entries. Reads consult the branch then the base. Writes affect the branch alone. A first-write undo journal is an equivalent option for serial execution. Preserve the branch context required by any surviving result. Drop it when the result has been consumed.

Inside a branch, two aliases of one closure still see the same cell. Pre-split functions and lazy values keep their logical identities in every branch. New ones need distinct identities even at the same source location. Test expectations and solutions execute from independent copies of the fixture, with their specified lexical visibility. Compare using Equal before display. Memory rollback does not undo external events.

`memoize` is a deliberate retention policy. Keep normal results, including nil, for the reachable wrapper's lifetime. Never cache errors, Break or unfinished calls. Re-entry before storage is another miss. An LRU or weak cache can rerun observable effects and is invalid. An unreachable wrapper and an otherwise unreachable cycle through its cache should be reclaimable.

## 6. A plan for each engine

These are migration points in the four reviewed codebases. Each change should be independently switchable for comparison with ordinary library execution. The two Rust runtimes can share design tests and algorithms without depending on the same implementation.

### Rust register VM

**First target — stop retaining dead slots and avoid expensive membership.** The VM already has persistent vectors and a `Table` pairing an `im_rc::HashMap` with a vector of ordered keys. Keep them initially.

- In `src/bytecode.rs` and `src/vm.rs`, extend the existing capture analysis around `Proto.needs`. Give ordinary immutable functions direct slots when safe. Keep the full reservation path for observed forward declarations and shared locations. Clear dead register roots at last use and before frame reuse.
- `Op::Leave` trims visible bindings. The separate `Store.cells` and `Store.memo` vectors can still retain values. Implement the handle tracer here first. Enumerate edges in `src/value.rs`, `src/pattern.rs` and the VM, including suspended callers and the branches in `src/runner.rs`. A stack watermark alone cannot decide which cells escaped.
- Extend the existing guarded stored-length optimization to direct membership, list reuse and indexed edits. Move a dead register's value into an operation when safe. Rely on the persistent container's own path copying until a benchmark justifies custom nodes. Measure key cloning and repeat hashing during ordered walks before changing the table layout.

**Check** repeated 2018 Day 6 queries with fixed output, then a control returning a closure from every query. The first should settle after collection. All retained closures in the second must still work.

### LLVM native compiler with Rust runtime

**First target — make live references explicit across the native boundary.** Keep `im_rc::Vector`, the `Ordered` index and the offset-aware `Text` buffer in `src/storage.rs`. The runtime already has direct membership.

- In `src/compiler/` and `src/frame.rs`, describe which frame registers are live at runtime calls and loop back edges. Initially scan all initialized, uncleared frame values. Include pinned arguments, environments, reservations, probes and abrupt results. Add scoped roots for Rust locals that survive nested Santa calls. Defer collection across any unreported native temporary.
- Apply the handle-store design to `Context.store` in `src/lib.rs`. Exercise nested re-entry and tail calls under forced collection. Then use compiler liveness to shorten root lifetimes, elide proven-dead retains and pass borrowed read-only inputs where safe.
- In `src/apply.rs`, `src/fast.rs` and `src/sequence.rs`, prioritize buffered `join`, list reuse and cheap slices. Track keys retained before `Ordered.base` as tails advance and bytes retained by text views. Keep deferred trimming bounded. Preserve logical identities across any future movement of objects.

**Check** 2015 Day 10 and 2016 Day 16 for cumulative bytes copied per output byte. Report compilation separately. Compare live store entries and native retain/release traffic at equal progress.

### OCaml interpreter

**First target — let the host GC see dead data.** `vector.ml` already supplies balanced joins and splits. `value.ml` has persistent key and order maps. `fast.ml` already specializes membership and list concatenation and buffers text for `into`.

- Audit `write_cell`, `write_memo` and `isolated` in `value.ml`. The first-write undo log retains locations it records. Give each location and memo table a birth epoch. Log only state predating the current isolation boundary. A location born inside an outer branch can still predate a nested branch and need rollback there. Restore on every exit and keep escaped branch results valid.
- In `eval.ml`, resolve lexical slots where proven and trim captured maps. Let the OCaml GC collect unreachable recursive closures. Avoid a second heap manager.
- In `vector.ml`, compare packed leaf arrays against the current one-element leaves. Fill fresh arrays, then publish immutable blocks. In `traversal.ml` and `fast.ml`, use leaf walks and extend the buffer strategy to `join`. Never mutate an array reachable through an old value.

**Check** run identical local-mutation workloads as scripts and inside Runner parts. Compare log entries, minor allocations, promoted words and live heap after a major collection. Verify nested rollback with both old and branch-local cells.

### BEAM compiler

**First target — reduce the environment carried by every call.** Native cons lists are good for head, tail and prepending. The existing map plus queue in `src/santa_value.erl` provides indexed keys and insertion order. Keep both advantages.

- Lower proven immutable locals to Erlang variables in `src/santa_compile.erl`. Capture a compact tuple of needed values or handles. Keep dynamic visibility and unresolved reservations on the general path in `src/santa_env.erl`. Build lists by accumulating in reverse and reversing once when the result is ready. Use iodata for text.
- A process GC cannot discard entries still reachable from the worker's `santa_cells` map. Keep that map small by avoiding unnecessary references. For escaping cells and memo tables, use explicit capture descriptors and a live root set at compiler-designated boundaries. Trace references from active and suspended callers, pending work in `src/santa_rt.erl` and snapshots in `src/santa_runner.erl`, then filter the store. Do not rely on inspecting opaque Erlang fun internals. Start only at boundaries with complete roots.
- Preserve one worker's sharing across a run. Avoid message copies per operation. Query the existing map for canonical membership. If indexed edits and rotations still dominate, introduce a chunked tree for large Santa Lists behind the same operations. Keep native cons lists for short sequential values. Measure conversion and avoid switching representations back and forth in a loop.

**Check** compare worker reductions, environment sizes, store cardinality, process heap and referenced binaries after GC. Retain a tiny tail from a large binary as a separate control. A smaller process heap alone can hide retained off-heap storage.

## 7. Delivery and evidence

**First implementation experiment.** Use the Rust VM as the pilot. Run the same workload with ordinary evaluation, direct operations alone, reclamation alone and both together. This separates speed from memory effects. Take the safe local changes to the other engines independently. Add builders and traversal cursors next. Change tree layouts or introduce destructive reuse only after the remaining profiles justify their extra complexity.

### Two runnable checks

Use the companion `ownership.santa` and `history.santa` files from this directory. Replace `santa` with the chosen CLI. For an AOT compiler, compile each file once and run the executable with the same options but omit the source path.

```sh
santa -t -s -o json ownership.santa
santa -o json ownership.santa
santa -o json history.santa
```

The first command should pass both assertions. The second should produce the same displayed part values as the test, including the untouched counter and reader at the start of part two. It exercises actual solution-mode isolation. The test additionally checks that the same pre-snapshot lazy identity compares equal. The examples cover self-insertion, re-entry, shared mutable captures in different lists, first key representation, present nil, memo hits, lazy replay and nil payloads.

The last program changes one of 64 positions 256 times. Its result is `[[14368, 0, 0], [14368, 16, 108752], [14368, 256, 1630912]]`. Each row gives final sum, retained versions and the sum over all saved boards. At step t the current list contains the last min(t, 64) positive integers ending at t, padded with zeros. This gives an independent arithmetic oracle. The three histories should agree on the final sum and differ on retained data.

These are correctness examples. For memory measurements, run one retention policy per fresh process by changing the final expression to `run(0)`, `run(16)` or `run(1)`. Vary step count and width separately. Measure just before the checksum, keeping both `xs` and `saved` live. The checksum itself traverses the saved history and allocates intermediates.

### Acceptance plan

1. **Check semantics.** Run the edition's Core, Runner and CLI suites, the examples above and randomized differential tests against the ordinary library. Force hash collisions, use equal keys with different order, store nil, delete and reinsert, retain partials, vary shadowing and trigger callback errors and Break. Compare results, identity relationships, effects, diagnostics and pull order. Check Unicode joins at combining marks, emoji and regional indicators.
2. **Check lifetime.** At 1, 10, 100 and 1,000 repetitions, hold live output fixed. Track allocated bytes, copied bytes, live cells and caches, retained backing storage, peak RSS and time spent collecting. Expect post-collection live data to plateau after warm-up. Test escaping closures, cyclic captures, a reachable growing memo and every-version history as positive controls. Release those roots and verify reclamation. Allocator capacity and RSS can remain high after objects die.
3. **Check scaling.** Use the existing performance harness at n and 4n with matching release flags. Separate membership hits and misses, text construction, walking tails, rotations, indexed changes and retained slices. Compare at equal completed work. Inspect large-input regressions even if the overall median improves.
4. **Check real puzzles.** Rerun the 20 outstanding parts independently on each engine using unchanged solutions, inputs and the earlier five-minute budget. Record answers, failures, timeouts, CPU, elapsed time and peak RSS. Then rerun the wider Advent of Code corpus. Report algorithm rewrites separately. A timeout gives a lower bound on elapsed time and no answer verdict.

The aim is that a Santa author can write a straightforward fold over a large input, save a previous state when needed, and get predictable costs from that choice. A new language primitive is unnecessary.
