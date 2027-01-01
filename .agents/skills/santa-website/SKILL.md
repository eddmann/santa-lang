---
name: santa-website
description: Maintain the static Santa website, Inside Santa implementation chapters, interactive playground, Interpreting Santa course, reference observations or benchmark pages. Use when adding examples, capturing engine output or verifying site changes.
---

# Teach through executable examples

Read `website/README.md` and `.github/workflows/website.yml`. Work in
`website/src/`, the Python generators and authored `website/public/` assets.
The generated `website/dist/` tree and compiled WebAssembly modules are outputs.
Use relative links that survive deployment under a project path.

## Find the source of truth

- Learn, Writing and Formatting use the language guides. The library uses
  signatures, catalog, fixtures and the real Santa definitions. Prefer fixing
  the source to adding a second version of a rule. Use a small runnable example
  and a clear route into the playground.
- Santa projects use Dasher for Run, Tests and downloadable Wasm. Dancer
  runs Sleigh, Bytecode and guide examples. Formatting and checking use Tinsel
  Wasm. Inspect `website/public/worker.js` and `website/public/dasher-play.js`. Preserve isolation,
  time limits, virtual file boundaries, diagnostic positions and share links.
  Label generated code and captured output clearly. When adding dialect
  switching, preserve edits in separate drafts and translate only to a copy.
- For engines, match the registry ID in `website/src/engines.json` and
  `website/src/inside/<id>.md`. Follow the order of `labs.json`. Anchor every
  excerpt with `@source path|unique text|line count`. Check the quoted code
  still illustrates the point. Run `python3 website/check_labs.py "$id"`
  and `python3 website/capture.py --check "$id"` with the engine built.
  Refresh intentional changes with `python3 website/capture.py "$id"`.
- For Interpreting Santa, inspect the source anchors in `website/interpreter.py` and run
  `python3 website/src/progression/check.py` with Dancer built. For reference
  observations run the Interpreting Santa and Lean checks before `python3 website/reference.py`.
  Review generated changes against the actual programs. For Compiling Santa
  check the source links in `website/compiler.py`, rebuild the compiler and
  exercise each step using the browser host.
- For benchmark pages use `benchmarks/results/README.md` and
  `$santa-benchmarks`. Check dates, source digests, trial counts, omissions and
  toolchain notes. Leave historical evidence tied to its original revision.

## Verify before handing over

With the current Dancer, Dasher and Tinsel Wasm files present, `python3 website/build.py` is a quick
content check. For a full build follow the pinned dependencies in the website
guide, including Chromium, Node and Rust's wasm32-unknown-unknown target.

```sh
make check-website
mkdir -p build
python3 conformance/run.py --profile core --dump > build/web-core.jsonl
node implementations/dancer/tests/web.mjs website/dist/dancer.wasm build/web-core.jsonl
node website/test_dasher.mjs website/dist build/web-core.jsonl
node tooling/tinsel/tests/parity.mjs examples dancer
```

Use the additional Core and parity checks for playground or Wasm changes.
Parity also needs a desktop Dancer build. Review affected routes on narrow
and wide screens, keyboard navigation, themes, search, long code and error
output. Exercise run, edit and reset. Report what ran in a browser versus
a command-line Wasm host. Keep local verification and publication separate.
