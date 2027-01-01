# Sleigh · Santa 2.0 in Lisp syntax

[Specification](specification.md) · [Grammar](grammar.ebnf) · [Kernel audit](kernel.md) · [Writing Sleigh](writing.md) · [Formatting Sleigh](formatting.md) · [Library](stdlib/standard.sleigh) · [Examples](examples/) · [Conformance](conformance/)

Sleigh uses Santa functions, collections, patterns and lazy sequences.
Write a call with the function first, wrap it in parentheses and use the
same standard library. The [compiler and interpreter](compiler/) are
written in Sleigh. They compile themselves to Santa using a checked-in seed.
Run `make check-sleigh-self` to verify that interpreting the editable
compiler produces exactly the same output as running its compiled version.

## Run a file

From the repository root on Linux, build one desktop implementation.
The repository command requires Python 3.10+ and uses Dancer by default.

```sh
make build IMPL=dancer
./santa -t dialects/sleigh/examples/aoc2022_day01.sleigh
./santa --impl dancer examples/fundamentals/squares.santa
./santa --impl interpreter -t dialects/sleigh/examples/aoc2022_day01.sleigh
```

Use `--impl` first or set `SANTA_IMPL`. Each desktop engine can run the
[project exporter](src/project.santa) itself. This includes the preview
compilers built with `make build IMPL=dasher` or `make build IMPL=blitzen`.
Select a different built Santa executable for translation by
setting `SLEIGH_HOST` to its path. The selected target still runs the output.
Use `SANTA_ENGINE_ROOT` for another checkout containing the built engines.
The default needs no extra installation. The launcher uses the
[engine registry](../../implementations/engines.json).

The repository [launcher](../../santa) recognizes a final `.sleigh` **file**
operand. Put it first on PATH with `export PATH="$PWD:$PATH"` to use
`santa solution.sleigh`. Individual desktop binaries continue to read
Santa syntax. The launcher forwards ordinary Santa, inline source, stdin,
fmt and check directly. Tooling for Sleigh formatting is separate future work.
Use the Interpreting Santa launcher for inline Sleigh.

For portable execution, the translator sees the program as data, then the
launcher writes a unique, mode-0600 Santa file next to the entry. This
requires a writable directory. The launcher stages translated dependencies
under a private sibling directory and cleans up both on completion or error.
The entry stays beside the original so Runner reads keep their base. Translation
errors refer to Sleigh. Engine errors and stacks refer to generated Santa.
Export explicitly to inspect those coordinates or avoid translating again.
`--emit-santa` emits one file to stdout, expands its macro imports and
writes `./lib/x.sleigh` references as `./lib/x.sleigh.santa`. When exporting
by hand, emit each runtime Sleigh dependency beside its original under
that name. The normal launcher handles the whole graph automatically.
The shared CLI path covers desktop runtimes. For firmware or a WebAssembly
host, first emit Santa and use the target's existing Santa interface.

## Run a self-contained script

Generate a single Santa file containing the interpreter and the source
library. Only this generation step needs Python and the checkout.

```sh
python3 dialects/sleigh/standalone.py > /tmp/sleigh.santa
./santa /tmp/sleigh.santa < dialects/sleigh/conformance/runtime.sleigh
```

Copy that file to another Linux machine with a Santa 2.0 engine. Run
`santa sleigh.santa < program.sleigh` to print the program's final value.
The file reads one script from standard input. It supports local macros
and boots all 72 definitions from `standard.sleigh`. Use the normal
launcher for project imports, puzzle sections and guest I/O.

## Share values and macros

```lisp
(import_macros "./syntax/flow.sleigh")

(let next (import "./lib/count.sleigh"))
[(next) (next) (twice 21)]
```

Here `next` is a closure returned by a module. `twice` expands before
runtime. A Sleigh module may itself import ordinary Santa. The reverse
direction keeps Santa's existing `.santa` restriction. A macro library
contains only leading macro imports and macro declarations.

Run the [complete example](examples/modules/main.sleigh) with
`./santa dialects/sleigh/examples/modules/main.sleigh`. The first two
numbers are `2` and `4` because both paths reach one counter. The example
also rebuilds a List of syntax objects and counts unevaluated arguments.

## Use the direct reader

The Interpreting Santa launcher runs the [Sleigh evaluator](compiler/sleigheval.sleigh)
on a built Santa host (Dancer by default). Both interpreters use the [shared Runner](../../shared/santa/runner.santa)
with the same flags and text output. Give it an explicit input for a puzzle.

```sh
./santa --impl interpreter --sleigh -e '(|> (..= 1 6) (map (* _ 2)) sum)'
./santa --impl interpreter --sleigh --stdlib -t dialects/sleigh/examples/aoc2022_day01.sleigh
./santa --impl interpreter --input /path/to/aoc2022_day01.input --runner dialects/sleigh/examples/aoc2022_day01.sleigh
```

The first command prints 42. All eleven examples include sample tests
that need no personal input. The direct reader can read only the supplied file
by basename. Other names return nil. Static module resolution is separate.
Only run trusted programs.

## Read a program

```lisp
; An infinite stream, consumed until five even terms have arrived
(let fibonacci
  (unfold [0 1]
    (fn [[a b]] [a [b (+ a b)]])))

(|> fibonacci
  (filter (== (% _ 2) 0))
  (take 5))
```

This gives `[0, 2, 8, 34, 144]`. Parentheses apply a function or introduce
a form. A bare name retrieves a value and `(f)` invokes it with zero
arguments. A List uses brackets. After `fn`, the outer brackets delimit
the parameters. The inner brackets above destructure one argument.
A semicolon begins a line comment. Use whitespace between forms. Commas
introduce template substitutions. Atoms use Santa names, numbers, strings,
booleans and nil.
An adjacent minus before a number denotes negation. See the
[grammar](grammar.ebnf) for every form.

| Sleigh | Reading |
| --- | --- |
| `(let x 1)`, `(let mut x 1)`, `(set! x 2)` | Bind, bind a writable cell, assign |
| `(do (let n 7) (* n n))` | Block with its own scope |
| `(fn [x ..more] [x more])` | Fixed and rest parameters |
| `(fn [(Function f) [x y]] (f x y))` | Typed and nested patterns |
| `(if test yes no)`, `(if-let [p value] yes no)` | Truth and presence, with optional alternative |
| `(match xs ([x ..tail] :when (> x 0) x) (_ nil))` | Match with an optional guard |
| `(return x)`, `(break x)` | Function return and dynamic break |
| `[x ..xs]`, `#[..xs]`, `(f ..xs)` | Spread an iterable |
| `#{[k v] name}`, `(@ d key)` | Computed key, shorthand field and subscript |
| `(let #{["id" n] ..other} d)` | Dictionary pattern with a renamed field |
| `(.. a)`, `(.. a b)`, `(..= a b)` | Open, exclusive and inclusive ranges |
| `(>> f g)`, `(infix x f y)` | Composition and Santa's backtick evaluation order |
| `(import "./math.santa")`, `(import "./math.sleigh")` | Link a module and evaluate on demand |
| `(import_macros "./flow.sleigh")` | Bring a library of macros into scope during expansion |
| `(input: expr)`, `(part_one: expr)`, `(part_two: expr)` | Deferred Runner sections |
| `(@slow test: (input: "a") (part_one: 1))` | A test has a block body, optionally marked slow |

Arithmetic, equality and ordering operators remain first-class binary
functions. In operator syntax, `+`, `*`, `&&`, `||`, `|>` and `>>` allow
left-associated chains. `??` takes two operands. Operators preserve
Santa's short circuiting, operand order and numeric rules. `(- 5)` is
negation. `(call - 5)` partially applies subtraction. Use `call` also to
invoke a binding named `fn`, `do`, `infix` or `call`.

```lisp
(let mut n 0)
(let tick (fn [] (set! n (+ n 1))))
(let later (+ _ (tick)))
(let now (call + _ (tick)))
[n (later 10) (now 10) n]
```

The result is `[1, 12, 11, 2]`. The operator expression delays its tick
until invocation. The ordinary call evaluates its supplied argument now.
Pattern wildcards bind nothing. Use `(* _ _)` for two parameters and
`(fn [x] (* x x))` for a square.

Use Santa 2.0 [§§4–12](../../language/specification.md) for the shared
semantics. Expansion adds no runtime value tag. A lone
expression in a function can supply its body directly. Use `do` for an
explicit block. Several function items imply a block. Each match arm
has its own body. A directly nested alternative conditional is an
else-if. Use `do` for an extra lexical scope.

## Write a macro

A function receives values. A macro receives syntax before evaluation.
Use a macro when the caller needs a new binding or control over which
expressions run. This one returns the first element when present, even
if that element is nil. The fallback runs only for an empty sequence.

```lisp
(macro first_or [xs fallback]
  `(if-let [[head _] (uncons ,xs)] head ,fallback))

(let head 42)
[(first_or [] head) (first_or [nil] 99) (first_or (.. 7) (/ 1 0))]
```

The result is `[42, nil, 7]`. The backtick starts a template. Each
comma inserts one caller expression. The local `head` belongs to the
template and `uncons` refers to the binding at the definition.

Use a plain quote for literal syntax and `,@` for a List of forms.
The transformer itself can use the standard library. Here `fold` runs
during expansion and builds short-circuiting code.

```lisp
(macro every_test [..tests]
  (fold 'true (fn [left right] `(&& ,left ,right)) tests))

(macro all_in [forms]
  `(every_test ,@(syntax_items forms)))

(all_in [true false (/ 1 0)])
```

This returns `false` without dividing by zero. Quotation is available
inside transformers. Expansion runs during reading, including `--ast`
and `--emit-santa`. Transformers have no guest I/O or imports, but can
consume time and memory. Only expand trusted programs.

Read the [expansion rules](specification.md#2-syntax-and-expansion)
and try the [three puzzle rewrites](examples/macros/).

```sh
./santa --impl interpreter --emit-santa dialects/sleigh/examples/macros/aoc2021_day02.sleigh
./santa --impl dancer -t dialects/sleigh/examples/macros/aoc2021_day02.sleigh
```

## Read the compiler and interpreter in Sleigh

[Follow a program through the compiler](compiler/) or run the
[inspection example](examples/compiler/inspect.sleigh). It reads a macro
and a call, shows the expanded tree, prints the generated Santa and
evaluates the program.

```sh
./santa --impl dancer dialects/sleigh/examples/compiler/inspect.sleigh
./santa --impl dancer dialects/sleigh/examples/compiler/evaluate.sleigh
```

The [second example](examples/compiler/evaluate.sleigh) runs the same
source with two different starting values. The resulting closures return
`[41, 1, 42, 2]`. Each keeps its own binding of `n` between calls.

### Grammar macros

Start with [stdlib/syntax.sleigh](stdlib/syntax.sleigh). The compiler uses
its `chain` and `field` macros for every program. They need no import.
For example, `(+ _ 2 3)` becomes `(+ (+ _ 2) 3)` before the reader turns
the hole into a parameter. Dictionary shorthand `#{score}` becomes
`#{["score" score]}` in both expressions and patterns.

Import the file explicitly to use its five **names**. This example assumes
a file in `dialects/sleigh/examples/`.

```lisp
(import_macros "../stdlib/syntax.sleigh")

(let score
  (fn [rows]
    (return_unless rows 0)
    (at rows 0 1)))

[(score []) (score [[1 42]])]
```

See [the kernel audit](kernel.md#what-now-runs-in-sleigh) for the
grammar bootstrap. After editing a compiler module or the syntax library,
run `make bootstrap-sleigh` and `make check-sleigh` from the repo root. The generated [source literal](src/sleighprelude.santa)
lets the compiler run from a bundle or virtual file map without reading
the caller's filesystem. The tests check it against the canonical file.

## Follow the implementation

1. [Forms](compiler/sleighforms.sleigh) scans the entire input and groups
   delimiters. The first four fields retain Santa token coordinates.
   The fifth field holds children. The file identity travels with each
   form through expansion. [Macro imports](compiler/sleighimports.sleigh) load
   libraries before the first runtime form.
   [Expansion](compiler/sleighmacros.sleigh) runs transformers through the Sleigh evaluator,
   [syntax objects](compiler/sleighsyntax.sleigh) preserve individual forms and
   [scopes](compiler/sleighscopes.sleigh) resolve identifiers without capture.
2. [Patterns](compiler/sleighpatterns.sleigh) checks bind and match contexts,
   including nested tags, rest positions, distinct keys and names.
3. [Reader](compiler/sleigh.sleigh) uses the [syntax library](stdlib/syntax.sleigh)
   to reduce chains and Dictionary shorthand, then builds Santa syntax trees.
   It shares placeholder lifting and function construction with Santa.
4. [Entry API](compiler/sleighapi.sleigh) uses the [project graph](compiler/sleighgraph.sleigh)
   to select a reader for each file. The [evaluator](compiler/sleigheval.sleigh)
   walks the tree in a [lexical environment](compiler/sleighenv.sleigh).
   It [prepares simple function bodies](compiler/sleighprepare.sleigh)
   once and caches module results for the lifetime of each run.
5. [Calls](compiler/sleighcalls.sleigh) fill holes, adapt native functions
   and handle memoization. The [matcher](compiler/sleighmatch.sleigh)
   remembers observed items across arms, including a yielded `nil`.
   [Control flow](compiler/sleighcontrol.sleigh) carries a tail call past
   the current function's return handler.
6. The default path uses Sleigh's [host-backed library](compiler/sleighlibrary.sleigh).
   With `--stdlib`,
   [standard.sleigh](stdlib/standard.sleigh) runs in a fresh frame containing
   only the eleven services and evaluator facilities. All 72 source
   definitions are ordinary guest code. The Runner initializes a new
   library environment per active test. Santa's canonical library remains
   [standard.santa](../../stdlib/standard.santa).

## Translate and compare

```sh
./santa --impl interpreter --translate examples/fundamentals/squares.santa > squares.sleigh
./santa squares.sleigh
./santa --impl interpreter --emit-santa squares.sleigh > exported.santa
implementations/dancer/target/release/santa dialects/sleigh/conformance/compare.santa < examples/fundamentals/squares.santa
```

Both printers operate before placeholder expansion. The structural
check parses each spelling again with normal expansion and compares
the original, translated and exported trees, ignoring section source
coordinates. It never evaluates the program. Comments and layout are
discarded. The [Santa exporter](compiler/sleighback.sleigh) uses explicit
parentheses to preserve grouping. Keep exported files beside their
inputs and dependencies. An exported file on a desktop engine uses
that engine's own runtime. Its speed measures that engine.

## Test

See the [conformance guide](conformance/) for the desktop matrix, reader,
bootstrap and round-trip profiles.
