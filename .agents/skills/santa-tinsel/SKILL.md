---
name: santa-tinsel
description: Develop Tinsel, Santa’s shared Rust parser, formatter, diagnostics or static checker. Use for syntax support, layout rules, inference, CLI delegation and WebAssembly parity. For formatting one program use santa-write.
---

# Change Tinsel once for every host

Read `tooling/tinsel/README.md`, `ARCHITECTURE.md` and the relevant contract
in `language/formatting.md` or `tooling/tinsel/CHECKING.md`. Keep optional
style advice in `language/writing.md`. Preserve the language's dynamic behaviour.

1. Reproduce from a minimal input. Trace from `tooling/tinsel/crates/syntax`
   through the relevant `fmt`, `analysis`, `check` or `diagnostics` crate.
   Keep CLI and Wasm as consumers of shared rules. Reuse the lossless parser
   and one-based Unicode coordinates.
2. For formatting, add the smallest input and exact expected output. Exercise
   comments, delimiters, grouping, operator precedence and wrapping where
   relevant. Verify reparsing, semantic tree preservation and an unchanged
   second pass. Invalid input must survive a write attempt unchanged.
3. For checking, add a true diagnostic and a nearby legal example. Test the
   span and code, uncertain values, shadowing, partial calls and imports as
   applicable. Check catalog assumptions against `stdlib/catalog.json`.
   Never execute a program or access a puzzle input to infer its result.
4. For dispatch, test initial `fmt` or `check`, explicit `--`, paths containing
   spaces, status and output streams, sibling helper lookup and PATH fallback.
   A new engine should use the existing helper.

## Test the layers changed

```sh
make check-tinsel IMPL=dancer
make check-tools IMPL=dancer
python3 tooling/tinsel/tests/corpus.py --cupid
make check-tools IMPL=all
```

The tree comparison needs Cupid built. The all-engine target needs each
registered toolchain. For browser changes also build the site, run
`node tooling/tinsel/tests/parity.mjs examples dancer` with Dancer built and
follow `$santa-website`. Include virtual project imports, source positions
and failure paths. Keep `.sleigh` formatting separate from Santa's parser.

For an external corpus use read-only `fmt --check` and `check --json` first.
Report the selected paths, parse failures, formatting differences and
diagnostics independently. Review findings before rewriting user files.
