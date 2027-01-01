# How Blitzen compiles Santa

## Front end and execution

[scan.rkt](collects/santa/private/scan.rkt) validates UTF-8, strips the initial
BOM and tracks Unicode scalar positions, including CRLF. The scanner keeps
the original spelling and whether trivia included a line break. The
[parser](collects/santa/private/parse.rkt) applies precedence and newline
rules with explicit delimiter state. It closes placeholder regions from
inside out. A whole argument hole survives, while an expression such as
`_ + 1` becomes a lambda over a fresh symbol. Syntax, pattern and literal
checks precede section registration.

[compile.rkt](collects/santa/private/compile.rkt) traverses literal imports
in source order after validating the file. It normalizes local paths,
rejects cycles and embeds each dependency as a procedure. Executing an import
initializes that procedure on demand in a scope over the common standard
environment. Its normal result, including nil, enters the current module cache.

The compiler lowers expressions to Racket forms. For example, `x ?? y`
produces a Racket `let` with a single evaluated left operand and an `if`
that evaluates the right operand only on nil. Calls lower to `invoke` with
a source position and tail flag. The generated code quotes Santa identifiers
as data. Small fixed parameter lists can instead use fresh lexical Racket
bindings when all parameters are simple and the compiler finds no shadowing
or assignment, including in nested closures. Patterns, rest parameters and
the special recursive binding of `memoize` retain the ordinary scope path.
Source names become interned symbols in immutable identity-keyed maps.
A generated placeholder keeps its fresh symbol, even when a function has too
many parameters for the direct path. On a miss, diagnostics use the original
spelling. No Santa token is read as Racket code.

For addition, subtraction, multiplication and ordering, generated forms
evaluate the operands once from left to right. Two exact Integers take a
direct Racket operation. Other pairs go through Santa’s promotion and error
rules. Equality uses the same structural comparison as the dynamic path.

The [module reader](collects/santa/lang/reader.rkt) returns a module with
the generated forms, linked sources and source names. The
[module expander](collects/santa/main.rkt) gives these forms their lexical
context and creates a `run` procedure and main submodule. Racket compiles the
result when loading the module or running `raco make`. External files are
registered as build dependencies. Loading the compiled module does not reopen
the original Santa imports. The CLI compiles the same forms using Racket's
`eval` in a namespace anchored in [expand.rkt](collects/santa/private/expand.rkt).

## Values, calls and storage

[values.rkt](collects/santa/private/values.rkt) uses Racket's exact integers,
finite flonums and persistent treelists. Repeating a singleton List uses
`make-treelist` to share identical subtrees at every level. Longer patterns
use doubling with `treelist-append`. The optimized `assoc` copies the path
to the updated leaf with `treelist-set`, or fills a gap with repeated nils
when extending a List. A Set or Dictionary has both an
immutable hash and a treelist of first-inserted keys. Its equality and hash
ignore that traversal list. Functions and lazy sequences use opaque structures
for identity. Strings can share a backing scalar string and suffix offset.
Slices hash and compare by contents. Indexed grapheme windows use a weak
cache keyed by backing string identity. ASCII without CR uses direct offsets.
Other strings share a vector of boundaries across suffixes. Display writes
into one output port so
deeply nested values do not repeatedly copy their inner spelling.

In [runtime.rkt](collects/santa/private/runtime.rkt), an executing scope
extends a persistent name map. Closures retain the map they captured, with
boxes for individual locations. Each body execution reserves its function
locations and builds a separate map of subsequent declarations at each
item. Ordinary declarations block forward search. Nested closures consult
the innermost candidate first, after checking visible bindings. Reserving a
location never installs the name in the visible scope.

Saturation checks capacity before invocation. A partial holds the original
target and its supplied slots. Saturated tail calls return a jump to a
Racket loop. Continuation marks track stack frames and callback blame.
Return and Break use separate continuation prompts. Only bodies containing
a Return need a function prompt. Adjacent
tail-position Break delimiters coalesce. Memo misses defer cache writes
until a normal completion, so a tail chain can finish without one control
frame per miss. The user stack retains caller sites across elided calls.
Library machinery preserves the public operation responsible for a failure
and the current request site for callbacks from a lazy step.

## Traversal and library

[patterns.rkt](collects/santa/private/patterns.rkt) distinguishes End from
a pair of item and continuation. A match shares observations by structural
path. A captured lazy rest keeps a persistent snapshot of already probed
items, the observed End if any and the saved continuation. Later failed
guards cannot extend that saved prefix.

The normal build expands [standard.santa](../../stdlib/standard.santa)
at Racket compilation time. [services.rkt](collects/santa/private/services.rkt)
installs the eleven operators and eleven services, runs all 72 declarations in
order and substitutes selected native operations at declaration time.
Literal `replace` uses non-overlapping string matches. An empty search string
inserts at grapheme boundaries, including both ends. Other substitutions
include `uncons`, `size`, `assoc`, `update`, bit operations and the
traversals in [collections.rkt](collects/santa/private/collections.rkt).
The latter walk concrete collections in order and build replayable streams
for lazy transformations. Callbacks use ordinary invocation, including
partial application. `sum` tracks a floating accumulator from the first
item in case of a late Decimal and delays the overflow check until after
validation. The `santa-core` adapter reads `SANTA_CONFORMANCE_LIBRARY` when set and compiles
that exact file with all substitutions disabled. The warm test server caches
the compiled override by file contents and still reads the file per invocation.
The [signature list](../../stdlib/arguments.txt) supplies diagnostic wording
after a Type failure. Each definition or replacement validates its inputs.

[unicode.rkt](collects/santa/private/unicode.rkt) uses pinned Unicode 15.1.0
properties for grapheme boundaries, default case conversion and the portable
regex classes. [regex.rkt](collects/santa/private/regex.rkt) parses the
specified subset into continuation-passing matchers. Each alternative keeps
its own immutable captures. Racket embeds the generated Unicode tables at build
time and tracks the data file as a dependency. The tables come from
[Unicode 15.1.0 UCD](https://www.unicode.org/Public/15.1.0/ucd/) under the
[Unicode licence](collects/santa/private/UNICODE-LICENSE.txt). Regenerate
from an unpacked UCD using `python3 tools/unicode.py PATH_TO_UCD >
collects/santa/private/unicode.rktd`.

## Runner and host

[run.rkt](collects/santa/private/run.rkt) registers deferred suites, executes
setup, and takes a logical snapshot after input. A branch journals the first
write to each reachable box. Rollback restores mutations and cache updates
while preserving the identity of pre-existing functions, streams and shared
cells. Console events remain external. Tests start fresh and evaluate each
expectation before its isolated solution. JSON Lines publishes each phase
and flushes console events as they happen. The launchers record the start
time before loading Racket. The CLI converts it to a monotonic origin once,
so timestamps include startup and do not move backward. The test relay
starts a new clock when it receives each request.

[read.rkt](collects/santa/private/read.rkt) loads local files and handles
the puzzle cache. Only a network request loads the HTTP and TLS modules
in [http.rkt](collects/santa/private/http.rkt). The CLI writes its bounded
set of JSON field types directly, sharing string escaping with Display. Only the
[test adapter](tests/transport.rkt) installs a replacement transport. The
CLI, Racket module reader and optional single-file Sleigh bridge never consult
the synthetic origin setting.
