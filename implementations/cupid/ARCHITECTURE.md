# Inside Cupid, the OCaml interpreter

The interpreter walks a parsed Santa program directly. It is a good place to
trace a language rule from its syntax to a value or error. General expression
evaluation pays for repeated tree traversal and dispatch. A few frequent
operations have guarded shortcuts that preserve the ordinary evaluation rules.

## From source to a value

For `1..=4 |> map(_ * 2) |> sum`, the parser identifies a range, a placeholder
function and two applications in a pipeline. Evaluation resolves `map` and
`sum` through the environment that loaded the [shared library](../../stdlib/standard.santa).
Summation consumes the mapped values in order, so evaluation can produce
`20` without building a List of doubled values. The CLI then renders that
Integer in the selected output format.

## Syntax and evaluation

[lexer.ml](lexer.ml) decodes and tokenizes UTF-8. [parser.ml](parser.ml)
handles the grammar, line breaks, pattern validation and placeholder regions.
It never backtracks. [syntax.ml](syntax.ml) records
positions and conservative sets of referenced names for closure capture.

[eval.ml](eval.ml) walks the syntax tree in lexical scopes. Each body
reserves locations for direct function declarations. Closure creation
distinguishes visible names from possible later declarations and keeps
only free names. Small functions whose arguments need no locations read
them directly from argument slots. Captures, possible shadowing and
destructuring retain ordinary binding semantics. Tail calls use a trampoline with explicit dynamic
break handlers and pending memo writes. The trampoline and the operators also
turn an exhausted OCaml stack or a refused allocation into `Resource`, located
at the call or operator that was running. The [memory limit](#memory-limit)
refuses allocations in the same way. Partials, compositions, operators,
memo wrappers and closures share the same supply rules. Library callbacks
with exactly the required arguments and no stored slots enter the trampoline
directly. Holes, partials and variadic extras still use the full supply pass.

## File imports

[parser.ml](parser.ml) records import sites using a binding name for each
normalized path that Santa source cannot spell. [runner.ml](runner.ml)
finishes parsing and validating the entire file before following its imports
in source order, depth first. An edge back to an active file signals a cycle. The resulting thunk
evaluates the module body in a child of the library scope. Caching its result
in the store keeps captured cells and module initialization in the same
Runner snapshot. A cached nil is a completed initialization. The body runs
in the context of the importing function, so an error during initialization
keeps that function's frame and its callers. Each position in an imported
source carries the path shown in diagnostics.

## Storage and library calls

[value.ml](value.ml) implements typed equality, exact numeric comparison,
ordered tables and display. [vector.ml](vector.ml) provides persistent
balanced list storage. A builder publishes ordinary blocks of 32 values.
A repeated singleton can instead occupy one constant leaf of any supported
length. Editing a constant or sealed numeric leaf splits off just the
affected block, then rebalances the path to the root. Other updates copy
one leaf and its path. Slices share interior subtrees, copy partial ordinary
leaves and keep bounded views of individual numeric pages. A short tail
can therefore release its discarded prefix.
[fast.ml](fast.ml) specializes calls to the exact
bundled library after a call has received all required arguments. A shortcut
must preserve parameter checks because it runs before destructuring.
When no shortcut applies, the interpreter binds the parameters and runs
the Santa body. The Core adapter disables the
`bundled` flag in source mode, even for the original bytes. This also prevents
the numeric loop optimizer from treating source bindings as native operations.
The separate `standard` flag retains the library's call-site attribution.
A stream keeps the constructor site for delayed contract failures. When
a callback fails in user code, the caller frame instead points to the
operation that requested the item.
User definitions and modified library sources always execute their own bodies. Concrete collections use
stored sizes and Set and Dictionary membership uses the existing key index.
The Santa definition of `uncons` rebuilds a Set or Dictionary on each step.
Its shortcut takes one item straight from storage and shares the rest.
List edits retain their original input across callbacks. Sort uses the
library's bottom-up merge order, including calls with the right item
first. Join and replace use buffers, and text traversal emits grapheme
spans without materializing a list of characters. Joining a String places
separators between those spans. The shared `chunk` definition converts a
Set to a List in insertion order before calling the List shortcut.
Numeric summation
tracks both Integer and Decimal totals and defers any Decimal failure
until validation finishes. A bounded Integer range has known endpoints
and no producer effects. Its sum, extrema and addition reductions use exact
Zarith arithmetic directly. An empty reduction still raises `Empty`.

For simple unary and binary callbacks, the terminal consumer builds scalar
evaluation thunks once per traversal. Only immutable scalar captures qualify.
An upstream producer can change mutable bindings between calls, so those
callbacks retain ordinary application. On a type, overflow or arithmetic
guard miss, the current item and subsequent items go through the interpreter.
Already consumed items and effects are never replayed.

## Numeric loops

[numeric.ml](numeric.ml) compiles eligible finite range `each` callbacks
and append-only self-tail calls into OCaml closures over scalar slots and
private indexed pages. The range path starts at an endpoint distance of
64. A captured Dictionary needs an entry-by-entry conversion, so a loop
shorter than the Dictionary reads it through its persistent index instead.
Private pages are limited in proportion to the loop's length, because
copying a page for a single scattered write costs more than an ordinary
edit. A loop beyond that budget returns to the evaluator. So does a range loop
that runs out of memory, since a page takes 4 or 8 KiB for a single entry and the
evaluator may need far less. The tail path
is tried once on entry rather than at every self call. It never converts a
Dictionary, and accepts an initial List of at most 32 elements, scalar
arguments and scalar exits. Calls must resolve to the original bundled
operations. A direct `iterate(|i| links[i], start) |> get(k)` can follow
exactly `k` indexed links in the loop, provided both functions resolve to
the bundled definitions and the step is a pure projection. Other nested
user calls, escaping collections and observable effects use the ordinary
evaluator. Any failed guard, including integer
overflow or unsupported keys, discards the speculative run before retrying
with general Santa values.

Pages hold 1,024 scalar slots. Missing dictionary keys, nil and both
booleans have separate internal codes outside the checked integer window.
The private representation accepts indices below 2^26. A repeated List
records a fill value and its original extent. Pages are allocated on first
write, and extending the List still leaves nil gaps. On 64-bit systems,
pages begin in unscanned 32-bit storage when the fill fits. The first
collision with a reserved code or integer outside that range widens only
the affected page to OCaml words. Larger values still trigger the ordinary
arbitrary-precision fallback.

A loop over a nonuniform List starts with a reference to its persistent
vector and an empty page index. The first read of a page borrows a slice,
and the first write copies that slice into private storage. A read-only
loop can therefore inspect a small window without decoding the rest of a
large List. Publication combines the modified pages with slices covering
untouched spans. A non-scalar discovered during a read or a copy discards
all speculative changes, including scalar assignments.

First insertions record dictionary order. The original persistent structures
are never modified, and chained edits read arguments from the original
binding before applying writes in order. At completion, a changed List becomes
immutable views over its individual pages and a changed Dictionary is rebuilt
in order. The cells change once every result exists.

## Sequences and patterns

[traversal.ml](traversal.ml) represents lazy input as replayable immutable
cursors. Specialized producers for common transformations advance on demand.
A terminal traversal threads a visitor through transformations, skipping,
flattening and limits. Each invocation gets fresh counters, and a limit
stops immediately after forwarding its last item. Partial observations
retain the cursor protocol. Zip still probes left-to-right because a
shorter input may end in the middle of a row.

A producer holds a String input as a byte offset into the original text.
Lookups and slices need grapheme offsets, except in text that has one byte
per grapheme. A per-domain cache keeps the offsets of the last eight indexed
Strings without extending the life of the Strings themselves.
[pattern.ml](pattern.ml) records probes
by structural path and saves a fixed prefix for each captured lazy tail.
Concrete List patterns use their existing vector as the cache, retaining
child views for any nested lazy subjects. The matcher returns the first subpattern that failed. Mandatory bindings
report `Type` for an explicit tag mismatch and `Pattern` for a failed
structural binding at that node. An `if let` or a `match` arm treats either
mismatch as an unsuccessful test. Errors from a producer still propagate.
[services.ml](services.ml) supplies the host primitives.

## Memory limit

OCaml aborts the process when a minor collection cannot get memory, and the
system may kill it before that. [memory.ml](memory.ml) therefore stops a
growing program earlier. Every function call counts a tick, as do the native
loops that build Lists, Sets, Dictionaries, numeric pages and regex state.
Every 256th tick reads how many words OCaml has ever put in its major heap.
That count is exact and cheap, and the heap cannot have grown by more. Only
when it has grown enough to reach the ceiling does Cupid run a minor
collection and measure the heap itself. Strings and Integers above 16 KiB
bypass the minor heap, so they are checked one by one. Code that needs a
large block at once asks for the room first.

The ceiling is seven eighths of the limit and includes garbage. A program
that gets there first has its heap collected and compacted. It continues if
its live values take at most five eighths. The gap of a quarter keeps full
collections rare when a program stays near the limit. Otherwise the check
raises `Out_of_memory`. It does so in interpreter code, never inside a
collection, and the nearest call or operator reports it as `Resource`.

Zarith stores Integers in the OCaml heap, so they count like other values.
GMP allocates its scratch space outside and aborts when it cannot. Cupid asks
for that space in advance when the operands are large. The CLI writes JSON in
pieces, because a copy of a long line could need more than was left.

## Messages

An error carries its finished text (§11.5), so nothing about messages runs
before one is raised. A failed `match` arm or `if let` raises a separate
exception with the pattern and value, and only a mandatory binding turns that
into words. The [parser](parser.ml) quotes the offending token as written.

A call from the program into the library records the public name and the
arguments. [value.ml](value.ml) compares them with the embedded
`stdlib/arguments.txt` when that call fails with `Type`. This covers native
code and Santa definitions alike. A partial such as `list` carries a label
with its public name and the number of arguments stored in it. A stream keeps
the name of its constructor, but no arguments once that call has returned.

[diagnostic.ml](diagnostic.ml) adds what needs the source text. It looks for a
similar name and marks the token in the line shown by the text format.

## Runner and host boundary

[runner.ml](runner.ml) validates sections and executes setup, independent
parts and tests in order. Each snapshot has an identity token. On the
first write to an inherited cell or memo table, the branch records its
old value and token for rollback. Branch-local state stays out of the
log, so the GC can reclaim dead locations and escaped closures keep
their state. Nested snapshots restore both fields on every exit.
The tokens themselves do not reference the undo logs.

Memoization stores canonical argument keys in a seeded hash table. A bucket
hit still requires comparison of the complete keys. The first cache write
in an isolated branch creates a fresh table with the inherited table as its
parent. Reads search from the current branch outwards, and rollback restores
the previous table pointer. A cached nil is a hit.
[cli.ml](cli.ml) emits batch results and flushes each JSON Lines
transition synchronously.

## Text

Unicode data is pinned to 15.1.0. The generated property and casing tables
are checked in with the [Unicode license](UNICODE-LICENSE.txt). To regenerate
them, run `python3 tools/unicode.py /path/to/15.1.0/ucd` from this directory.
[regex.ml](regex.ml) implements the ordered backtracking grammar with
scalar indexing, restoration of captures and explicit retry continuations.
