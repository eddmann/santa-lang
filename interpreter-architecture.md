# Interpreting Santa · an interpreter in Santa

Start with `interpret_with` in [interpreter.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/interpreter.santa).
It takes an environment and a String. The call to `link` resolves imports and builds trees.
`evaluate` walks the entry tree in a fresh scope. Partial application supplies different
starting environments for the Core adapter and the interactive launcher.

```text
source → tokenize → token_cursor → parse_unit → tagged Lists
                                                  ↓
caller ← boundary ← evaluate ← frame ← initial bindings
```

## Reading order

For a first pass, try `./run --walk -e 'let x = 6; x * 7'`. The plain walker
makes guest calls follow the lambda arm of `evaluate`. The default path
also tries `prepare` on eligible bodies. See [the launcher guide](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/README.md)
for choosing a host and running the fixtures.

1. **Scanning.** Each token carries a word, start and end lines, and a
   column. An empty final word marks the end. The lexer tracks Unicode
   scalar positions separately from the grapheme clusters exposed by
   ordinary String indexing. The cursor owns lookahead and knows where
   lines break.
2. **Parsing.** `pattern_reader` shares the cursor with `parse_unit`. The
   latter groups a primary and its continuations according to `power`.
   Try `./run --ast -e '2 + 3 * 4'`. The multiplication becomes the right
   child of addition. The pattern reader rejects a repeated name or key, a
   misplaced rest and an unknown tag at the token itself. `lift` turns
   expression placeholders into parameters, leaving argument holes for the
   application machinery.
3. **Values and calls.** Nodes are ordinary Lists. `evaluate` matches the
   first element and binds its children. Simple arithmetic uses the
   operators table. For short-circuit expressions, the interpreter visits
   the right child only when required. `callable` merges incoming arguments
   with stored slots. The closures `hole`, `shape_key` and `uninitialized`
   have distinct identities even though all three return nil. This keeps a
   real nil argument distinct from a hole.
4. **Names.** A frame contains maps of names to cells. A cell has a reader,
   a writer and a writable flag. A fourth field identifies a root service.
   Closures share existing cells. Rebinding a name installs a new cell,
   so an earlier closure keeps its view. `reserve` walks a body backwards
   and records the nearest future declaration for each name. A captured
   fallback allows mutual recursion while an early call still fails.
   A match arm keeps the reservations of the Body around it, so a lambda
   in a guard also finds a later function.
5. **Matching.** `matcher` returns bindings on success and nil on an optional
   mismatch. Required contexts distinguish Type from Pattern. A lazy cursor
   remembers the prefix observed by earlier arms at the same structural
   path. A fresh match starts fresh observations.
6. **Control.** `boundary` and `returning_body` use function identities to
   separate ordinary values, returns and dynamic breaks. Calls in the last
   position of a body can use the host's tail-call support.

## From imports to shared values

[modules.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/modules.santa) asks [parser.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/frontend/parser.santa) to record
each import. Both Interpreting Santa and Sleigh use [linker.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/modules/linker.santa) to
construct the graph. Each interpreter installs its own module thunks.
The linker waits for the file's own syntax, literal and
section checks to finish before following any edge. It visits imports
in source order, completing the entire dependency before the next import.
Visiting a file twice on the current path is a cycle. A completed dependency is reused. Each import node holds a hidden
key, and each key becomes a thunk in the fresh library environment. The
thunk encloses its own module scope before the launcher adds guest I/O.
It caches a one-element List, so even a module returning nil runs once.
The same journal used by mutable bindings restores module results between
Runner branches.

[expand.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/syntax/expand.santa) determines which function owns a return
after filling in implicit lambdas. [evaluator.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/evaluator.santa)
passes tail position through final branches. When an explicit return
contains a tail call, [control.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/control.santa) carries the callee and
arguments through the delimiter and invokes it once the handler is gone.

## Guest diagnostics

[diagnostics.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/diagnostics.santa) associates operations with positions
and filenames during traced parsing. Guest lambdas report their binding
name when entered and balance that event when returning or propagating
a break. The [adapter](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/adapter.py) records the most recent caller site on
each entry, so a native arithmetic failure can still report guest frames.
The linker announces the entry first and then each file it compiles.
If a read returns nil, it also announces the resolved path. Only that event
allows the adapter to check for invalid UTF-8. Rejected imports never open a
file, and quoted names in diagnostics keep their source spelling. A
position in any other file carries that file's path from the entry's directory.
A Set member and a dictionary key get an outer position for the hash check
as well as the positions of the expression inside.

While tracing, [library.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/library.santa) records the site of each
fresh stream constructor. A pull carries this site separately from the
consumer position. If a library contract fails, the adapter uses the
innermost active producer in that frame. A user callback instead gets
its own site, with the consumer as its caller. A break closes the pull
before propagating. Functions that return existing values, such as `id`
and `first`, pass them through so their identities are unchanged.
Closures remember whether their lexical frame belongs to the source
library. When a lazy stream requests a callback, the callback adds a
guest frame and the intervening library functions stay hidden.

For text output, [main.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/main.santa) tags the whole message from a
guest `puts` before passing it to the host. The launcher reads these
events from the host's JSON Lines stream, keeping guest text separate
from diagnostic records and the final script value.

The [text launcher](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/launch.py) and adapter distinguish failed reads from
invalid UTF-8 using a byte check only on the failed local path.

## The optional call optimisation

`prepare` walks an eligible guest function body once, building Santa
closures over the argument vector and captured cells. A pattern adds the
values it binds to the end of the vector. Each invocation reads the
captured cells again. If lowering encounters an unsupported expression,
the whole body falls back to the ordinary evaluator. `--walk` bypasses
this optimisation. It still uses the host library. The separate `--stdlib`
mode changes which library the guest can see and runs all 72 definitions
over 11 public services.

## Branches and tests

[runner.santa](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/runner.santa) registers sections before evaluation. It
reports the earliest Section error in the file, before resolving imports.
It creates a fresh environment for each active test. Each expectation and
part branches from the same starting state. During `isolated`, a write to
a mutable cell or memo table records an undo closure. Playing that journal
backwards restores aliases even after repeated writes. Console events are
kept. Runner input defaults to a reader returning nil.

## Who runs whom?

In the browser, Dancer executes the interpreter in a disposable worker.
The guest program reaches it as a quoted String. In the final lab a second
copy of the interpreter is itself that String, with the user's program
quoted one layer deeper. [bundle.py](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/reference/interpreter/bundle.py) packages the fixed modules for this
String and the single-file adapter. Guest imports always use the Santa linker. The inner Core program has no I/O bindings.

The host supplies arithmetic, data structures, stream machinery and the
execution substrate throughout. Interpreting Santa supplies the language semantics
above them. Lean loads the [shared parser](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/shared/santa/frontend/parser.santa)
directly and evaluates the same trees independently.
The [specification](https://github.com/eddmann/santa-lang/blob/674990a8d859cba85b762871d14047da0bb84b50/language/specification.md) decides disagreements.
