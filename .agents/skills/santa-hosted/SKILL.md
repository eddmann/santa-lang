---
name: santa-hosted
description: Work on Interpreting Santa, Compiling Santa, the WebAssembly bootstrap, the shared Santa frontend or Lean proofs. Use for bootstrapping, reference interpretation, syntax translation, model coverage and shared module changes.
---

# Check which layer owns the behaviour

- `shared/santa/README.md` maps the shared parser, syntax helpers, diagnostics,
  linker, Runner and host tools. Keep shared modules independent of both
  interpreters. Each evaluator owns its environment, calls and rollback.
- `reference/interpreter/` interprets Santa in Santa. Compare its tree with
  an independent engine when testing parser behaviour.
- [The self-hosted Wasm compiler](../../../reference/compiler/) emits WAT
  from the shared Santa reader. Run `make check-compiler` to compare three
  compiler generations and library reuse, then `make verify-compiler` for Core,
  Runner and CLI. Keep lowering in Santa and check Dasher after host changes.
- `dialects/sleigh/` owns the Lisp reader, macros, evaluation and Santa export.
  A desktop engine executes emitted Santa. The hosted route can interpret
  Sleigh directly. Distinguish compiler time, evaluation and host behaviour.
- `reference/lean/` consumes the shared Santa parser directly. Its executable
  model, examples and proofs have distinct scopes. Record the exact theorem,
  assumptions and axioms. Keep unsupported imports and resource limits visible.

## Start with a witness

Build Dancer and Tinsel with `make build IMPL=dancer`. The reference targets
also accept an absolute host via `SANTA`. For Sleigh use the local Tinsel
build or provide `TINSEL`. Run the applicable steps from the root.

```sh
./santa --impl interpreter --ast -e 'let double = |x| x * 2; double(21)'
./santa --impl dancer dialects/sleigh/examples/compiler/inspect.sleigh
./santa --impl interpreter dialects/sleigh/examples/compiler/inspect.sleigh
make check-interpreter check-sleigh check-lean
```

## Compile Santa to WebAssembly

`reference/compiler/` is a compiler written in Santa. Dasher lives in
`implementations/dasher/`. A change under `shared/wasm/` needs both paths.
Build the seed with `make bootstrap-compiler` on Node.js 24 with wasm-tools.
Use `make check-compiler` for a focused check and `make verify-compiler`
for the source bootstrap and conformance. Exercise transport separately
under the isolation in `.github/workflows/reference.yml`. Check output
equivalence, imports, memory limits, errors and the saved module in a new
process. Keep the compiler fixed point separate from language conformance.

## Edit source and reproduce the Sleigh seed

Read `dialects/sleigh/compiler/README.md` and `dialects/sleigh/conformance/README.md`.
Edit the compiler's `.sleigh` modules. In `dialects/sleigh/src/` distinguish
generated files by their headers from handwritten drivers. Change macros in
`stdlib/syntax.sleigh` and ordinary definitions in `stdlib/standard.sleigh`
relative to the dialect. Preserve the last working seed until a rebuild succeeds.

- For changes affecting generated code use `make bootstrap-sleigh` and review
  every generated diff. A new syntax feature used in the compiler may require
  two stages. Teach the old syntax to compile the feature before using it.
- `make check-sleigh-bootstrap` compares compiled stages and the seed without
  rewriting files. `make check-sleigh-self` additionally interprets the editable
  compiler. A fixed point establishes reproducibility. Check semantics separately.
- For macros, test hygiene, capture, evaluation count, splice errors, source
  coordinates, imports, definition-site helpers and expansion limits. Translate
  to a copy because printing can discard comments and expand macros.

## Verify consumers

```sh
make verify-interpreter
make verify-sleigh
make verify-lean
make check-sleigh-engines IMPL=all
```

Choose affected targets. The last one requires the desktop engines built.
After shared changes exercise each consumer and verify portable Sleigh can
bootstrap without a Interpreting Santa checkout. Use a clean export for isolation.
Report native Sleigh tests, round trips, translated Core and Runner exclusions,
and source-library checks separately. The Sleigh source suite exercises Santa
trees through the Sleigh evaluator. The Lean single-file profile has its own
coverage limits. Review `build/reference/` results and refresh affected article
excerpts or observations via `$santa-website`.
