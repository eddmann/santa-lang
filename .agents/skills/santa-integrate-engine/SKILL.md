---
name: santa-integrate-engine
description: Integrate a Santa desktop engine into the monorepo after its independent build. Use when registering a reindeer, adding a platform target, wiring adapters, CI, Tinsel, Sleigh, benchmarks or an Inside Santa chapter for an engine.
---

# Make a desktop implementation first class

Start from the delivered code and reports. Record the engine revision, supported
platforms, required toolchain and immutable input versions. Keep a hosted project,
dialect or alternative build of an existing VM separate from a new desktop engine.

## Wire the executable

1. Place sources, local tests, build files, `README.md` and `ARCHITECTURE.md`
   under `implementations/<id>/`. Document how to build from a clean checkout,
   where source becomes executable code, lifetime of values, library bootstrap,
   resource limits, tests and what the host provides.
2. Add the lowercase ID to `implementations/engines.json`. Supply `name`,
   relative `binary` ending in `santa`, `host`, `model`, `targets` and
   `growth`. For a script launcher set `artifact` to its main build output.
   Follow `tooling/test_build.py`. Verify the JSON version's
   `reindeer` field matches the display name.
3. Check `tooling/engines.py` build, payloads and verify. Include hashes of
   actual runtime payloads behind scripts. Supply the section-free `santa-core`
   and mock-only transport adapter or explicitly wire the equivalent paths.
   Keep outputs separate when multiple compilers produce a binary named santa.
4. Check `./santa --impl` for plain Santa and Sleigh files. Forward initial
   `fmt` and `check` to sibling Tinsel with PATH fallback. Verify `--` handling,
   fresh processes and launch outside the project directory.

## Verify integration

Set `id` to the registered key. Build dependencies before running network-isolated
checks. Use the loopback-only setup in `.github/workflows/implementations.yml`
for synthetic transport. Never supply a personal session token.

```sh
make check-build
make build IMPL="$id"
make cli-path IMPL="$id"
./santa --impl "$id" -e '1..=6 |> map(_ * 2) |> sum'
make smoke IMPL="$id"
make test IMPL="$id"
make check-tools IMPL="$id"
make check-sleigh-engines IMPL="$id"
make conformance IMPL="$id"
make compare-core IMPL="$id"
make scaling IMPL="$id"
```

The pipeline must return 42. Use `IMPL` for registry runs. A command-line
`SANTA=...` on conformance or compare-core selects the external adapter instead.
Keep evidence from `build/conformance/<id>/` and `build/compare-core/<id>/` for
the tested revision. Inspect timeouts and manual review items before claiming parity.

## Finish the shared pieces

- Review `Makefile` help, `tooling/ci.py`, selector tests, workflow toolchain
  setup, combined report validation and hard-coded engine lists. Check both
  a single-engine change and a full plan. Test clean builds on the target host.
- Use `$santa-benchmarks` for measured comparisons. Adding a registry key changes
  the fleet expected by the scorecard. Preserve the original scope of historical
  evidence. A missing measurement has no score.
- Use `$santa-website` to add the implementation overview, trade-offs, actual
  source excerpts, pipeline capture and exercises. Update README and
  implementation guide selectors. Keep claims about desktop, browser and hardware
  results specific to the target actually tested.
