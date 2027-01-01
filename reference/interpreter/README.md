# Interpreting Santa · Santa in Santa

A reference interpreter for [Santa 2.0](../../language/specification.md),
written in Santa. It can interpret **its own source**, load the repository's
[standard library](../../stdlib/standard.santa) as guest code, and run puzzle
sections and tests. Start with the [entry points](interpreter.santa) and
[Runner](../../shared/santa/runner.santa). Both import ordinary Santa files. Bash and Python
launch the demo. Python also connects it to the shared conformance suite
and packages the modules into a String for self-interpretation.

For a guided tour, read [how Interpreting Santa works](ARCHITECTURE.md) or run
`make serve` from the repository root and follow the 15 lessons in
[Building Santa in Santa](http://localhost:3000/inside/interpreter/).
The browser runs your edits with Dancer. Module edits follow you through the course in the same browser tab.

From the repository root on Linux, `make build IMPL=dancer` builds a host.
Try `./santa --impl interpreter --walk examples/fundamentals/double.santa` for
a plain tree walk. Use `make check-interpreter` for examples and regressions,
or `make verify-interpreter` for those checks plus both Core runs and Runner.

## Sleigh

[Read Santa as Lisp](../../dialects/sleigh/) with the Sleigh
interpreter. Its [evaluator](../../dialects/sleigh/compiler/sleigheval.sleigh)
is written in Sleigh, including the call protocol, pattern matching and
control flow. Both interpreters import the [same Santa modules](../../shared/santa/)
for syntax, the Santa reader, module discovery, diagnostics and the Runner. The launcher also supports two-way translation
and a source bootstrap of the standard library.

```sh
./run --sleigh -e '(|> (.. 1) (take 3) sum)'
./run --sleigh --stdlib -t ../../dialects/sleigh/examples/aoc2022_day01.sleigh
```

## Try it

Use Bash and Python 3.10+ on Linux with a built Santa CLI. From the
repository root, add a host to this shell's path and enter this directory.

```sh
export PATH="$PWD/implementations/dancer/target/release:$PATH"
# Or use export PATH="$PWD/implementations/cupid:$PATH"
cd reference/interpreter
./run -e 'let twice = |n| n * 2; twice(21)'
./run parcels.santa
printf '2 + 3 * 4\n' | ./run --ast
```

The first program gives `42`. [parcels.santa](parcels.santa) weighs nested
orders recursively, filters them, then numbers the survivors with a closure.
It gives `["BOX-1 / 24g", "BOX-2 / 42g"]`. The last command prints the tree.
Look for the multiplication inside the right operand of addition.

### Three paths to 220

Each command sums the first five even squares from an open range.

```sh
./run ../../examples/fundamentals/squares.santa
./run --self ../../examples/fundamentals/squares.santa
./run --stdlib ../../examples/fundamentals/squares.santa
```

| Mode | What executes |
| --- | --- |
| Default | The interpreter parses the program and evaluates it with the public library and `puts`. |
| `--self` | The outer interpreter parses and runs a single-file copy of the interpreter modules, followed by a call to the inner `interpret_core` with the program as a String binding. That inner interpreter scans, parses and evaluates the string. |
| `--stdlib` | The guest environment starts with the 11 public services. The interpreter evaluates all 72 definitions in `standard.santa` before entering a fresh program scope. Guest `map`, `filter`, `take` and `sum` now execute their Santa source. |
| `--walk` | Evaluate guest bodies directly with `evaluate`, skipping the optional call optimisation. Use this to follow the code in the early lessons. |
| `--ast` | Stop after parsing and placeholder expansion. Nodes are ordinary tagged lists. |

For a single-file demonstration, paste the output of `python3 bundle.py`
into a Santa editor and append this expression.

```santa
interpret("1.. |> filter(_ % 2 == 0) |> map(|n| n * n) |> take(5) |> sum")
```

### Run puzzle sections

[sections.santa](sections.santa) calls a memoized function that increments
a counter. The input primes its cache. Each part sees the same starting
counter and cache, so the second part begins with one call even after the
first part has made another.

```sh
./run --runner sections.santa
./run -t sections.santa
./run -t -s sections.santa
```

The solution prints `part_one [8, 8, 12, 2]` and `part_two [1, 12, 2]`.
The first test command skips the slow fixture. Adding `-s` runs both.
A completed mismatch exits with status 3. A language error exits with 2.

The Runner registers and validates sections before evaluation. Each active
test starts from a fresh program, skips the real input and runs only
asserted parts. Each expectation and solution runs in its own branch.
The interpreter records changes to shared cells and memo tables, then
undoes them in reverse order. Pre-existing closures and streams keep
their identities. Console events persist across branches.

## How it works

| Module | Follow the program |
| --- | --- |
| [lexer](../../shared/santa/syntax/lexer.santa), [literals](../../shared/santa/syntax/literals.santa) | Scan strings, comments, names and operators. Count source columns in Unicode scalars. Round decimal fractions using integer arithmetic and binary64 scale factors. |
| [cursor](../../shared/santa/frontend/cursor.santa), [bindings](../../shared/santa/syntax/bindings.santa), [parser](../../shared/santa/frontend/parser.santa), [expand](../../shared/santa/syntax/expand.santa) | Use binding powers for expressions and recursive descent for bodies and patterns. Check each pattern token as it is read and expand free placeholders into lambdas. |
| [linker](../../shared/santa/modules/linker.santa), [modules](modules.santa) | Resolve dependencies before the first evaluation. Save module values in cells that participate in Runner rollback. |
| [patterns](patterns.santa) | Return a dictionary of bindings on success or `nil` on mismatch. Within a match, retain pulls and End by structural path. A captured tail keeps its own snapshot of the observed prefix. |
| [calls](calls.santa) | Track minimum and maximum arity, fill holes in order and defer validation until saturation. Guest functions can move through host collections and callbacks. |
| [environment](environment.santa) | Capture persistent maps of cells. Keep visible bindings separate from later function reservations. Shadowing installs a new cell. Assignment changes an existing one. |
| [evaluator](evaluator.santa), [optimise](optimise.santa) | Walk the tree. For simple expression bodies, build Santa closures once so recursive invocations can reuse the work. Fall back to the tree walker for other bodies. |
| [control](control.santa) | Distinguish normal values, explicit returns and dynamic breaks with private identities. A guest break passes through an ordinary function containing an early return. |

The host provides the value representation, operators, collections,
stream machinery and the library dependencies of the interpreter itself
in every mode. The primitive dictionary in `--stdlib` limits **guest name
lookup**. Guest source is data throughout. The launcher passes only the
fixed driver and interpreter to the host parser.

## Test and inspect

```sh
./test
santa fmt --check .
santa check .
```

[test](test) runs the 47 checks in [regression.santa](regression.santa)
in both library modes, compares eleven public fundamentals and algorithms
against the host, and exercises failures, nested interpretation, Runner
snapshots, exit codes and source tracing. [Host tests](test_diagnostics.py)
use real files to distinguish malformed UTF-8 from unreadable imports and
check caller sites across file boundaries. The expected result of
`./run regression.santa` is an empty list of failures.

[adapter.py](adapter.py) exposes the Core and Runner protocols. Use
[verify.py](verify.py) with Python 3.10+ to run fixtures and save reports
outside this directory. Remove `--match` for the full corresponding group.

```sh
python3 adapter.py -o json parcels.santa
python3 adapter.py --runner -t -o json sections.santa
python3 verify.py core --match '^calls[.]' --report /tmp/santa-core.json
python3 verify.py source --match '^sequence[.]' --report /tmp/santa-source.json
python3 verify.py runner --match '^fixture[.]' --report /tmp/santa-runner.json
```

Core includes the section-rejection cases. Source mode parses the trusted
standard library once and initializes those definitions anew for every
case. Runner selects the Runner-specific fixtures. The shared comparator
checks each result. A timeout is inconclusive and fails the run. Reports
identify the Git revision when available and include digests of the host
executable, library, interpreter bundle, driver and fixture export.

Interpreting Santa raises Syntax, Section, Import, Name, Immutable and Control errors
itself, along with a Decimal literal out of range. These use the
[shared words](../../language/specification.md#115-messages), and the comparator
checks them. Interpreting Santa suggests no similar name. The message of any other error
belongs to the host, or says briefly what a call or a pattern did not accept.
No message of these is compared.

Values, error codes and all specified error positions must match. The
verifier uses the shared comparator directly. It makes no case-specific
exceptions for source locations.

### Embedding and diagnostics

Create an entry file next to [main.santa](main.santa). Import the services
you need, just as you would in any Santa program.

```santa
let #{interpret_core} = import "./interpreter.santa"
interpret_core("1..=6 |> map(_ * 2) |> sum")
```

Use `interpret_source(standard, program)` for the source library. To resolve
guest imports, call `use_files(entry, reader)` with an entry filename and a
function from normalized paths to source Strings or nil. The guest never
receives the reader. The launcher supplies this for file inputs in ordinary,
walk, source, self and Runner modes.
Import `runner_api` from the interpreter and `run_sections` from the Runner to call
`run_sections(runner_api, program, testing, include_slow)` and receive a
Santa dictionary. `runner_json` serializes that record.

The text launcher uses the host’s JSON Lines output. A guest `puts` message
travels as a tagged console event, separately from diagnostic records.
Printing diagnostic-looking text never changes which error the launcher
reports. Standard output retains messages printed before a failure.

The JSON adapter records guest positions and call events by default.
For example, `python3 adapter.py -o json program.santa` lists the guest
frames innermost first. A position in an imported file has a `file` field,
relative to the directory of `program.santa`. The text launcher names that
file too for an error found before evaluation.
A host primitive can fail terminally, so the interpreter sends the guest
site before dispatch. Pass `--no-trace` to skip this work. The bulk fixture
runner enables tracing for fixtures that assert an exact origin, frame
sequence or caller site. Other cases retain the fast path, including
deep recursion. Embeddings can still install `set_trace` for
positions alone and `set_diagnostics` for explicit interpreter failures.
The latter callback receives the error kind, detail, line and column.

Santa's `read` returns nil for both malformed bytes and an unavailable
file. For filesystem imports the text launcher and JSON adapter check the
failed file's bytes to report `Syntax` at the first invalid sequence or
`Import` at the importing site. A virtual source dictionary never falls
back to disk. Keep source files unchanged during an invocation.

## Scope and limits

- Use trusted inputs. There is no resource sandbox. [run](run) uses
  `SANTA` or `santa` on PATH, `/dev/stdin` for program text and
  `/dev/fd/3` through `/dev/fd/5` for mode, entry and self source. The host must support
  those paths and inherits the caller's privileges.
- Core has no guest I/O bindings. The default script demo adds `puts`.
  Runner records `puts` events and denies all `read` requests by returning
  `nil` unless the embedding supplies a reader. The launcher and adapter
  cover scripts and Runner use. They do not implement the full production
  CLI, network transport or streaming JSON protocol. Runner timing
  fields are zero.
- The adapter's trace adds a call boundary per guest frame. Use
  `--no-trace` for deep recursion or large workloads. Host primitive
  failures then fall back to a top-level frame at line 1, column 1.
  A malformed `unfold` step points to the `unfold` call. Other delayed
  library errors can still point to a consumer. A file with several syntax
  errors can report a later one first.
- Ordinary tail recursion can reuse the host's tail-call support. Very
  deep calls with pending explicit-return handlers or memo writes can
  consume extra stack or memory. The parser uses local lookahead for
  minus calls. Some combinations of nested lambdas, commas and line
  breaks can differ from the specification. Passing fixtures alone does
  not establish behavior for every program.
