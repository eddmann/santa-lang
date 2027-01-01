# Donner compiler and runtime

Donner compiles Santa 2.0 programs to Java 25 class files with
`java.lang.classfile`. ICU4J 75.1 supplies Unicode 15.1 character data,
case conversion and extended grapheme boundaries.

## Compilation

1. The host strictly decodes UTF-8 and removes one optional initial BOM.
   `Parser` scans the whole source, retaining offsets and the presence of
   preceding physical line breaks. Recursive descent builds the tree and
   validates patterns. During parsing each region collects its own placeholder
   parameters. These become ordinary lambdas, with explicit argument holes kept
   separate.
   `Modules` visits imports in source order, resolving paths against the
   importing file. A normalized path identifies a single body. An edge to a
   body still being parsed is a cycle. Each file has a distinct source offset
   range for diagnostics, including its own EOF. The program also keeps the
   path of each import relative to the entry, which its diagnostics report.
   `Sections` checks the puzzle sections of the entry before any import opens.
2. `Bytecode` emits one static JVM method for each module, the program, each deferred
   section and each function. JVM branches implement Boolean short circuiting,
   coalescing, conditional blocks, match arms and early returns. Simple
   functions read their immutable parameters directly from the argument
   vector and keep simple immutable block bindings in JVM locals. The compiler
   saves the outer name mapping while emitting a block. Initializers see the
   previous value of a shadowed name. Closures, mutable bindings and pattern
   environments take the general scope path. `Layout` folds constant collections
   and divides a body that would not fit in one method. Common arithmetic operators link to small, statically selected
   intrinsics. Dynamic overloads and higher-order calls use the runtime.
3. `Program` links each class with `MethodHandles.Lookup.defineHiddenClass`.
   One class is enough unless a program has tens of thousands of functions.
   The generated methods take a `Context` and an argument array. A program
   owns the linked handles, a table of literals and binding descriptors, and
   the section index. Parsing and expression trees are unnecessary at run
   time. Unreferenced programs and their hidden classes can be collected.

`Program.classFiles()` returns the generated classes for JVM inspection.
`Program.writeTo` stores both those classes and their supporting data in a
versioned binary image. `Program.readFrom` accepts trusted compiler output
only. **Loading an image executes arbitrary JVM code** with the application's
permissions. An image is specific to a compatible compiler runtime.

Packaging copies the runtime JAR to a temporary file, then uses the JDK ZIP
filesystem to add the original source and compiled image. That preserves
compressed entries such as ICU data without recompressing every dependency.
The completed JAR is moved to the requested path. Loading the binary image
uses a buffered stream.

## Large bodies

A JVM method holds fewer than 65,536 bytes, which a pasted table or a long
script can exceed. A list, set or dictionary of literals becomes one entry in
the table of constants and costs a single load, whatever its size. For other
code `Layout` estimates the bytes of every expression before emission. Beyond
16,000 it halves runs of items, arguments, match arms or statements until each
part fits, and moves large operands out of a long operator chain. HotSpot also
declines to compile methods of more than 8,000 bytes, so smaller parts can run
faster than one large method.

Each part is a method of its own that receives the same `Context`, so bindings,
forward declarations and the current source position need no copying. Its
single argument carries the partial collection or the probe of a match. An
explicit `return` leaves a part in a wrapper that its callers pass on until the
function itself returns. A divided function keeps its variables in the general
scope instead of JVM locals. `-Ddonner.segment=N` replaces the 16,000 to test
the division on small programs.

## Calls, scopes and errors

A `Scope` is an immutable chain of name bindings. Each points to a location.
Function creation retains the current head, so later shadows leave previous
closures intact. A body has a separate table of direct declarations, with
reserved locations for eligible forward references. Unresolved reads walk
the captured creation sites from the inside out. An ordinary declaration
blocks the search, and reading a reserved location before initialization
fails. Self-reference gets its own binding at definition time.

An exact tail call to a simple immutable function’s unshadowed self binding
can jump back to the method entry. Donner first loads parameters into JVM
locals. It evaluates every new argument left to right, then stores the results
in reverse stack order before taking the back edge. This avoids a new argument
array per iteration. Calls with memoization, parameter
patterns, spreads, holes or an explicit return use the general dispatch loop.

`Fn.apply` implements saturation, hole filling, tail calls, memoization and
dynamic break handlers in a loop. Tail calls return a dispatch request to
that loop. A memo cache miss records pending writes on the heap. Break
discards the writes made pending inside its handler. Non-tail calls use JVM
frames. On failure the runtime reconstructs Santa frames from the active
calls. The dispatch loop also translates a JVM stack overflow, heap exhaustion
or unrepresentable integer into `Resource` at the call that met it, and keeps
the innermost 4,096 frames. The JVM initializes a class on first use, and a class
whose initializer fails is lost for the rest of the process. `Program` therefore
reports one failure while it loads the standard library, and `--persistent` runs
one failing program before its first request. Generated code tracks UTF-16 offsets, converted by the host to
one-based scalar locations. Library calls retain the responsible user site,
including calls made later during a pull.

The words of a diagnostic come from `Messages`, which runs only when one is
reported. An operator, subscript, spread or pattern of the program describes
its own operands as it fails. A failure inside the library keeps just its code.
A call from the program into a library function puts a label for its public name
in the upper half of the call site. The site passes through callbacks and lazy
streams, so a failure in any of them, native or Santa, names the function that
the program called. The dispatch loop attaches the arguments if that call is
still active, and `Messages` compares them with the bundled `arguments.txt`.
A definition such as `list`, a partial application, records how many arguments
it stores itself. The host's `Diagnostic` adds what needs the source text: the
marked line and a similar name for an unknown one.

A `Session` owns mutable writes, memo tables and module values. The first
use of an import invokes its compiled method in the standard environment
and caches the returned value, including nil. A fork copies the tables and
shares immutable values and binding locations. Closures and streams resolve
writes in the active session, so separate branches can share their identities
and still mutate independently. Forking with a different lexical environment
also supports test helpers whose names are hidden from solution code.
Run a given session sequentially. Independent sessions may share a program.

For eager transformations, folds, searches and iteration, `Fn.Callback` can
reuse one argument vector and calling context per traversal for an exact
compiled closure. Each invocation restores the original lexical environment
and call site. Captured bindings and declarations retain their own lifetimes.
Lazy transformations create this state inside the iterator. Public pulls
remain independent. Partial, memoized, native and variadic calls still go
through `Fn.apply`. A tail request always uses the dispatch loop.

## Guarded range loops

`RangeEmitter` recognizes a pipe into `each` with one ordinary lambda parameter
and a restricted body of integer expressions, comparisons, branches, local
bindings, scalar assignments and indexed List edits. It also accepts a
successor traversal written as `iterate(|k| table[k], seed) |> get(n)` with
a small constant count. Unsupported syntax, and a body that could exceed one
JVM method, retain ordinary callback calls.

For a candidate, the compiler emits an extra method with primitive JVM
locals, checked arithmetic, branches and a backwards jump. The caller
evaluates the input once. `Context.runRange` checks for a finite Range of at
least 64 iterations, a signed 32-bit trip count and representable endpoints.
`PackedLoop` checks the identities of the resolved library functions and
validates each captured value and assignment target. Both directions and
inclusive ends use the same counted loop.

Each invocation has private pages for every captured List binding. Aliases
and snapshots see the previous immutable roots. A page is unpacked only on
first access. Nil and small Integers use 32-bit slots, with widening to a
64-bit page when necessary. Long.MIN_VALUE is the internal nil marker.
A collision, overflow, invalid index or unsupported type abandons the private
state. Only the successful loop publishes scalar and List writes. The ordinary
body runs on a miss, including when a shadowed function could have effects.
The restricted body cannot run host calls or arbitrary user functions before
that decision. The source-library path always takes the ordinary body.

## Collections and demand

Lists use balanced trees with compact array leaves. Dictionaries combine an
ordered persistent vector of entries with a persistent hash index. Sets
reuse dictionary storage. Updates preserve previous roots, first key
representatives and traversal order. A removal clears one row and copies
only the path to it. Once cleared rows outnumber entries, the storage is
rebuilt. `-` and `filter` remove items one by one if that touches fewer than
building the result anew. Santa integers use `BigInteger` at
ordinary call boundaries. Mixed numeric comparisons use the exact mathematical
value of binary64 operands.

In addition to ordinary object arrays, the tree supports immutable numeric
leaves of up to 512 elements. Large finite integer ranges can build those
directly. Repeated scalar runs share subtrees. The loop commit transfers
modified pages into new leaves and shares untouched spans. A later edit
can widen one leaf back to ordinary objects. Indexing, slicing, equality and
hashing operate across both representations. Internal List builders batch
append operations in private chunks before joining the persistent tree.

Using a List as a key validates its contents and caches a nonzero hash on
each immutable subtree. Combining child hashes uses the same polynomial as
hashing the flat sequence, independent of where the leaves split. A Set adds
the scrambled hashes of its members, since a plain sum would give every Set of
the same size and total one bucket. It caches the result too. A zero
hash is recomputed. Matching hashes still require structural equality.
Calling Java hashCode alone never marks a value as a valid Santa key.

List literals without spreads transfer a new private array to the vector
builder. For small lists that array becomes the leaf. Caller-supplied Java
arrays are still copied. Append copies the rightmost leaf and its ancestors.
Plain vector destructuring reads slots directly, padding missing values
with nil. Conditional matching and lazy destructuring retain their probes.

A lazy value produces a single pair of item and continuation on demand, or
nil at End. Traversing the original starts a new sequence of pulls. Match
arms share a tree of `Patterns.Probe` objects indexed by structural path.
A tail bound by an arm fixes the observed prefix length and the continuation
at that instant. Later probes cannot change what the tail will replay.

For internal loops, ranges and map/filter transformations can supply fresh
iterators. A transformation holds at most one pending output per traversal.
A missing pending value is Java null, distinct from the Santa nil singleton.
The public uncons path still returns ordinary reusable continuations.

`Regex` parses the Santa pattern language and searches scalar positions,
tracking captures and backtracking choices independently of JVM regex syntax.

## Standard library

`LibraryCompiler` compiles the distributed `standard.santa` at build time.
The first session links and runs its image over the public service bindings
and operators. Subsequent sessions share the resulting immutable definitions.
The default mode replaces selected definitions with `Fast` implementations
during installation. These specializations still use ordinary function
application for callbacks and preserve lazy demand.

* `-Ddonner.source=true` uses the bundled library without native replacements.
* `-Ddonner.library=PATH` recompiles the specified Santa file from source
  without replacements. This setting takes precedence over the bundled image.

Both switches are read during initialization of the standard environment.

## Repeated text indexing

String indexing and slicing use ICU's extended grapheme boundaries. A single
lookup can walk from either end. When the same String instance is requested
again in a session, Donner can build a table mapping grapheme offsets to
UTF-16 positions. Plain ASCII without a carriage return needs no table
because each code unit is one grapheme. CRLF, combining sequences and emoji
follow ICU. A size query counts boundaries without allocating substrings.

A session keeps the four latest indexes and four candidates, so a loop can
compare or merge several texts. Only strings
of 32 through 1,048,576 UTF-16 units are eligible, bounding each offset
array at 1,048,577 integers. Without an index, a read near either end of plain
ASCII checks the characters up to it instead of starting ICU. A fork starts with no text cache. Eviction
and reuse affect only execution cost. Signed and open slice bounds follow
the same normalization and clipping rules as Lists.

## Limits

Storage is subject to JVM heap and array limits. Strings and lists have
signed 32-bit lengths, and sets and dictionaries support at most 2^30
entries. Integers have the magnitude limit of Java's `BigInteger`.
Non-tail nesting, parsing and recursive structural operations are subject to
the JVM stack limit. Exhausting any of these is a `Resource` error. Near a full
heap the serial collector frees a little less each time and can spend minutes
before it gives up. A program that appends to a List without end took two
minutes of CPU time with the launcher's 1200 MiB, and five seconds with 64 MiB. Large bodies
are divided as described above, but names have at most 65,535 UTF-8 bytes. A
violated class file limit is reported at the function that contains it.
Unbounded traversals can require external cancellation.
