# Changes

## santa-lang 2.0 · unreleased

### Language and library

- The [specification](language/specification.md) defines Core, Runner and CLI. [Why Santa works this way](language/decisions.md) gives the reasons behind the rules.
- Integers have arbitrary precision. Mixed numeric arithmetic promotes to Decimal. Sequences support lazy composition through `uncons` and `unfold`.
- A Set is written and shown as `#[1, 2]`. A brace always opens a block.
- Type patterns work in function parameters, bindings and matches. Failed required tags raise `Type` and structural mismatches raise `Pattern`.
- [File imports](language/specification.md#33-file-imports) return a single value and share the standard library. The word `import` is reserved. Each file is parsed before its dependencies are visited in source order.
- The [standard library](stdlib/standard.santa) defines 72 functions in Santa on top of 11 public engine services. Both `join` and `chunk` accept any Sequence.
- Every CLI supports at least 1,024 nested user function calls, including calls made through library callbacks. Runaway recursion and exhausted memory end with a `Resource` error.
- A diagnostic says what went wrong, shows the line and suggests a similar name. All five engines and `santa check` use the [same words](language/specification.md#115-messages). Errors in an imported file name that file.
- A failed test shows the expected and the actual value.

### Implementations

- Five engines share a CLI, test suite and build commands. Cupid interprets syntax trees in OCaml, Dancer runs register bytecode in Rust, Rudolph compiles with LLVM, Donner emits JVM bytecode and Olive targets the BEAM.
- Rudolph, Donner and Olive refuse to overwrite existing compiler output. Donner verifies cached and locally supplied ICU4J archives before use.
- [Prancer](implementations/prancer/) implements Santa in Santa. Its modules, traces and [progressive projects](website/src/progression/) take readers from tokens to evaluation.
- The [Lean model](reference/lean/) evaluates single-file programs and proves selected properties. Its coverage report distinguishes unsupported features from failed cases.

### Developer experience

- [Writing Santa](language/writing.md) and [Formatting Santa](language/formatting.md) describe idioms and the canonical layout. [Tinsel](tooling/tinsel/) provides `santa fmt` and `santa check` for all five engine CLIs and the browser.
- The new [website](website/) includes a multi-file playground, interactive implementation guides, a Santa in Santa course and [worked Advent of Code examples](examples/advent-of-code/).
- [Measurements](benchmarks/results/) record CPU time, elapsed time and peak memory. Conformance reports identify the engine revision and runtime files and compare the shared library with native optimisations.
- The 2.0 build replaces the previous launcher and documentation pipeline. Site deployment depends on passing language, engine, reference and browser checks.
- Engine tests run [common puzzle shapes](tooling/scaling.py) at two sizes and reject quadratic growth.
