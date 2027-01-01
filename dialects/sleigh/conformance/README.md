# Sleigh conformance

Run commands from the repository root after building Dancer. Set `SANTA`
to the absolute path of a different compatible Interpreting Santa host if needed. For the
bootstrap and full verification targets, use the Tinsel built by
`make build IMPL=dancer` or set `TINSEL` to an existing binary.

| Command | Evidence |
|---|---|
| `make check-sleigh-bootstrap` | Build the [compiler](../compiler/) twice, compare raw and formatted modules, execute the isolated [interpreter probe](bootstrap.santa) and verify the checked-in seed. Requires Tinsel. |
| `make check-sleigh-self` | Run the bootstrap checks, then [interpret the editable compiler](recompile.santa) to rebuild every module in isolation. Compare the raw output of both paths. |
| `make check-sleigh` | Exercise the editable compiler modules directly. Reader rejection, patterns, effect order, diagnostic sites, scope, translation, imports and the source library. Runs the eight ordinary examples and three macro rewrites with their sample tests on the bootstrapped library. |
| `make verify-sleigh` | The above, structural round trips, adapted Core and Runner profiles, then the entire original Core suite with the Sleigh library. JSON reports go under `build/reference`. |
| `make check-sleigh-engines IMPL=prancer` | Use Prancer itself to translate and execute Sleigh. Replace prancer with a registry key, including `dasher` or `blitzen`. Use `IMPL=standard` for seven engines or `IMPL=all` for all nine. |
| `make conformance IMPL=prancer` | Original Santa CLI profile including host and transport behaviour. |

[Native cases](test_sleigh.py) supply Sleigh text and expected answers or
precise error sites. They cover quotation depth, splicing, transformer
isolation, capture, definition-site helpers, placeholder timing, expansion
limits, checked syntax construction, diagnostic locations and rejected syntax.
[The arity check](arity.santa) reads the installed bindings from both
library modes. Their names and minimum and maximum argument counts must
agree with [the catalogue](../../../stdlib/catalog.json). The initial
environment must contain exactly its eleven services.
[Runtime cases](runtime.sleigh) exercise partial calls with rest parameters,
memoized nil, lazy retries, short suffixes and control transfers.
[Kernel witnesses](kernel.sleigh) import the [standard macros](../stdlib/syntax.sleigh)
and run on both Interpreting Santa library paths and every desktop target. The native
tests check that the embedded copy is current, names cannot override the
implicit reductions, non-syntax functions are rejected without executing
them, short-circuit effects stay deferred and shorthand keys survive
hygienic renaming. The [mixed module example](../examples/modules/)
checks shared module identity, transitive macro imports and source order.
Virtual graphs also test cycles, unreachable imports, collisions, macro
visibility, lazy evaluation and the boundary around Santa source files. [The desktop matrix](engines.py) checks
[portable.sleigh](portable.sleigh) and [macros.sleigh](macros.sleigh) against
fixed answers. It rejects a bad splice before execution and checks nested
imports, file reads, snapshot isolation, test flags, malformed
text, runtime error codes, ordinary Santa dispatch and temporary cleanup.
Each desktop engine must host the exporter without assistance from another
engine. It also runs the [single-file interpreter](../standalone.py) in an
empty directory with the runtime fixture on standard input. The Interpreting Santa launcher uses the Sleigh evaluator directly.

[Fixture selection](sleigh_fixtures.py) starts with the shared suite. Exclude
Santa-only syntax errors in the entry and tests probing whether a Santa test
body was spelled as a grouped expression. Keep syntax errors in imported
Santa files. Record the ID and reason for each exclusion. The reader profile
checks 5,008 Core and 469 Runner cases in this edition. Adjust entry sites for
the new spelling. The semantic comparison checks error classes, frame names,
file identity and location bounds. Imported file coordinates remain exact.

[Tree comparison](trees.santa) checks original Santa, translated Sleigh
and exported Santa after placeholder lifting. Ignore only section coordinates.
The round-trip suite omits the two static numeric errors without a parsed
tree. The source-library profile parses the canonical inputs with the
Santa reader, then uses the Sleigh evaluator with definitions from
`standard.sleigh`. All 5,084 Core probes including Santa grammar rejections
and original locations apply. The interpreter digest in each Sleigh report
identifies the packaged Sleigh interpreter. Test counts follow the edition of the common corpus.

For a single program, pipe its Santa text to the host as follows.

```sh
implementations/dancer/target/release/santa dialects/sleigh/conformance/compare.santa < examples/fundamentals/squares.santa
```

The comparison parses data without executing the program. For a performance
comparison, time exporting separately from cold execution. Run each original
and its export with the same target, flags and input, compare both part names
and displayed answers, and report capped runs separately. Direct Interpreting Santa
evaluation includes its reader and interpreter. A missing result is inconclusive.
