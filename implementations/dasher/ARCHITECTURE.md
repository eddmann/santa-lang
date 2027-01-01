# Inside Dasher

Consider `let double = |x| x * 2; double(21)`. A desktop source run instantiates the engine and passes in two strings, the standard library and the program. The parser constructs nodes for the binding, lambda, multiplication and call. Setup reserves the name, binds a closure, then calls it. The evaluator creates a local binding for `x`, runs the multiplication and returns an Integer. Only the result of Wasm's `show` needs conversion to host text.

An emitted program follows the same steps with the parsing and linking already done. The module contains Wasm instructions for the outer setup and linked data for the evaluator. The lambda body in this example still runs through that evaluator. This is a hybrid compiler. Direct execution avoids emitting a second binary on every CLI invocation.

```text
  UTF-8 files ─── host decodes and supplies source ──────┐
                                                    WasmGC
                frontend.wat ──► runner.wat ──► linked program
                                                   │     │
                               direct setup ◄──────┘     └──► emit.wat
                                   │                              │
                                   │                     portable program.wasm
                                   │                              │
                                   └──────────┬────── start + generated setup
                                              ▼
                                    runtime.wat + fast.wat
                                              │
                                  Santa values and diagnostics
                                              │
                                  host presents text or JSON
```

## Assemble the engine

Dasher owns four backend modules in `src/`. The frontend, evaluator and
Runner linker precede the final emitter. The [shared Wasm runtime](../../shared/wasm/)
provides values, collection operations, closures, runtime checks and primitive
services to both Dasher and [Compiling Santa](../../reference/compiler/).

The Makefile passes the four modules to the [shared assembler](../../shared/wasm/assemble.py). Python assembles the source, interns `(@s "…")` literals as offsets into a UTF-32 pool, packs Unicode tables and invokes `wasm-tools parse` and `validate`. Inspect the expanded module in `build/dasher.wat`. The assembler does not parse Santa. The compiler, object representations and execution logic live in the WAT fragments. The engine uses reference types, GC arrays and structs, tail calls, bulk memory and exception handling.

## Host contract

[io.wat](../../shared/wasm/io.wat) declares exactly three synchronous function imports. The host transfers GC references and can return nil using a null reference.

| Import | Arguments | Result |
| --- | --- | --- |
| `io.source` | Referring module label and import path | A pair of normalized label and decoded source, or nil |
| `io.read` | A path or URL | A String, or nil |
| `io.puts` | Formatted text | No value |

`host/bridge.js` adapts strings, GC handles and diagnostics. It writes Unicode scalars to a scratch area at the exported `heap` address and calls `string(n)` to copy them to a GC string. That scratch area can be overwritten by the next request. Only `memory` holds static tables and scratch bytes. Santa objects live on the WasmGC heap. The host can access arrays with `new`, `set`, `get` and `len`. Embed only trusted programs and grant only the desired I/O capabilities.

`host/main.cjs` handles command arguments, library selection and loading. `host/cli.cjs` owns host paths, HTTP, caching, clocks, event delivery and rendering. The bridge translates structured Wasm exceptions into messages, including name suggestions and parameter descriptions from the shared argument catalog. Type enforcement, pattern matching, argument saturation, effects, tests and error locations originate inside the module.

A host can lower the exported mutable `maxDepth` limit on nested user calls (default 4096). A second global, `bulkSlots`, defaults to -1 for unlimited bulk allocations. Set it to a nonnegative value to charge requests of 128 or more slots through `$allocate`, including Integer buffers. A request over budget raises the exported `storageLimit` exception before allocation. The budget is cumulative per instance and does not measure live heap size. Small allocations and scratch memory still need host resource limits. Set both globals on each fresh instance, including one loaded from an emitted program.

## Values and control flow

The following modules live under [shared/wasm](../../shared/wasm/).

- `common.wat` defines the representation. Nil is a null reference. Small signed Integers use `i31ref`. Larger Integers store a sign and little-endian 30-bit limbs. Each limb fits in a positive i32, and the product of two limbs plus carry fits in an i64. Conversion to and from decimal strings works in groups of nine digits. `numbers.wat` implements arithmetic, numeric conversion and formatting. Decimal values hold a binary64 field.
- `strings.wat` stores scalar values, with views for long suffixes. `unicode.wat` supplies grapheme boundaries and case mappings. The generated `ucd.json` comes from Unicode 15.1. See [generate_unicode.py](../../shared/wasm/generate_unicode.py) for regeneration and [UNICODE-LICENSE.txt](../../shared/wasm/UNICODE-LICENSE.txt) for its license. `services.wat` dispatches built-ins, including the compatibility digest in `md5.wat`.
- `values.wat` implements indexing, hashing, equality, iteration, operators and display. Lists and ordered hash tables share bounded windows. A new append may use unexposed capacity. Forking from an older prefix never overwrites a visible element. Replacements share the backing array and copy a path through a sparse 32-way tree of edits. Dictionary entries preserve insertion order independently of the hash buckets. Iterative traversal handles deep structural comparisons and display.
- `functions.wat` implements lexical cells, closures, placeholders, partial application, the tail-call loop and control transfers. A reserved location is distinct from an initialized binding to nil. A lazy sequence stores a step and state. Pulling it again repeats the demand. Pattern matching, destructuring and library iteration use the same pull operation.
- `fast.wat` accelerates selected library bindings. The binding carries the dispatch index, so a user function with the same name remains a user function. A fallback returns a private hole marker before running any callback. The regular Santa definition then runs with the same arguments. Explicit source mode disables specialization.
- `bits.wat` uses a signed machine word where the result fits. Wider logical operations read the same limbs as ordinary arithmetic, applying two’s complement and sign extension as they go. Shifts handle whole limbs first. A negative right shift rounds down if any discarded bit was set.
- `fast-sequences.wat` can skip a bounded range arithmetically or create a collection window. It can allocate the exact result for a list of strings and copy non-overlapping spans for replacement. Empty search strings still use the standard library's grapheme-aware definition.

## Runner isolation

Dasher's [runner.wat](src/runner.wat) links imports before effects. A module executes on demand and its result is cached, even when that result is nil. `setup` creates an environment per run or fixture. Each part, expected expression and actual expression runs in a branch with its own module cache. A write journal saves each pre-existing mutable cell once. Branch-local allocations can be collected immediately. Normal and exceptional exits both restore the original cells and cache. `check` compares values before display. The host reports the returned strings and Boolean.


## Parsing and linking

`frontend.wat` scans one decoded UTF-32 file at a time. `$parse(text, file, sections)` returns a body and sets `$imports` and `$names` for that file. The linker in `runner.wat` saves those arrays before recursively parsing imports. An import node holds its decoded path, the resolved module index and the original quoted spelling. Sites are zero-based triples of file index, scalar offset and first-line token width. Each expression retains its operator site and the start of the expression.

The precedence parser tracks three independent conditions for delimiters, trailing lambdas and required block braces. A region boundary lifts free placeholders to fresh lambda parameters. A complete call argument hole remains open. Binding and matching share pattern parsing and recursive uniqueness checks. Numeric conversion and section diagnostics wait for the grammar pass so earlier error phases take precedence. To add syntax, update scanning and binding powers, the relevant parser branch, placeholder traversal and the corresponding runtime operation together.

## Standalone Wasm

The host calls `compile(standard, source, sections, optimized)`, copies the unmodified engine module bytes to exported memory at `heap.value`, and calls `emit(byteLength)`. The returned length covers the new module at the same address. Memory can grow, so reacquire the buffer after emission. The template must match the running engine. Instantiate the result with the same I/O imports, invoke `start()`, then use the ordinary setup, part and check exports.

`emit.wat` replaces the last function in the code section and the final passive data segment. The segment contains the optimization flag and a packed graph of linked files, including the standard library, resolved imports, expression arrays, names and source text for diagnostics. Treat the artifact as containing its sources. Startup reconstructs WasmGC arrays and interns site triples to preserve forward-binding identity. It initializes the standard environment without calling the parser or resolver.

The emitted `$run_entry` executes ordinary top-level statements. It lowers literals, names, imports, closures, let, assignment, eager operators and call dispatch to Wasm instructions invoking runtime primitives. Arguments, short-circuit operators, control flow, nested function bodies, module bodies and section suites use the shared evaluator. At expression depth 63 it delegates deeper nodes to that evaluator. If the function would exceed 7,500,000 bytes the entire setup uses the evaluator. The artifact bundles the engine and needs a host with WasmGC, exceptions and tail calls.

To extend lowering, add an `$em_expr` case and test the same program with direct and emitted execution. Preserve operand order, locations, aliasing and transfer handling. Keep `emit.wat` last in assembly. The emitter assumes three imported functions, a trailing four-byte passive placeholder and fixed call targets numbered backwards from `$run_entry`. Update the call offsets if the wrapper sequence changes.

## Regular expressions

`regex.wat` validates the complete pattern before searching. It uses the pinned Unicode properties and scalar indices. An explicit choice stack holds the remaining tasks, input position and capture snapshot. Alternation and greedy or reluctant repetition control push order. Entering a repeated group clears its enclosed captures, and an empty iteration stops repetition once its minimum is met. The engine backtracks and can take exponential time on ambiguous patterns. It compares arbitrary decimal count spellings before bounding repetition counters to the positive i31 range.
