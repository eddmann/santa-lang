# How Olive runs Santa on BEAM

Olive uses Erlang/OTP as a compiler and runtime. Follow [a closure through the generated instructions](docs/BEAM.md) with `make inspect`.

## From source to execution

The [compiler](src/santa_compile.erl) emits a module with one public function, `plan/0`. Calling it returns a tuple of the setup function, part functions and test plans. Deferring execution lets the Runner take a snapshot after setup and evaluate each part independently. A Core script has no part functions or test plans.

The [embedding API](src/santa.erl) runs each script in a fresh monitored process. The generated module uses a fixed name to bound atom allocation. The API serializes module loading and execution on the node so a second call cannot replace active code.

## Module guide

* `santa_scan`, `santa_parse` and `santa_sections` implement UTF-8 decoding, tokenization, precedence parsing, placeholder lifting, validation and deferred section registration. Identifiers stay binary strings. Fresh placeholder names have a separate representation.
* `santa_imports` walks the syntax tree depth first. It assigns a numeric index to each normalized dependency path, detects cycles and validates dependency bodies as Core programs. The compiler emits a tuple of setup functions, one per dependency. The private `modules` binding contains these functions, the standard environment and a store cell for initialized results. A closure that uses an import captures this binding. Runner snapshots and store tracing handle cached values as ordinary reachable state.
* `santa_compile` lowers the program to Erlang abstract forms and calls `compile:forms/2`. Erlang case expressions implement branching. Generated BEAM funs take explicit lexical captures, arguments and the function itself. The compiler lowers unambiguous immutable locals to Erlang variables and retains only referenced bindings, including transitive uses in nested functions. Runtime helpers implement dynamic operations, including matching on structural pattern descriptors. The source AST is discarded after compilation.
* `santa_env` keeps visible bindings, inherited forward candidates and the current body's reservations separate. BEAM maps persist both environments and stores. The Runner can restore a snapshot while preserving the identity of a previously constructed closure, memo wrapper or lazy sequence.
* `santa_store` assigns increasing per-worker location numbers. Each non-tail call preserves older locations, including current values written through aliases. At a tail dispatch or return the collector can reclaim younger cells by tracing the outgoing value, pending memo writes and those older contents. Builders also report their live state. The Runner traces program and fixture roots before saving each independent persistent snapshot.
* `santa_limit` runs the compiler and each program in a monitored process with a heap limit. That process cannot report its own exhaustion, so the caller remembers the last call frame it saw while memory grew and builds the `Resource` error from it. A copy between processes repeats shared data and cannot be interrupted. The frame therefore holds no program values, and a result is measured before it leaves the worker. The stack keeps the innermost 100 frames and the outermost one.
* `santa_rt` supplies arguments, tracks source frames and dispatches saturated calls. Generated tail sites return requests to a tail-recursive Erlang loop. Pending memo writes are data. A Break crosses call boundaries and a breakable invocation catches it.
* `santa_message` holds the words of every diagnostic and runs only after a failure. A call from the program into the library puts the public name of the callee into its call site, and the frame keeps the types of the arguments. Callbacks and lazy recipes carry that site, so native code, Santa definitions and delayed traversals all name the function that the program called. A `Type` failure compares them with `ebin/arguments.txt`, the build's copy of the shared table. The host then adds what needs the source text: the marked line and a similar name for an unknown one. A compiled program carries its sources in a module attribute for this purpose.
* `santa_value` defines operators, Display, typed equality, hashability and one-step probes. Immutable insertion-order queues preserve key representatives independently of hash lookup. Removing a member searches its queue from both ends, so the first and the latest members go quickly from a large Set. `santa_pattern` shares observations at absolute structural paths during one match and freezes the observed portion of a captured lazy tail. Each mismatch records its own position and cause. Mandatory bindings report `Type` for a failed explicit tag and `Pattern` for a failed structure. Conditional tests discard only the mismatch, so producer errors propagate.
* `santa_unicode` uses Unicode 15.1 property tables for grapheme boundaries and full casing. `santa_regex` implements the santa-lang 2.0 scalar regex grammar and ordered backtracking with capture clearing.
* `santa_runner`, `santa_cli` and `santa_host` handle snapshots, streaming JSON Patch, files and transport. Console events and monotonic clock measurements stay outside snapshots.

## Prepared programs

[`tools/persistent`](tools/persistent) starts a dedicated VM for local batch execution. [The pipe host](src/santa_persistent.erl) waits for a monitored request process to exit before accepting the next command. It keeps one source binary or linked program and one active `santa_program` module. A byte comparison guards reuse for ordinary scripts. Scripts with imports compare the complete linked program after resolving all files again. The requested path supplies the base directory every time. When the source changes, compilation and module replacement happen in the fresh process. Only the source and status travel back to the coordinator. The runner uses the same JSON Lines output path as the standalone CLI. Failed compilations invalidate the cache.

Source positions are opaque to the parser and compiler. The tokens of an imported file carry its path relative to the entry, which then appears in every location and frame from that file. A module's top level runs in the frame of the function that holds the import.

## Storage and traversal

Short Lists and Lists built by traversal are cons cells. An edit past the first 128 values, or an append to at least that many, moves the List into [a persistent Erlang array](src/santa_slots.erl). Later edits, appends and prepends then copy a path through the tree, and a suffix or a pop shares it. The array keeps spare cells in front. When prepends run out of them, or a queue has left more dead cells than live ones, a rebuild makes room in proportion to the size, so a run of such steps stays near linear. Concatenation adds the shorter side one value at a time and returns to cons cells when neither side is much shorter.

A cons list still answers reads. Once the steps spent on far indices, in any List, exceed four times its length, a tuple of its values serves further reads. The worker keeps the last 32 of these, but beyond the last four only while they hold at most 4,194,304 values together. It finds them by the identity of the list. An index built for an edit is kept until another List needs one, so several edits of the same original build it once. Patterns never measure a List: a test looks at one cell more than it has positions.

A List created by repeating one value at least 1,024 times uses the same array, sparse, with that value as its default. Updates copy only a path through the tree. An offset lets a tail share its predecessor. Tails of length two or less become cons lists, which keeps the small step and pair protocols uniform. A retained previous version remains readable after any edit. List hashing, display and equality use the same logical entries as a cons list. Materialization can still be expensive.

Concatenating a List with a large repeated suffix preserves the suffix's default in a sparse array. If the prefix is already an array with the same default, the result extends its tree and copies only the suffix's non-default entries. Both original Lists remain readable. Large non-nil repeats keep this tree during range edits so an ordinary read between batches does not force a full copy.

The optimized library uses explicit lazy cursors for `map`, `filter`, `filter_map`, `transform`, `flat_map`, `zip` and `cycle`. A cursor holds source tails, callbacks and the original call site. A delayed contract error uses that site. During a pull, the runtime separately records the consumer’s location for caller frames in user callbacks. Nested library calls preserve that location until the callback starts. Probing repeats producer effects, except when the pattern machinery replays an observation. Zip pulls columns left to right and stops at the first exhaustion. Only fold, reduce and each install a Break boundary among these new traversal paths. Predicate searches stop even on a matching nil element. Adjacent ASCII characters split directly except for CRLF. A following non-ASCII character always takes the Unicode boundary path, including an accent after an ASCII letter.

Splitting a String on the empty separator and the optimized conversion
from a String to an empty List use this array for 1,024 or more graphemes.
A List literal with a spread followed by another element, such as
`[..left, middle, ..right]`, also switches to indexed storage at 1,024
elements. Joining the segments already requires copying the prefix.
A sole trailing spread, as in `[head, ..tail]`, keeps the cheap cons path.
Argument spreads always use the ordinary call protocol. Indexing follows
a shallow array path. A suffix slice can share the original tree through
its offset, and whole-List operations such as sorting can flatten it once.

String indexing and slicing use worker-local views for the last four texts
from 256 bytes through 1 MiB. A view records the grapheme count and the byte offset
of every 64th grapheme. A slice seeks to a checkpoint and uses the same
Unicode boundary rules as ordinary traversal to finish locating its ends.
When the count equals the byte length, all units are one byte wide and
byte offsets can be used directly. CRLF is one unit, so even ASCII text
containing CRLF follows the general path. The cache compares the exact
immutable String, replaces the oldest entry on a miss and copies a view
if its retained parent exceeds the limit. It holds no Santa locations,
callbacks or execution state. Short positive single-character lookups
and out-of-budget inputs use direct traversal.

## Long sources

A BEAM function has at most 1,023 stack slots and 255 arguments, and each unfinished List element or live local needs one. The compiler builds a long List, argument list or arm table in pieces, each in a function of its own. A piece has at most 64 elements, and fewer when they are large expressions or Lists themselves. A List of constants is a constant whatever its depth. A long one or a long String takes no part in compilation. The compiler hands it to the last passes as a finished term. At most 128 locals per function get a register. Further ones live in the environment. A source that still breaks a limit of the format ends in `Resource`.

## Numeric loops

`santa_numeric` emits a second, closed BEAM function for restricted numeric operations. Each retains the ordinary compiled function for unsupported cases. No new Santa values or library functions are exposed.

* A saturated standard `each` over a bounded range with endpoints at least 32 apart can run a numeric callback with scalar assignments and optionally one captured List or Dictionary edited through `assoc`. For instance, `let mut xs=[0,0]; 0..1000 |> each |i| { xs=assoc(i%2,i,xs) }; xs` yields `[998, 999]`. The callback may also use scalar locals, conditional assignments and captured scalar state. A named BEAM fun carries these values as arguments between iterations. It unpacks the state once at entry and constructs the final tuple only on exit. A Dictionary keeps a persistent insertion queue. All arguments of chained edits read the same original table before writes start.
* A range callback may index additional captured Lists. A cons list becomes a tuple once per loop when its length is proportional to the iteration count. Sparse arrays and sealed numeric Lists already support indexed reads. Only observed elements need to be scalar.
* A local load immediately followed by a replacement at the same variable index can use one exchange. In `let old = xs[k]; xs = assoc(k, v, xs)`, both `k` and `v` must already be bound. A replacement that reads `old` keeps separate operations.
* For dense edits to a nil-filled List, the worker copies only populated slots into a private table of 64-bit words. Codes zero and one represent absence and stored nil. Sparse edits stay on the persistent tree.
* At 1,048,576 entries the dense List table first tries compact storage. The first 131,072 entries keep a direct word each for fast exchanges. Each remaining word holds two 28-bit fields, so the combined value fits a small integer on 64-bit BEAM. The worker can change either half while preserving the other because the table is private. A negative value or an integer above 268,435,453 retries the loop from its original inputs with full-width entries.
* A loop that follows another over the same collection copies the sealed table word by word. A loop with fewer steps than an eighth of a List's size edits the persistent tree instead of filling a table, and the ordinary function handles a Dictionary in that case.
* Numeric loops can call the canonical two-argument `min` and `max` on integers. Branches guard the operand types because Erlang also orders unrelated types. Shadowed names, mixed operands and diagnostics use the ordinary function.
* For a standard `fold` over a bounded range spanning at least eight steps, a simple two-argument arithmetic callback can carry its accumulator directly from iteration to iteration. Integer sums over bounded ranges also have an exact closed form.
* A direct, scalar, tail-recursive function with simple parameters can use a named Erlang fun. It passes arguments directly without Santa frame dispatch at each iteration. The specialization checks arguments and captures before entry. Unsupported arithmetic resumes ordinary evaluation for accurate source diagnostics. After a late failure the worker avoids speculating again on that code.
* A direct self-tail call that grows a small initial List with `push` or concatenation can carry a persistent Erlang `array` between iterations. Reads and appends use the array tree. The final iteration executes the ordinary function over a materialized List, so a return expression can still use arbitrary Santa operations.

The compiler excludes arbitrary calls and escaping intermediate states from these loops. Runtime guards verify the identity of the library functions and writable captures. Earlier collection versions remain intact. The only mutable table is private to the current invocation, and is sealed before its first publication. The first ordinary read materializes the resulting collection. A snapshot taken before that read can still see the sealed version. A failed guard discards the speculative work and starts the ordinary function from the original values. The packed path accepts at most 33,554,432 slots, nonnegative Dictionary indices and fixed-length List edits. Larger numeric values, sparse keys outside the allocated table and unsupported expressions use ordinary Santa evaluation.

Optimized and ordinary execution can be compared with `SANTA_OLIVE_FAST=off`. The numeric EUnit checks include a retained alias, snapshot restoration, Dictionary order, a late overflow, a shadowed library binding and mixed single and pair appends.

## Shared library

The [Makefile](Makefile) builds `ebin/santa_standard.beam` directly from [standard.santa](../../stdlib/standard.santa). Changing the shared file triggers recompilation. The compiler checks the library SHA-256 against a known revision before enabling specialized operations. An unknown digest causes a build warning and disables library substitutions. The default EUnit run also checks that the bundled library is eligible. When the source changes, review the corresponding implementations in [santa_fast](src/santa_fast.erl) before updating the digest in `santa_compile:canonical_source/1`, then compare both paths. The build compiles all 72 ordinary declarations. Execution initializes them in order over 11 services and 11 operator functions. The predicates `number?`, `collection?`, `positional?` and `sequence?` run as compiled Santa in both modes. Only a closure from the bundled `santa_standard` module compiled from this exact source is eligible, after ordinary argument evaluation, partial filling and saturation. `sort` and `reverse` collect any sequence into cons cells first, `scan` has its own loop over a finite input and `skip` moves within a range by arithmetic. Compiler output for a separately supplied library cannot set this flag. The runtime also disables numeric tail loops when installing a supplied library. `santa_fast` uses indexed membership, persistent prefix edits, ordered merge passes, native signed bit operations, reverse list builders and iodata. Unsupported shapes use the source implementation.

Set `SANTA_OLIVE_FAST=off` for ordinary library execution in a local VM. The bridge clears this setting so its explicit `--library-mode` controls the comparison. Independently, `SANTA_OLIVE_GC=off` disables store sweeping and `SANTA_OLIVE_GC=stress` traces at every collection boundary. The default threshold is the larger of 128 entries and twice the store size at generation entry or the previous sweep. Run `make test` and `SANTA_OLIVE_FAST=off make test` to compare the two library paths.

For a lifetime check after building, run `erl +S 1:1 -noshell -noinput -pa ebin -eval "$(cat tools/store_probe.eval)"`. Each row reports iterations, whether the script saves closures, worker reductions during the call, store entries before and after an explicit root trace, store entries after releasing the closures, post-GC heap words and referenced binary bytes. The probe invokes every saved closure and checks its result. The heap and binary figures include the measurement worker itself.
