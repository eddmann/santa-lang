# How Dancer runs Santa

Start with a short program in the disassembler.

~~~sh
target/release/santa-disasm -e 'let twice = |x| x*2; twice(21)'
~~~

The outer function creates the closure and passes it the integer 21. A nested prototype holds the multiplication. The compiler in [bytecode.rs](src/bytecode.rs) assigns each local and temporary a register in one of those functions. The interpreter in [vm.rs](src/vm.rs) dispatches instructions and moves the result into its destination register. Executing the same source with `santa -e` produces 42.

The nested prototype disassembles to four instructions.

~~~text
0000     1:17   Read(1, "x")
0001     1:19   Const(2, 2)
0002     1:18   Binary(0, "*", 1, 2)
0003     1:13   Return(0)
~~~

The middle column preserves line and column information for diagnostics. Registers 1 and 2 hold the argument and the constant. The multiplication fills register 0, which becomes the return value.

The register format makes individual operations easy to inspect. Dynamic type checks and frame setup still cost time, especially when a pipeline invokes a user function for each item. The compiler can specialise a closed integer loop, but escaping state, effects and unsupported operands must keep their usual observable behaviour.

## Implementation

* The lexer validates UTF-8, strips a single initial BOM and retains line-break information at token boundaries. The parser ends statements at line breaks where the grammar allows it, validates binding patterns and expands implicit lambdas.
* The compiler emits instruction operands as register numbers. Registers are local to the current prototype. Each prototype stores source positions, a constant-bearing instruction stream and child prototypes. A disassembly lists the instruction offset and location before each opcode. Destination registers come first on value-producing instructions. Branch targets are absolute instruction offsets.
* Lexical names refer to immutable values or slots in an invocation's mutable store. Function declarations reserve slots before entering a body. Closures preserve the difference between visible bindings and forward candidates. Conditional frame extensions become visible only along the path taken at runtime.
* A call saturates after spread expansion and hole filling. A tail instruction transfers control through an iterative dispatch loop. Only pending memo writes and dynamic Break handling need extra state across such transfers. Register frames are released at each transfer.
* Persistent vectors hold lists and insertion order. A persistent hash trie supplies set and dictionary lookup. Big integers are used for integer arithmetic and range terms. Decimal display expands shortest-roundtrip decimal digits to fixed point.
* A Set or Dictionary keeps its keys in a vector and an entry for each in a trie. The entry knows its place in the vector, so [table.rs](src/table.rs) can remove one from the middle by leaving a hole there. Iteration skips holes, and the table closes them once they outnumber the entries. Subtracting a small Set and splitting a few fields off a Dictionary therefore share the rest. When a Set loses a third of its size or more, the remainder is collected anew.
* The recursive pattern walker tracks whether a binding is required, conditional or part of a match. A failed required tag check raises `Type` and a failed structural check raises `Pattern`. The diagnostic points to the failing subpattern or the public call site for a library binding. In conditional probes, either mismatch selects the next branch. Errors raised while pulling an item still propagate.
* The probe operation returns an item and a continuation or signals exhaustion. A match stores observations by structural path so a later arm can replay earlier pulls without replaying their effects. A captured lazy rest copies the observed portion and resumes from its saved state.
* The Runner snapshots mutable storage, including memo tables. Earlier values share identity in each branch. Fresh closures and streams allocate new identities. A host can receive events as execution proceeds through the public Host trait. The CLI publishes one JSON Patch per transition in streaming mode.

## File imports

[The linker](src/imports.rs) follows literal imports in source order, including references in unselected branches. Every position carries the number of its file, so a diagnostic can name the imported file. Active paths detect cycles. Each completed path gets one top-level prototype and each `Import` instruction refers to its index. Chains are limited to 256 dependencies. The VM runs a prototype only on first demand, in a copy of the standard environment made before host bindings are installed. An escaping control transfer ends at this boundary. The top level of a module has no frame of its own, so a failure or a call there takes the place of the import in the frame of the function that contains it. The store traces cached values alongside other roots and snapshots them with the rest of the program state.

## Ownership and collection

Immutable functions capture values directly unless a self-reference or forward user requires a shared location. A reservation allocates its cell only when needed. Mutation uses stable slot handles. Uninitialized, occupied and free slots are distinct, and reusing a slot increments its generation. Tail transfers and ordinary callbacks can reuse a bounded pool of cleared register frames and lexical buffers. A returned frame holds no live handles. Call arguments consume single-use temporary registers. Simple parameters take ownership of their argument values.

Calls share the closure’s flat capture environment. Parameters and local declarations live in a separate buffer that is searched first. A concrete List bound to plain names and wildcards can populate that buffer directly, padding missing positions with nil.

Each function prototype counts saturated calls in the optimized VM. After eight calls the VM tries once to lower a small callback to scalar instructions or a direct captured index lookup. A scalar plan can borrow items from concrete Lists, follow branches and bind unconditional immutable locals. All list parameters are checked on entry, including unused patterns that could otherwise pull a lazy source. The compiler keeps a plan only if at least one path can return without effects.

The cache belongs to the prototype, so it contains instructions and names only. It holds no closure, argument or captured value. Every call reads the current capture, checks operand tags and uses checked machine arithmetic. Out-of-range integers, mixed operands and unsupported shapes fall back to the original bytecode before any effects. This allows two closures from the same prototype to have different captures and different argument types.

A memo key stores one or two signed 64-bit integers directly when they fit. All other argument tuples use boxed slices of hash-checked Santa values. The choice depends only on the argument values, so equivalent calls share a cache entry.

Each Runner branch has separate cell and cache pools. Snapshot copies share immutable values and copy a memo table on its first write in a branch. Function and sequence identity belongs to the immutable object and survives snapshot copies. The store can reclaim cycles through mutable cells, recursive function groups and memo results.

The collector runs at dispatch boundaries and on normal exit from an executable body. It starts after 1,024 occupied slots. The next pass waits until the program has filled as many slots as were live, 1,024 at least, and one for every two shared objects or 64 plain values that the last pass visited. A program that holds a large table is therefore not traced again for every thousand small closures. A pass also runs when memory use approaches the limit described below. Each suspended interpreter lends a root set to nested invocations, including its environment, active registers, pending assignments, reservations and observations. Native helpers also lend unfinished builders, cursor state, pending callbacks and memo writes. An iterative mark traverses the immutable graph, with a visited set for shared objects. Set members, dictionary keys and memo keys cannot contain handles after hash validation. Dropping, displaying, hashing and comparing a value also keep their pending work in a list, because a chain of parent links can be a million nodes deep. Each sweep reuses freed pool positions. Capacity can remain at the high-water mark.

Only saturated functions from the byte-identical library qualify for direct execution. This includes functions invoked through partials. The definition of `uncons` copies the rest of a Set or Dictionary on each step. The direct step takes the first item off the persistent collection instead. Membership queries use the set and dictionary indexes, preserving present nil values. Ordinary indexed edits copy affected persistent paths.

A saturated call to the original `assoc` directly followed by an assignment can edit the destination cell if it still contains the exact collection passed as the final argument. The VM checks bounds and hashability before writing. Any other reference to the same collection still triggers copy-on-write. An `update` keeps its input rooted throughout the callback and releases the argument slot before editing. For two concrete Lists, `vec_add` checks length and adds corresponding numbers in order without building intermediate pairs.

General concatenation and rotation use ordered pushes to avoid a tree merge failure in im-rc 15.1. This can make large right operands more expensive. Converting a List to a List reuses its immutable value. Text slices keep unit offsets and detach below one eighth of a backing string of at least 64 KiB. Builders for into, join, replace and concrete transforms remain private until completion. Sorting merges pairs in the specified comparison order. Reductions and searches use a local cursor, applying callbacks through the VM and advancing lazy sources only on demand.

## Nested calls

An application inside another one is a native call, and so is each lazy stage, composition and nested pattern. The VM counts active user functions and stops at 4,096. Everything else that nests goes through one function, `nested` in [vm.rs](src/vm.rs), which compares the address of a local variable with the end of the [stack](src/stack.rs) before it goes one level deeper. A reserve covers native work that nests by itself within fixed bounds, such as hashing a Set of Sets. The check is about the bytes that are left, so it holds for the larger frames of a build without optimization too. In WebAssembly the address belongs to the stack in linear memory. The browser keeps another one that a module cannot measure, so `nested` also counts there.

## Messages

The specification fixes [the words of a diagnostic](../../language/specification.md#115-messages). Dancer builds a message only when it raises an error. A failed `match` arm or `if let` returns a plain result, so it never builds one.

The code that fails describes the values at hand, such as the operands of `-`. A library function that the program called then replaces a `Type`, `Pattern`, `Domain`, `Empty` or `Regex` message with one about that call. The outermost function does so last. This stops at the first function of the program, so a failure inside a user callback keeps its own words. It covers native code and Santa definitions alike. For a `Type` error [message.rs](src/message.rs) compares the arguments with the embedded [signatures](../../stdlib/arguments.txt). A call consumes its arguments, so the VM packs their types into one machine word before each library call.

Names such as `list` and `first` are partial calls and compositions. After loading the library, the VM labels them with their public names. A sequence keeps the name of the function that made it, but the arguments of that call are gone once it returns.

An error leaves the program together with its sources. Only then does it look for a similar name or quote the offending token. The CLI and the browser build add the source line and a caret.

## Memory limit

The CLI installs a [counting allocator](src/memory.rs) that keeps a running total of allocated bytes. It never refuses a request, because Rust aborts the process when an allocation fails. The VM compares the total with a mark after each instruction that can build a value, at the start of each application and in each native loop that collects the items of a stream. Below the mark this costs one comparison.

At the mark the VM collects if any slot is occupied and memory has grown by an eighth of the limit since the last pass. It then moves the mark halfway to the limit, by an eighth at least. At the limit it always collects before it raises a `Resource` error at the current position, with the stack of the program. If that pass frees less than a thirty-second of the limit the program ends as well, so one just below the limit is not traced again and again.

A native operation can turn a small value into a huge one, because a repeated List stores its item only once. Repetition, joins, splits, concatenation, multiplication, shifts and similar operations estimate the size of their result and raise `Resource` beforehand if it would pass the limit by more than a quarter. Every other operation runs to completion, and the VM looks at the total afterwards. A single native operation can therefore pass the limit, for example when it compares two long packed Lists or finds the characters of a long String. A single pass over a packed List, such as `fold`, `max` or `includes?`, boxes one number at a time. The default limit is at most half of what the machine or container has, which leaves room for one more copy of everything. A limit set too close to what the machine has can still end in an abort.

## Sequences and packed storage

Lazy transforms, flat maps, zip, iterate, cycle, limit and skip use immutable continuations in [pipeline.rs](src/vm/pipeline.rs). Each pull advances its own copy of the cursor and constructs a new tail. Pulling twice from the same sequence runs the callback twice. Zip reads columns in source order and stops on the first exhausted input. Iterate emits its seed before calling its function. Cycle materializes its input once, then visits the same values by index. Pending tails, callbacks and partially constructed rows are roots while another callback runs. Eager operations such as min and max compare each result before requesting the next one. A sum over a finite integer range can use its endpoints and length directly. Integer-only lists can be summed in place. A mixed numeric list retains the source implementation’s Decimal seed and operation order.

Lists built from up to eight items can use a short contiguous buffer. Growing one promotes it to a persistent vector. Prepending up to 64 elements to a list of at least 64 shares its storage and pushes the prefix in reverse order.

Lists of bytes can switch to a persistent byte vector with a pool of 256 integers. Setting an element to another type transparently widens the representation. Long repetitions of any single item use one shared value and a sparse persistent overlay. Storing nil in a zero-filled list creates an explicit override. Overrides that restore an Integer, Boolean or nil default disappear. Other values remain explicit because equal sets and dictionaries can have different iteration orders. Overrides are keyed by position in the list that was first edited. A slice moves its window over them, so a queue can drop one element at a time, and forgets the overrides outside once they outnumber the visible elements four to one. The collector traces the shared item and the overlay. A large bounded integer range can materialize into packed storage without boxing each element.

Concatenating two repetitions of the same Integer, Boolean or nil keeps a sparse list and shifts the right operand’s overrides. Appending a large repeated or packed list can instead build a single packed numeric buffer, including slice offsets and overrides from both operands. The right operand must be at least 1,024 elements and at least half as long as the left, so small appends avoid repeatedly copying a growing prefix. Both shortcuts use the numeric loop’s limit of 67,108,864 elements. Values outside the packed representation keep the ordinary ordered append path.

## Range loops

Finite ranges of at least 64 terms passed to `each` or `fold` can lower a scalar callback and several indexed Lists or Dictionaries to a private register loop in [numeric.rs](src/vm/numeric.rs). Every call converts its tables again, so each may hold only as many entries per term as the loop can repay. The bound is 1,024 for a list that is packed or that the loop publishes in packed form, 64 for a boxed list passed as the seed of a fold, and four for a dictionary. A table that is only read has a lower bound and is read in place beyond it. After failed attempts the callback skips a growing number of calls, up to 63, unless a longer range arrives. The lowering requires simple bindings, supported arithmetic and branches, and canonical functions for lookups and edits. The optimizer hoists constants, removes redundant copies, patches branch destinations and fuses adjacent assignments and indexed edits. Each read, write or nested index lookup first checks the current lexical scope. Only instructions that refer to an outer binding bring it into the loop, so a local can shadow an unsupported capture such as a library function. References to the same outer binding share one register across scopes. A declaration that a jump can skip within the same scope keeps dynamic name lookup in the ordinary interpreter. It recognizes the effect-free index lookup in `iterate(|i| links[i], seed) |> get(n)` for a bounded number of steps.

A chain of edits is buffered so reads of the original collection still see its previous version. A copied binding carries a version guard. Checked 64-bit arithmetic, index bounds and collection versions guard the fast path. Integer division rounds toward negative infinity. A nonzero remainder has the sign of the divisor. On any failed guard the ordinary VM starts again from the original state. Speculative execution cannot perform I/O or invoke arbitrary user code.

On success, the VM publishes the new collections and scalar cells together. A List boxes observed pages on demand, with an overlay for exceptional integers outside its compact storage. Subsequent loops read unedited packed slices directly. Read-only captures retain their original storage when the loop finishes. A Dictionary retains insertion order, uses a persistent hash trie for subsequent edits and tracks removed keys in its packed base. Shared aliases keep their original snapshots. The embedded standard library and public integer semantics are unchanged.

For a loop with at most one iteration per four slots over an unedited packed List of at least 65,536 slots, the first write splits a flat visible range into independently owned blocks of 4,096 slots. Subsequent short loops fork the block directory and copy a block only on its first write. The published List has its own lazy cache of boxed values. A retained snapshot with a populated cache continues to see its old values. A non-aligned slice rebases its visible range when first edited. Longer loops and smaller tables keep the contiguous working buffer. Either strategy discards all speculative writes if a guard fails.

[Short edits](examples/short-edits.santa) retains a 4,194,304-element List across 96 loops. Each loop updates 4,096 entries, and the last expression checks the first and last edits, the first untouched entry and the original snapshot. Run `target/release/santa examples/short-edits.santa` on each release build. Expect `[3, 393218, 393216, 0, 393215]`.

For comparison, set `SANTA_DANCER_FAST=0` to disable direct library paths and callback quickening. `SANTA_DANCER_GC=off` keeps every allocated slot until its store drops. `SANTA_DANCER_GC=stress` collects at every safe point and disables callback quickening. `SANTA_DANCER_STATS=1` writes slot counts, library shortcuts and successful quickened calls to stderr and forces an additional sweep on normal return when collection is enabled. Peak counts allocated pool positions, including free ones. Live counts occupied positions in the last branch. These diagnostic modes are opt-in. For example, to compare both changes independently on one script, run

~~~sh
for fast in 0 1; do
  for gc in off on; do
    SANTA_DANCER_FAST=$fast SANTA_DANCER_GC=$gc SANTA_DANCER_STATS=1 \
      target/release/santa examples/collection-pilot.santa
  done
done
cargo test --release --locked --test memory --test indexed -- --nocapture
~~~

## Two hosts

Both the native CLI and the browser pass source through the same parser, compiler, [Runner](src/runner.rs) and register machine. Cargo embeds a single copy of [the standard library](../../stdlib/standard.santa) in each binary. Changes to that source trigger a rebuild.

The native host in [cli.rs](src/cli.rs) handles arguments and rendering. The [browser host](src/web.rs) collects Runner events in memory. The WebAssembly binary needs one host function, which receives output lines as they are produced. Santa file imports are resolved against the project’s virtual file map. A Worker can terminate it even when the program never yields control. Its 256 MiB linear memory limit includes an 8 MiB stack. The module applies the same check to programs at 192 MiB. Native host limits and system access differ from the browser.
