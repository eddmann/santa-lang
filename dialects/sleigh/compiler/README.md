# Sleigh in Sleigh

These twenty modules implement the compiler and interpreter. They use the same
`.sleigh` imports, patterns, macros, partial application and library
functions as puzzle solutions. To change either one, edit these
files. The corresponding Santa modules in [src](../src/) are generated.

## Try it

From the repository root with Dancer built, run the
[inspection example](../examples/compiler/inspect.sleigh).

```sh
./santa --impl dancer dialects/sleigh/examples/compiler/inspect.sleigh
./santa --impl interpreter dialects/sleigh/examples/compiler/inspect.sleigh
```

The example imports the editable compiler modules. Inside that program a
second reader processes this string as Sleigh.

```lisp
(macro twice [x] `(+ ,x ,x))
(twice 21)
```

The example reports two top-level forms. The declaration goes away during
expansion. The remaining expression has two literal operands.

```text
Forms 2
Expanded ["body", [["binary", "+", ["value", 21], ["value", 21]]]]
Santa ((21) + (21))
42
```

Try passing `(+ 10 11)` instead of `21`. The tree will contain two copies
of the addition. A macro that must evaluate an effectful argument once
can introduce a binding, as in [twice](../examples/modules/syntax/flow.sleigh).

## Run the interpreter inside a program

The [counter example](../examples/compiler/evaluate.sleigh) imports the
interpreter as an ordinary Sleigh module.

```lisp
(let #{connect} (import "../../compiler/sleighapi.sleigh"))
(let #{interpret} (connect nil))

(let counter
  "(let mut n start)
   (fn [] (set! n (+ n 1)))")

(let a (interpret #{["start" 40]} counter))
(let b (interpret #{["start" 0]} counter))
[(a) (b) (a) (b)]
```

Run it with either command.

```sh
./santa --impl dancer dialects/sleigh/examples/compiler/evaluate.sleigh
./santa --impl interpreter dialects/sleigh/examples/compiler/evaluate.sleigh
```

Both print `[41, 1, 42, 2]`. Dancer compiles the editable modules to Santa
before running them. The Interpreting Santa launcher interprets the modules using
the checked-in Sleigh interpreter. Each version then evaluates the string
twice. The caller supplies `start` as a binding. The guest declares a new
mutable `n` each time, and returns a function that still holds its cell.
The caller can invoke both functions directly.

## Follow a program

| Step | Source | What to look for |
|---|---|---|
| Read | [sleighforms.sleigh](sleighforms.sleigh) | `tokenize` tracks Unicode coordinates. `read_at` groups balanced forms, spreads and quote prefixes before they have runtime meaning. |
| Import macros | [sleighimports.sleigh](sleighimports.sleigh) | `declarations` visits libraries in order and records the names visible to each transformer. |
| Expand | [sleighmacros.sleigh](sleighmacros.sleigh) | `transformer` binds raw arguments. `expand_macros` recursively walks the resulting syntax before holes are lifted. The expander uses `return_unless` and `at` from the ordinary syntax library. |
| Quote | [sleighsyntax.sleigh](sleighsyntax.sleigh) | `compile_quotes` prepares a template and evaluates the active substitutions once in source order. |
| Resolve | [sleighscopes.sleigh](sleighscopes.sleigh) | `resolver` tracks introduced identifiers and captures mutable locations at definition sites. |
| Destructure | [sleighpatterns.sleigh](sleighpatterns.sleigh) | `patterns` checks binding groups, keys and rest positions, with extra tests in match mode. |
| Lower | [sleigh.sleigh](sleigh.sleigh) | `lower` translates forms to Santa syntax trees. The kernel can compile the two grammar macros without applying them to themselves. |
| Link | [sleighgraph.sleigh](sleighgraph.sleigh) | `project` chooses a reader for each dependency and uses the shared module graph. |
| Start | [sleighapi.sleigh](sleighapi.sleigh) | `connect nil` uses the host-backed library. `boot` takes library source and runs the definitions above the primitive bindings. Both supply an interpreter and Runner callbacks. |
| Bind | [sleighenv.sleigh](sleighenv.sleigh) | `reserve` scans a body backwards to find forward declarations. `frame` captures the current names and shares their cells with closures. |
| Match | [sleighmatch.sleigh](sleighmatch.sleigh) | Each structural path has one cursor per match. A failed guard can reuse values already pulled from a stream. |
| Call | [sleighcalls.sleigh](sleighcalls.sleigh) | `callable` handles saturation, holes and rest arguments. Mutable cells, module results and memo tables use one undo journal per Runner branch. |
| Transfer | [sleighcontrol.sleigh](sleighcontrol.sleigh) | `returning_body` catches a return, rethrows a guest break or invokes the next tail call outside the handler. |
| Bootstrap the library | [sleighlibrary.sleigh](sleighlibrary.sleigh) | `primitives` exposes the eleven services. `library` adds host implementations of the 72 source definitions. |
| Evaluate | [sleigheval.sleigh](sleigheval.sleigh) | Start at `walk`. Follow a call through argument collection, dispatch and `closure`. Only a body's final expression inherits tail position. |
| Prepare | [sleighprepare.sleigh](sleighprepare.sleigh) | Simple lambdas can read parameters by position. An unsupported node abandons preparation for the whole function, before any guest code runs. |
| Translate | [sleighprint.sleigh](sleighprint.sleigh) | `sleigh_source` prints ordinary Santa trees in Sleigh syntax before placeholder expansion. |
| Emit | [sleighback.sleigh](sleighback.sleigh) | `render` writes grouped Santa source and lets the caller choose how to represent module paths. |
| Export a project | [sleighproject.sleigh](sleighproject.sleigh) | `export_project` assigns one output identity per Sleigh module and preserves relative imports into Santa files. |
| Compile a module | [sleighcompile.sleigh](sleighcompile.sleigh) | `compile_module` lowers source and rewrites compiler imports to their generated names. Both build paths call this function. |

## What happens to a partial call?

```lisp
(let collect (fn [x y ..more] [x y more]))
(let pending (collect _ nil _))
(let finish (pending 42 _))
(finish 7 9)
```

The first call reserves two slots with a real `nil` between them. The
second fills the first slot and keeps the last one open. The final call
fills it with `7` and appends `9`. Only now does the matcher bind the
parameters. The result is `[42, nil, [7, 9]]`.

`memoize` and composition need the number of arguments still required.
They ask a closure for its shape using a function identity that guest
code cannot construct. The same convention lets the expander inspect a
syntax object without invoking a user function. See the
[runtime example](../conformance/runtime.sleigh) for the complete program.

## Rebuild from a checkout

A compiler written in its own language needs a way to run the first time.
The repository includes a **seed**, the compiler's generated Santa source.
A Santa engine can run that seed directly. Running a Sleigh program requires
no compiler build step.

To work on the compiler, build Dancer and Tinsel with `make build IMPL=dancer`.
The bootstrap commands also accept `SANTA=/path/to/santa` and
`TINSEL=/path/to/tinsel`. Run them from the repository root.

```sh
make bootstrap-sleigh
make check-sleigh-bootstrap
make check-sleigh-self
make check-sleigh
```

1. The checked-in seed compiles all twenty `.sleigh` sources. The small
   [stage driver](../compile.santa) supplies file access. The Sleigh
   compiler maps peer imports to their compiled names. A source import of `./sleighforms.sleigh`
   becomes `./sleighforms.santa`. Imports under `shared/santa/` keep their paths.
2. [bootstrap.py](../bootstrap.py) places those modules in a fresh directory
   with the host drivers, library files and shared Santa services. The
   original seed and the entire Interpreting Santa directory are absent. Each stage
   receives only the ten shared Santa files listed below.
3. This first build compiles the same sources again. Both emissions must
   match byte for byte before formatting. The formatted modules and embedded
   syntax library must also match. Tinsel checks the resulting module tree.
4. The rebuilt exporter compiles a macro fixture. The check compares its
   output with the seed's output. An [execution probe](../conformance/bootstrap.santa)
   runs the same mixed project twice per library mode in that isolated
   build. This checks macro expansion, module identity and fresh state.
   `make check-sleigh-bootstrap` also rejects
   drift in the checked-in files without writing them. `make bootstrap-sleigh`
   refreshes those files after verification succeeds.

5. `make check-sleigh-self` also [loads the editable compiler](../conformance/recompile.santa)
   through the rebuilt interpreter. That program returns its own
   `compile_module` function. The host calls it once for each source,
   including the interpreter and the compiler itself. Every byte must
   agree with the compiled path before formatting. This slower check
   runs as part of `make verify-sleigh`.

Commit changes to the editable source and the refreshed seed together.
A change to the compiler's own syntax must be readable by the current
seed. When introducing a new spelling, implement it using existing forms,
refresh the seed, then use the new spelling in the compiler.

## What self-hosting covers

The compiler and interpreter are Sleigh programs. The generated Santa
seed lets an existing Santa engine start them. The direct interpreter
runs macro bodies, imported modules, source-library definitions and user
code through the same tree walker. On the portable path only expansion
needs this walker. The target engine runs the exported Santa program.

### Where the shared code ends

Sleigh owns argument binding, pattern traversal, closures, control
transfers, memoization, library adapters and rollback of mutable state.
The [bootstrap](../bootstrap.py) copies ten [shared Santa modules](../../../shared/santa/)
into each clean stage. Neither stage needs Interpreting Santa. Both interpreters use
these modules through ordinary relative imports.

| Shared files | Purpose |
|---|---|
| `lexer`, `literals`, `cursor`, `parser` | String escapes, numeric conversion and the Santa reader for translation and mixed projects. |
| `bindings`, `operators`, `expand` | Type tests, bound names, operator functions and placeholder lifting. Sleigh decides how to probe a pattern and bind the result. |
| `diagnostics` | Shared source positions, error reports and call tracing. |
| `linker` | Path resolution, cycle detection and dependency ordering. Sleigh installs and caches each module. |
| `runner` | Section registration and puzzle execution. Sleigh supplies the evaluation and isolation callbacks. |

The eleven services are the starting environment **inside a source-mode
program**. The compiler and interpreter themselves run on an ordinary Santa
engine with the full standard library. Small Santa drivers handle file I/O.
Python stages files and compares the builds. Tinsel formats and checks
generated source. Santa 2.0 requires no new operation.

Rebuilding checks consistency. The [conformance suite](../conformance/)
separately tests program behaviour.
