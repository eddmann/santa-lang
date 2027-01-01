# Inside Rudolph’s LLVM compiler

[Build and run the compiler](README.md) from `implementations/rudolph`. The
[Santa specification](../../language/specification.md) defines observable
behaviour. The LLVM backend chooses its register formats, collection storage and
optimization guards independently of the other implementations.

## Follow a program through the compiler

Consider the weighted sum in [loops.santa](examples/loops.santa).

```santa
let weighted = |n| 1..=n |> filter(_ % 2 == 0) |> map(_ * 2) |> sum
weighted(6)  // 24
```

1. [The driver](src/driver.rs) decodes UTF-8 and chooses a compilation mode.
   [The parser](src/parse.rs) recognizes the inclusive range and pipeline.
   [Placeholder expansion](src/parse/expand.rs) turns each underscore
   expression into a function of one argument.
2. In both CLI and standalone mode, [pipeline analysis](src/compiler/pipeline.rs) can turn
   this expression into a checked integer loop. It visits 1 through 6 and
   accumulates 4, 8 and 12. Nonmatching inputs fall back to the ordinary
   call path.
3. [The LLVM backend](src/llvm.rs) loads LLVM 19 and uses its C API to
   parse and verify the generated module, set the target data layout and
   generate a position-independent x86-64 object. The CLI normally skips
   LLVM optimisation. Modules containing a whole integer `each` loop run
   instruction combining, control-flow simplification and early common
   subexpression elimination before optimised machine code generation.
   LLVM ORC links that object in memory
   against the runtime symbols exported by the CLI. The driver keeps the
   JIT alive until [the runner](src/runner.rs) finishes.
4. For `--compile`, LLVM runs `default<O2>` before emitting the object.
   The system linker driver links it with the matching runtime archive.
   The executable starts through `santa_start`. The build script uses the
   same LLVM API to compile the shared library definitions. The optional
   [cache](src/cache.rs) checks a stored input identity before parsing.
   This covers the entire source, compilation mode, executable metadata and
   LLVM override, followed by the length and digest of the module. A hit loads the shared object directly from the private
   cache or from a temporary copy on a system with a non-executable cache
   mount. The default path does not write an object to disk.

## Linked sources

[The linker](src/compiler/imports.rs) checks dependencies depth first before optimizing the entry. It accepts chains of at most 256 dependencies. Each source has its own scope and an independent emitter. Sites number the lines of all linked files consecutively, entry first, so a location in constant data or on the call stack also identifies its file. A table of first lines and paths relative to the entry turns it back into a file and a local line. The driver makes the entry path absolute first, which gives every spelling of a path one identity. The emitters share the compiled function and literal tables. A module body is a section-free top-level function in the resulting native object.

The `st_import` operation looks up a reserved store location. On a miss it runs the body over the standard library and writes the final value through the collector's normal write barrier. An absent location is distinct from a stored nil. Runner snapshots therefore include initialized dependencies and their captured state.

## Santa IR

[The IR builder](src/compiler/ir.rs) records one body per script, callback
or section. A checked operation defines a single word, its source site,
its success block and a common unwind edge. `jump`, `if_true`, `merge`
and `return` describe ordinary control flow. The success block of `%r15`
is `b15`. Sites pack a one-based line in the high 32 bits and a column in
the low 32 bits. A zero site inherits the caller's location.

Run `santa --emit-santa-ir program.sir --emit-llvm program.ll file.santa`
to compare the two levels. Santa IR is an internal hybrid representation.
Specialised arithmetic and some control flow already use target instructions
inside opaque `scalar` fragments. The listing is for inspection and has no
stable interchange format. The backend derives the runtime imports from the
surviving instructions. Calls that can fail or transfer control branch to
the common unwind block on zero. The emitter omits that check for a
small explicit list of total runtime operations. It retains their normal
successor labels because a later SSA join can refer to those labels.
Comparisons and logical operators already produce tagged Booleans.
Conditions can branch on them directly. Nil tests compare the tag without
asking the runtime to materialise a value.

### Scalar specialisation

[Scalar analysis](src/compiler/scalar.rs) attempts a second, pure entry
point for a lambda. It traces integer and boolean representations through
immutable locals, comparisons, arithmetic and conditionals. Integer values
use signed i64 registers. Booleans stay in i1 registers and the incoming
arms of a join must have the same representation. A List parameter with
a flat pattern can supply several integer fields. Wildcards take no lanes.

For example, `|[x, y]| { let d = x - y; if d < 0 { -d } else { d } }`
has two integer inputs, an unboxed local, a boolean test and an integer
join. The normal body remains available. Look for `scalar N` next to
`body N` in Santa IR, or `@scalarN` in LLVM IR.

The four-lane ABI covers positional arguments, destructured fields and
captures together. The closure stores an optional pointer to its own code
in the loaded module. [The entry guard](src/native.rs) checks saturation,
holes, concrete List shape and the integer payload of each used lane.
Captured cells are read at application time. A successful scalar call
needs no application region, stack entry or frame. It returns one tagged
word. The zero sentinel here requests ordinary dispatch using the
original arguments. These bodies cannot write, force a sequence or call
user code. Speculative work can therefore be discarded safely on overflow
or a failed division guard. `&&` and `||` branch, so a skipped operand costs
nothing even when it contains direct calls.
General mode and library compilation omit these entries.

### Whole-program inference and direct calls

[Representation analysis](src/compiler/analysis.rs) walks the expanded
file, including setup, test bodies, inputs and parts. It tracks simple
values, coordinate pairs, collections and known functions through lexical
bindings, patterns, branches, calls and pipes. Each uniquely named
immutable top-level lambda gets a parameter vector and a result summary.
Arguments flow into that vector, and its result flows back to callers.
The compiler repeats this until summaries stop changing or it reaches
the analysis budget of at most 64 rounds. This includes recursive edges.

`Bottom` means no evidence yet. Conflicting observations join to
`Dynamic` (two-element integer pairs can also widen to List). Mutable
bindings, unresolved calls and partial application limit precision.
Summary results are predictions. Early returns, escaped functions and
unseen calling contexts can give a different answer at runtime. Santa
still accepts the same programs and checks values dynamically. Tinsel
does its own independent static checking.

Use `--emit-santa-ir` to see the summaries and `direct N` bodies. The
compiler attempts a direct entry for closed scalar functions with one
to three simple parameters when the hints permit integer arguments.
For example, in [direct-recursion.santa](tests/functions/direct-recursion.santa)
the call from `scale` to `fib` and both recursive calls can use LLVM
`call i64 @directN`. N is the declaration's source offset. A function
may directly reference itself or earlier eligible functions. Forward
references still work through ordinary lookup.

At an outer call site Rudolph evaluates the callee and arguments first.
It uses existing inlining where possible. Otherwise `target` verifies
the actual closure's module and declaration. Partials, memoized wrappers
and different functions fail this check. The direct graph passes
unboxed integers and a decreasing application budget. Internal edges
need no call frame, heap argument vector or dispatch loop. Overflow,
an unsuitable result or an exhausted budget returns the zero sentinel
and resumes ordinary Santa with the original arguments. The budget is at
most 512 nested calls. After such a miss the next 16 calls of that function
go straight to the ordinary path, and four times as many after each further
miss in a row. A deep recursion or a long tail loop therefore repeats only a few
attempts, not one per level. Only pure computations can run twice. The
ordinary path owns errors, stack traces and proper tail transfer.

### Temporary ownership

[Parameter analysis](src/compiler/parameters.rs) counts reads and rules
out writable, shadowed or captured parameters and locals. A register
binding used once as a consumed operand can pass through `take` when
it holds a parameter, a collection literal or a call result.
The runtime moves a handle's value out of its pinned slot into a
temporary. This can leave the callee as the only owner of its data.
Other bindings, snapshots and persistent tails retain their own
references, so copy-on-write still protects them. Immediate values need
no transfer. Multiple reads and unknown aliases retain ordinary sharing.

An immediately indexed List literal with no spreads and a nonnegative
literal index can disappear entirely. In `[a(), b(), c()][1]` the
compiler evaluates all three expressions in order and retains the
second result. An out-of-bounds index produces nil after evaluation.
This optimisation cannot discard observable errors or effects.

### Collection passes

[The numeric loop pass](src/compiler/pipeline.rs) runs before the checked
call rewrite below. It recognises bounded ranges and possible List inputs.
A List guard borrows the evaluated source, reads its length and loads one
integer by index without consuming the List. The compiler threads each
accepted element through consecutive pure `map` and `filter` stages in
SSA. Supported terminals include `sum`, `count`, `size`, `fold` and
`reduce`. A reducer can be a checked arithmetic operator or an eligible
integer function. A `fold` starts with its explicit seed. A `reduce`
carries an extra bit through the loop. Filters preserve it when they
reject an item. The first accepted item initializes the accumulator.
If none qualify, ordinary dispatch raises the original `Empty` error.

The compiler commits the source expression after planning all stages.
An effectful source must be the first operand in evaluation order.
On a guard miss the ordinary expression reuses the original source word.
Unsupported shapes, lazy inputs and mixed values retain normal behaviour.
An eager transformation followed by `find` cannot use an early exit
because an unvisited item could still fail. Use `--emit-llvm` to inspect
`fused list stages=2 sink=fold` on the
[fold workload](tests/collections/fused-fold.santa).

The second pass covers a different set of cases, including effectful
callbacks.

* The compiler tracks unshadowed standard bindings and one-argument
  partials. It replaces a direct producer temporary consumed by a unary
  aggregate with `fuse`. Only an immutable consumer lookup can intervene.
  An explicit binding, a spread or arbitrary code blocks the rewrite.
  The operation carries both source sites, producer, arguments, consumer
  and a tail flag for the fallback. For example, `sum(map(id, xs))` and
  `xs |> map(id) |> sum` both qualify.
* [The fused loop](src/fusion.rs) checks callable identity, partial slots,
  callback and input before the first effect. Lists and Strings can
  feed `map`, `filter`, `filter_map`, `transform` or `flat_map` directly
  into `sum`, `min`, `max` or `size`. It traverses each inner group of a
  flat map in order. A pending consumer error is discarded if a later
  producer fails. User calls still have ordinary application regions.
  Lazy inputs retain their pull schedule, sets retain deduplication and
  dictionaries retain keys through the general path. This pass fuses one
  adjacent producer and consumer. It never interleaves two eager callbacks.
* `index_word` decodes a tagged index directly, including negative offsets.
  Inline words and integer pages return tagged integers or nil without
  constructing a BigInt. `assoc_word` can write a tagged integer or nil to
  an existing packed page after checking the callable, input identity and
  bounds. It releases the temporary before copy-on-write. Widened pages,
  the reserved minimum i32 and larger values retain general semantics.
  [Differential tests](tests/checked.py) compare both backends to ordinary
  calls, including observable effects and errors.

### Automatic parallel execution

Large, pure reductions over a bounded range can run across cores. For
example, compile the following script with `--emit-santa-ir` to find a
`chunk` function or with `--emit-llvm` to see the call to `st_parallel_range`.

```santa
1..=1000000 |> filter(_ % 3 != 0) |> map(_ * 2) |> sum
```

The [pipeline pass](src/compiler/pipeline.rs) reuses its checked scalar
emitter to compile a separate function of three integers. Each chunk takes
a first item, an inclusive last item and a signed step. The only
loop-carried values are the index and the local total. Callbacks can use
the current item, scalar locals and proven immutable constants. A read of
a mutable capture, an effect or an unresolved call prevents outlining.
The worker has no Santa frame or runtime calls. Its result is a tagged
integer, with zero reserved for a failed guard.

Eligible terminals are `sum`, `count`, `size`, `fold(seed, +)` and `reduce(+)`
after pure `map` or `filter` stages. Bare syntax range sums and sizes keep
their closed forms. The other three terminals also qualify on bare ranges.
An additive fold requires a proven Integer seed. Workers start at zero and
the caller adds the seed once after joining, including on empty input.
An empty reduction or a chunk with no accepted term goes through ordinary
evaluation so the original call owns any `Empty` error. Arbitrary callbacks
and Decimal arithmetic cannot be regrouped.

A leading `by` with a known positive stride can sample
a syntax range before any callback. The inclusive `range(a, b, step)`
constructor can supply a signed stride. The caller handles empty exclusive
ranges. The runtime checks direction, aligns the last item and splits by
position, including for descending ranges. Each count can increase by at
most one per item, so the checked unsigned length bounds its accumulator.
Sums check signed arithmetic within each chunk. The caller combines at
most 64 partial totals in 128 bits and checks the final tag range. On any
miss it discards all partial results and evaluates the original expression,
preserving arbitrary precision and the first error with its stack.
[Regression tests](tests/range_chunks.rs) check eligibility and replay.

The [scheduler](src/parallel.rs) lazily starts helpers up to the available
parallelism, capped at eight threads including the caller. It divides a job
into at most eight chunks per thread. Each thread claims the next free
chunk as it finishes its current one.
An occupied pool or a single available CPU keeps execution serial.
The caller waits for all workers, including after a failed guard, before
resuming Santa or unloading native code. Range jobs currently require
524,288 through 2³⁰ terms, with a grain of 65,536. The upper limit bounds
speculative work after an early failure. Short, statically known unit-step
loops stay inline. Other ineligible sizes run the chunk function serially.

The [eager List map path](src/native.rs) also uses the scheduler when the
actual callback is the built-in `upper`, `lower` or `md5`. It checks every
element is a String before starting. It copies UTF-8 in batches of at most
1 MiB and 8,192 items, preserving each String's boundaries. Workers use the
same conversions as ordinary calls and return owned buffers. Only the
caller constructs Santa values, in input order.

[User callbacks](src/rows.rs) have a separate admission path. A saturated
distributed `map`, `filter`, `filter_map` or `transform` over a concrete List
can use it. Each row uses the ordinary transform rules, including the
distinction between skipping an item and emitting `nil`. The caller joins
collected rows in input order only after every row succeeds. Ranges and
lazy sources, Sets and Dictionaries keep their existing traversal.

For a fused `sum`, `min`, `max` or `size`, each chunk returns a summary.
`count` uses the same path as filtering and measuring the result.
Only signed 64-bit Integers qualify for numeric summaries, so even the
largest batch sum fits in 128 bits. A Decimal, unsupported value or failed
guard discards all summaries and replays ordinary evaluation. This preserves
rounding and ensures producer errors take precedence over consumer errors.
Short-circuiting consumers such as `find` keep their ordinary traversal.

* The compiler assigns a work charge to eligible bodies. It excludes
  imports, breaks, spreads, unsafe builders and native loops that could
  bypass the budget. Calls can only enter another checked body, a pure
  scalar kernel or a supported service. These include arithmetic, selected
  text operations, folds and local memoization. The runtime checks service
  identities and operand shapes. Unsupported calls request replay.
* The caller walks actual captures, partial slots and compositions. It
  copies initialized immutable values, including flat Lists and Dictionaries
  of scalar data. External mutable cells, existing memo tables, unresolved
  forward slots and functions hidden inside containers prevent dispatch.
  The worker reconstructs callable bindings using immutable descriptors
  and code addresses. The pool joins before the loaded image can go away.
  Each row gets a fresh store, collector and diagnostic stack. Recursive
  local bindings and memo tables use ordinary reservation and dispatch.
  Only scalar data and flat scalar collections can leave the row.
* Admission requires 16 through 8,192 rows, at most 4 MiB each of charged
  input and output and a 128 KiB capture budget. A successful isolated first
  row contributes its result and estimates the work. Small estimates stay
  serial. A worker uses a checked 64 MiB stack and inherits the caller's
  remaining depth and stack limits. Every row has a finite instruction and
  bulk-operation budget. This limits speculative work even if a later
  callback would otherwise diverge. A failure anywhere discards the private
  results and restarts ordinary traversal from the original operands.
  The caller then reports the first error with its original stack.

Set `SANTA_RUDOLPH_ROW_STATS=1` to report each submitted batch on stderr.
`copied` is charged input bytes including a per-value allowance.
`helper_chunks` counts chunks returned by helper threads on a successful
batch. `committed=false` means serial replay. [Regression tests](tests/rows.rs)
compare results, errors and effects with the general path.

These optimizations are automatic in the optimized CLI and standalone
executables. The Core adapter does not outline ranges. Forcing the source
library with `SANTA_CONFORMANCE_LIBRARY` disables library substitutions,
including eager parallel maps.

### Staged updates in integer loops

[The edit pass](src/compiler/edits.rs) targets a flat unary callback that
updates a captured scalar, a mutable List through standard `assoc`, or both.
It runs only from the integer `each` traversal, which discards the callback
result. Ordinary calls to the same function still return the actual result.

For example, consider two updates of a [packed list](tests/collections/packed-access.santa).

```santa
let mut xs = [0] * 256
0..10 |> each |i| {
  xs = assoc(i, i + 1, xs)
  xs = assoc(0, xs[i] + 1, xs)
}
```

The second update must read the pending first value, even when both
indices are zero. The compiler forwards pending writes in program order
using runtime index comparisons. It stages up to eight stores and an
optional final scalar assignment. Only side-effect-free expressions can
enter this region. The guards check the actual closure, cells, bounds,
representation and arithmetic before committing any store. A failed
guard runs the ordinary body once, including any error or partial effect.
The one-iteration fallback uses copy-on-write pages and the collector
write barrier.

When only tagged values and an exclusively writable dense buffer are
required, LLVM can run the entire loop. The preheader checks the captured
slots and obtains a bounded window on the buffer. An aliased buffer or
one with a cached spine declines this path. Two phi nodes carry the index
and optional scalar across iterations. There are no runtime calls or
allocations between acquiring that window and the last memory access.
Every address is bounds-checked before use. A value must fit the packed
range or be nil before any writes for that iteration can commit.

A callback that updates only an accumulator can index one captured List.
The compiler checks that the source is free in the callback and distinct
from the accumulator. A dense source supplies a read-only window, even
with a live snapshot or cached spine. No stores target that window.
Paged integer sources use checked single-iteration loads. Other sources,
shadowed names, wide values and exceptional indices retain ordinary
execution at the first iteration that cannot be specialized.

The loop returns the last committed index and scalar to the traversal.
If an operation cannot proceed, the traversal retries only the current
iteration. A miss on the first iteration immediately takes the staged
path. This preserves previous effects and allows an ordinary `assoc` to
grow a List or widen a page. The outer traversal still owns the callback
scope, diagnostic frame and collection region. [Regression cases](tests/edits.rs)
cover aliases, overflow, snapshots, descending ranges and partial commits.

## Execution and storage

* The scanner and parser in `src/parse` preserve original byte offsets, check
  syntax and numeric literals, then expand placeholder regions. A file-wide scan
  collects binding names and checks nested sections before optimized
  lowering. It includes destructuring, nested functions and test suites.
  A one-shot CLI solution run omits code for tests after accounting for
  their declarations, section validity and shadowing. Test invocations,
  emitted modules and linked executables retain the suites.
  The compiler indexes line starts and UTF-8 continuation bytes once. An offset lookup counts Unicode scalars, folds CRLF
  and discounts an initial byte order mark. This avoids rescanning every
  earlier line for each emitted instruction.
* `src/compiler.rs` builds Santa IR. Programs, lambdas, and deferred
  suites become functions. Short circuiting, guards, branches and matches
  use native basic blocks and SSA joins. The constant data contains literals,
  binding patterns, capture names, source sites and section metadata. Execution
  never decodes an expression tree.
* One machine word represents a tagged signed 63-bit Integer or a frame
  handle. Add, subtract and multiply use LLVM signed overflow intrinsics.
  Integer comparisons use `icmp`. Overflow and non-immediate operands branch to
  generic operations on the already evaluated values. Integer operations
  promote to arbitrary precision. Mixed numeric comparisons retain exact order.
  [Runtime integers](src/integer.rs) have a separate representation from
  LLVM words. Every signed 64-bit value fits inline in a Santa value.
  Checked overflow, including division of the smallest word by -1, goes
  through BigInt. Immutable wide values share storage. Every operation
  narrows a result that fits, so a computed key and an equal literal
  compare and hash identically. Division rounds toward negative infinity
  and the remainder has the divisor's sign.
* `src/frame.rs` implements the ABI. Zero signals an abrupt completion. A
  dispatcher in `src/apply.rs` saturates positional holes and drives tail calls
  iteratively. Closures retain lexical mappings to locations. A separate map
  records forward references without making reservations visible to ordinary
  name lookup. Memo entries and writable locations live in a store that can
  be copied independently of function identities.
* `src/sequence.rs` and `src/pattern.rs` implement one-step continuations
  and per-path observations. A lazy remainder freezes the items already seen
  and remembers an observed end or the corresponding continuation. The runner
  copies snapshots at the part and assertion boundaries and publishes output
  from a common transition sequence for JSON and JSONL.
* `build.rs` invokes the same parser and emitter on the unmodified Santa
  library and compiles it to a native object. Startup installs the eleven
  operator values and eleven public services, then executes the 72 Santa
  definitions. After argument saturation, `src/fast.rs` specializes selected
  calls to those exact closures. This includes `uncons`, indexing, membership,
  concrete sizes, collection builders, transformations, lazy zip and reductions.
  Unsupported shapes run the compiled definition. Shadowed definitions and
  alternate library sources bypass specialization.
  Other fast paths cover concrete chunks, in-bounds List updates,
  numeric predicates, variadic extrema, range membership and vector
  addition on two concrete Lists. The latter checks lengths before
  checking elements in order. Lazy chunks still run the Santa definition.
* In `santa-core` an explicit source path disables the module's
  `specialize_library` flag. Both ordinary call dispatch and direct `assoc`
  assignments check it. The flag is independent of the library metadata
  used for diagnostics and of whether the code came from the precompiled
  object or a newly loaded module.
* Specialized traversals advance an owned cursor, sharing immutable data
  across traversals. Lazy transformations still run each callback at the
  requested pull. Reduction loops use ordinary function application and
  preserve the break boundaries of the corresponding Santa source. Eager
  `flat_map` consumes each group before calling the function again. List
  bindings use direct indexing. Match arms still share observed lazy prefixes.
  Bounded range materialisation can fill integer pages directly. A pure
  range can skip ahead by arithmetic. Skipping a lazy stream records a
  count in its continuation and waits for the first pull before discarding
  values, including every effect of producing the discarded prefix.
* Lists of up to twelve small integers or nil use inline words. A wider value
  switches a short list to a shared copy-on-write buffer. A thirteenth element
  promotes the buffer to a persistent vector. Once the first 128 values are nil or
  integers between −2,147,483,647 and 2,147,483,647, `src/list.rs` stores
  them in 128-slot pages on a persistent directory. Each word uses 32 bits
  with a reserved representation of nil. A wider integer or any other type
  converts just the affected page to general values. Equal Lists hash the
  same across representations. Equality compares contiguous runs of packed
  integers directly, even for slices starting at different offsets.
  The collector visits exposed values on widened pages, including slices.
* Repeating a single List element at least 128 times shares one page
  across the directory. Integers, nil and coordinate pairs use their
  packed representations. Other values occupy one repeated-value slot.
  The first write to a repeated page materialises only its 128 entries.
  A repeated closure retains its identity and remains visible to tracing.
* Repeated in-bounds integer edits can flatten a packed directory into
  one contiguous i32 buffer. The staged path requires at least 4,096 elements,
  zero starting offset, homogeneous integer or nil pages, and one edit
  per sixteen elements on average. The edit count resets when a directory
  is copied. A whole-loop preheader can also flatten a unique, zero-offset
  packed List if at least one iteration per four elements remains.
  A unique flat buffer supports direct reads and writes. A
  slice or shared write builds a persistent page directory on demand
  and caches it for later branches from that version. A subsequent edit
  of a version with a cached spine uses copy-on-write on the spine.
  This trades the conversion and possible short-lived duplicate storage
  for cheaper repeated random access.
* A two-element List literal uses a single pair constructor. For an
  inferred integer pair, `point` first checks the two tagged words to
  avoid allocating temporary BigInts. When the first 128 elements of a
  List are packable coordinate pairs, pages store rows as two i32s each.
  A non-coordinate update widens just its page. Negative 2³¹, nil and
  wider coordinates use general values. Slices retain the page offset.
* [Set and Dictionary indexes](src/storage.rs) specialize to native i64
  keys or pairs, triples and quadruples of i32s. Triples reserve the nil
  representation in the last lane. Nil and out-of-range components use
  the general index. The ordered vector owns the original keys, so
  specialised indexes need no heap key objects. The first incompatible
  key rebuilds a general index over the live entries, preserving absolute
  positions after front removal. Insertion order and the first equal key
  remain observable. [Point indexing](tests/collections/point-index.santa)
  exercises both the page and index representations.
* Two packed integer Lists can concatenate by copying visible spans
  into a new dense buffer. Nil retains its sentinel. The right operand
  must be at least 128 elements and at least half the size of the left
  (rounded down), so a small append never copies a large prefix. Above
  131,072 elements the left side must already be dense. The shortcut
  stops at 67,108,864 elements. A left operand of at most an eighth of
  the length goes in front of the right one, so prepending an item does
  not copy the List. Other concatenations append item by item. Both use
  the buffers at the ends of the vector, because an im-rc 15.1 tree merge
  can panic on long sequences of two-element appends. A shared page or directory is copied on write.
* The compiler recognizes direct and piped assignments back to the same
  location through `assoc`. After evaluating operands in order, the runtime
  checks the distributed closure, input identity and an integer key.
  Eligible dictionary edits and in-bounds packed list edits release the
  operand before updating the cell. Captured copies, snapshots and older
  values still share immutable data. Re-entrant writes that replaced the
  input, shadowed functions and other cases take normal dispatch.
* Every List node, Set, Dictionary, function and lazy sequence records two bounds as it is
  built. One is the newest location or memo table that it can name, which the
  [collector](#reclaiming-captures-and-memo-tables) uses to skip older data.
  The other is the nesting of Sets, which hash lookups compare recursively.
  Both stay conservative if the item responsible is later replaced.
* [Nested values](src/nested.rs) can be deeper than any native stack, such as
  a list of `[head, tail]` pairs. Equality recurses for 32 levels and then
  moves deeper pairs to a work list. Display keeps an explicit stack of open
  containers. A Set lookup compares its candidates with only two native levels
  if another comparison made it, because Sets can nest a thousand deep. The
  destructor of a container detaches its contents and, below
  32 active destructors, leaves them for the outermost one. Hashing ignores
  what lies below 1,024 levels of Lists, so equal keys still hash alike.
* The optimized library buffers text for `join`, `replace` and String
  reversal, and uses signed word operations with a BigInt fallback. Sorting
  alternates between two arrays while calling the comparator in Santa’s
  prescribed merge order, including inconsistent and effectful comparators.
* `sum` computes the total of a bounded range from its ends, in generated code
  as well as in the runtime. It streams any other input. It keeps the exact Integer total until a Decimal
  arrives. When the next addition could round in binary64, it starts a
  parallel Decimal total from the still exact prefix. Decimal failures stay
  deferred until the entire input has been validated and are discarded for
  all-Integer inputs. This preserves the effect of a late Decimal without
  retaining every input value.
* `src/storage.rs` stores the first Set or Dictionary entry inline,
  then uses linear lookup for up to six entries. The seventh entry
  promotes the collection to a persistent hash trie and ordered vector.
  The vector stores entries and keeps the
  first key when an equal key replaces its value. A front removal advances
  the index origin and hides older entries. Removing any other entry, as `-`
  does if the right Set is the smaller one, takes its key out of the trie and
  empties its position. Traversals pass over empty positions, but the first and
  last are never empty. A result renumbers its entries when at least 64 and
  half of all positions have expired. Trie copies
  share key objects. Memo tables also use type-sensitive hashing. Strings
  share their backing storage across slices. An ASCII buffer without CR
  has byte-aligned graphemes. Other buffers cache the full boundary
  table on demand, including CRLF and multi-scalar graphemes.
* Unicode 15.1.0 tables generated by `tools/ucd.py` are committed alongside
  [the Unicode license](UNICODE-LICENSE.txt). Case mapping, grapheme breaks,
  regex word and digit properties use those tables. The regex engine
  implements the specified ordered backtracking language. Each runner
  context caches up to sixteen valid patterns of at most 512 UTF-8 bytes
  each. The matcher reuses scratch space across candidate start positions.
  Captures, backtracking state and the step budget belong to one search.

## Calls and closures

A traversal can borrow its callback instead of cloning it per element.
For a scalar function with simple parameters, a prepared call records
where to put each argument and copies only immutable integer captures and
supplied partial arguments. A mutable cell, non-integer argument
or failed arithmetic guard sends the call to ordinary dispatch.
Partial application fills holes in order, including variadic arguments.

Both modes pass up to three arguments directly, including pipe and infix
calls. A guarded direct `assoc` assignment accepts the three operands as
a fixed array and only needs a dynamic argument vector on fallback.
Spread calls and larger calls use a list. The dispatcher retains the same rules for partial application,
memoization and tail calls.

For functions with named parameters, wildcards or fixed list patterns,
the compiler can keep bound names in registers. This includes nested
patterns such as `|[[a,b],[c,d]]| a+d`. Simple named arguments reuse the
argument vector. Other eligible bindings fill registers in pattern order.
[Lambda analysis](src/compiler/parameters.rs) records declarations,
writes and nested uses before lowering. A simple immutable local in the
outer lambda block can use a pinned register if its name is unique and
neither captured nor assigned. Tagged values travel directly through SSA.
The frame moves a boxed result into its retained prefix before clearing
initializer temporaries. A single-use local holding a call result or
fresh collection can transfer its handle into the next call. Such a
local has its own register even if the initializer returned a pinned
value. Any older reference still protects its data through copy-on-write. Parameters and locals needed by a nested closure
stay in the lexical environment. Flat functions can index a table of
capture slots resolved at closure creation. Each slot holds a value or a
location, with uninitialized references checked when read. Captured mutable variables
remain shared locations. For indexed functions the slots themselves
are collector roots. They replace duplicate copies of the same bindings
in named maps. A function with dynamic locals can still index individual
free names when no binder can shadow them.

A unique mutable local declared directly in a lambda body with no
nested lambdas, match arms or conditional bindings can occupy a private
register. The initializer runs before that register is installed. Each
read produces an independent value, so a later write in the same argument
list cannot change an earlier argument. A closure that can capture the
local forces the normal shared location path.

For a known unshadowed binary function such as `map`, the emitter can
lower `xs |> map(f)` to one saturated call. It evaluates `xs` first.
Holes, extra arguments, spreads and potentially shadowed names retain
ordinary partial application. This rewrite applies to the optimized
program emitter with the distributed library.

Fixed-arity calls carry up to three values in a stack array. When an
indexed user callback has no tail transfer it can bypass the dispatcher.
It still has the checks for depth and stack, a diagnostic frame, parameter
binding and a reclamation region. Only an empty register buffer of up to
256 slots may survive the call for reuse. Partial, memoized, composed
and tail-transferring functions retain the full dispatcher.

Calls transfer temporary arguments to the callee. Parameter registers
are retained for later reads. The runtime records the register and probe
counts at each body entry. Before the next item it drops the preceding
item’s temporary values, preserving outer arguments, builders and matches.
For updates such as `seen = seen + #[x]`,
the emitter can extend the writable cell directly when the right side is
a literal collection of values or names without effects. A shared version
still triggers copy-on-write. Calls, spreads and assignments in the right
operand retain normal left-to-right evaluation.

The compiler records source sites for nested tags, list patterns and
dictionary patterns in required bindings. The first failed explicit tag
check raises `Type`. A structural mismatch raises `Pattern`. Both point to
the failing node, including checks on missing fields supplied as nil.
Library patterns inherit the public call site. Conditional bindings and
match arms can fail without raising either error, but a failed producer
still interrupts the operation.

The compiler and runtime archive must come from the same build. Regenerate
saved LLVM IR after upgrading. Previously linked executables remain independent.

### Depth

[stack.rs](src/stack.rs) runs the program on a thread with 1 GiB of stack. Two
checks limit recursion. A counter admits 4,096 nested user functions. A chain
of tail calls counts once. Library functions and lazy stages do not count, so
how a program reaches its next function makes no difference to the number.
The other check compares the stack pointer with a floor. Every application,
pull and import makes it first, since these are the only ways to nest without
limit. Everything else, such as a comparison, has a fixed depth and fits in the
8 MiB below the floor.

Without optimisation LLVM gives most values a stack slot, so the frame of a
function grows with its length. The compiler counts the values of the largest
one, and the floor lies that much higher. The same bound limits how deep a
direct entry may nest, which makes no checks of its own.

## Messages

[report.rs](src/report.rs) puts every runtime error into words (§11.5) once,
when the error has left the program. Nothing about messages runs on a path
that succeeds. Compiled code never raises an error itself. It returns to the
ordinary operation, so all routes report the same.

A program's own operation describes its operands. A failure in the library
starts as a bare code, because native replacements, fused loops and Santa
definitions fail in different places. While it unwinds, each library call that
it leaves adds its name and the types of its arguments. The outermost one wins,
and a user function seals the result. A value such as `list = into([])` has no
name of its own, so a failure looks it up in the library by identity. The
types are compared with the embedded `stdlib/arguments.txt`.

A stream remembers the library call whose Santa body created it. A contract
that fails during a later traversal names that function, or the native
constructor, and has no arguments to check.

The driver keeps the source and the text of each import for the excerpt and
for similar names. An executable or emitted module embeds them.
[Tests](tests/messages.rs) compare the routes.

## Reclaiming captures and memo tables

Direct immutable declarations can keep their value in the environment.
A self-reference or an earlier forward capture uses the reserved location,
as does a mutable binding that needs shared storage. Closures that escape a call preserve the identity
of both the function and its locations.

`src/reclaim.rs` traces locations and memo tables at application and Runner
suite exits. It restricts each trace to the handles allocated since entry.
Suspended native callers, Rust temporaries and Runner snapshots all predate
those handles. Santa values are persistent, so the only ways to expose
a new handle to an older object are a cell write or a memo table insertion.
The collector records writes that can expose handles, even in nested calls
which allocate nothing themselves. Memo keys are recursively hashable, so
a result known to contain no handles can skip the write barrier. The trace
starts from the changed objects, any returned value or Break payload,
and the suite environment
when applicable. It follows references through closures, lazy state,
containers, partials and memo entries, including cycles. The enclosing
application inherits surviving handles. Handle numbers never repeat.

Every container and closure records the newest handle it can name. The trace
passes over a value whose handles all predate the region, without looking
inside. A helper with one local cell therefore costs the same whatever the size
of the Lists, Dictionaries and memo tables it updates. A container that does
name a new handle is scanned completely once per region that sees it.

The tail dispatcher also collects between activations, starting after
256 initialized handles and adapting the interval to the surviving graph.
The next target, arguments and pending memo completions are additional
roots at this point. A `breakable` in tail position is a transfer as well. The
chain only remembers how many memo entries were pending at the latest one,
since those begun inside it have no result if a Break ends it. Collection never inspects raw Rust or LLVM stacks.

For local testing, set `SANTA_RUDOLPH_GC_STRESS=1` to collect at every tail
transfer with eligible handles. `SANTA_RUDOLPH_GC_STATS=1` prints the final
store counts, peak simultaneous initialized handles and the number swept
to standard error. These are handle counts. They exclude immutable values,
snapshot copies and the contents of memo tables.

## Guarded integer calls and loops

Both the CLI and standalone path can inline arithmetic and emit loops with
explicit back edges. The Core adapter, standard library build and CLI with
`SANTA_RUDOLPH_GENERAL=1` keep the general emitter. In all modes tagged
integer division and remainder guard zero and correct for floor division
before falling back to the runtime on exceptional operands.

* A named, immutable arithmetic function can be inlined at a short call
  site. The original target and arguments are evaluated once before the
  type and overflow guards. Failure calls the original function with the
  same values. The compiler tracks integer literals, aliases, holes,
  trailing arguments and simple closures such as `let mul = |k| |x| k*x`
  followed by `let twice = mul(2)`. It considers only preceding declarations
  in scope. A second binding of a tracked name anywhere disables this
  optimization. Inlined helpers cannot recursively expand more helpers.

* Directly let-bound immutable functions with simple named parameters can
  loop over their arguments in registers. The compiler accepts direct,
  saturated self calls in tail position, integer arithmetic, comparisons,
  simple immutable locals, and branching including early returns. It
  rejects a parameter or local shadowing the function, mutable targets,
  unknown captures, and operations outside that subset. Known integer
  constants and simple arithmetic helpers can participate in the loop.
  A guard that fails inside the loop writes the current arguments back to
  the parameter registers through `resume`. The ordinary body continues from
  that iteration and its next tail call can enter the loop again.
* A finite syntax range followed by zero or more pure `map` and `filter`
  stages ending in `sum`, `count`, `size`, `find`, `fold`, `reduce` or `each` can run as one
  traversal. A fused `find` exits on the first hit. A fused `fold` needs an
  integer seed and supported arithmetic reducer. The compiler recognizes
  pipelines, nested calls, and composed stages. It supports both directions,
  optional inclusivity, and integer projections or predicates over one
  argument. A named callback, partial or one call to an arithmetic helper
  can participate, so `map(|x| twice(x))` and `map(twice)` can both fuse.
  The induction variable and accumulator stay in registers.
  If any binding pattern in the file could shadow a required standard
  name, the compiler retains ordinary calls. This conservative check also
  excludes shadows in unrelated scopes. This pass assumes the distributed
  [standard library](../../stdlib/standard.santa) is unchanged.

* A separate [runtime loop](src/fast.rs) handles effectful `each` over a
  finite tagged range. It checks a unary flat callback with no tail
  transfers before the first iteration, passes the index as a tagged word
  and reuses the frame buffers. An ordinary iteration retains its own
  collection region, control transfers and error handling. A whole-loop
  callback can consume a prefix in one invocation and return its last
  committed index. There is no replay.

Runtime guards verify dynamic inputs and the final tagged result. Intermediate
arithmetic uses checked signed 64-bit operations. Division and remainder
guard zero and the minimum-integer divided by minus one before correcting
LLVM truncation to Santa floor division. Guard failure restarts only the
pure region with its original arguments or range operands. A tail loop
instead resumes at the failed iteration. No user effect can occur inside a
speculative region. A late overflow in a fused traversal can therefore cost
a second traversal. A captured effect, spread or unsupported expression
prevents the corresponding specialization altogether.

```sh
santa --compile ./loops --emit-llvm loops.ll examples/loops.santa
grep -E 'integer tail loop|fused range|inline integer call' loops.ll
./loops -o json
santa -o json examples/loops.santa
```

The example computes a modular Fibonacci term through 100,000 tail calls
and a sum over a 10,000-element range. Both runs yield
`[911435502, 50010000]`. Inspect the IR to see which loops were eligible in
your program. Use JSON output to compare execution time in `duration_ms`
separately from compilation time.
