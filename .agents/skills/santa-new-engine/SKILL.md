---
name: santa-new-engine
description: Build an independent Santa 2.0 interpreter, VM or compiler from the specification. Use for a new runtime, a spec-only agent brief, implementation sequencing or an initial conformance adapter. Use santa-integrate-engine for monorepo registration.
---

# Build Santa from the spec

## Prepare the handoff

Establish the implementation name, target, execution model and requested profiles.
Distinguish a compiler that emits a target format from an interpreter hosted on
that target. For a desktop implementation plan for Core, Runner and CLI.

For independent builds, give each implementer a fresh directory and the same
revision. For the full kit, install the documentation dependencies from
`website/README.md`, run `make spec` and unpack
`language/dist/santa-lang-2.0.zip`.

A lighter handoff needs only Git, tar and Python 3.10+. Run this in the parent
checkout. It exports **committed** inputs. Review pending changes first.

```sh
set -eu
git status --short -- language stdlib conformance
revision=$(git rev-parse HEAD)
kit=$(mktemp -d)
git archive "$revision" language stdlib conformance LICENSE | tar -x -C "$kit"
printf '%s\n' "$revision" > "$kit/REVISION"
(cd "$kit" && python3 conformance/run.py --check)
printf 'Implementation directory: %s\n' "$kit"
```

If a pending revision is requested, stage the intended input files in the
separate directory and record their differences. The small kit supports the
harness directly. Use the full checkout for repository-wide Make targets.
Keep reports outside the read-only input directories.
If the user requests **only** the language spec, supply just that file first
and reserve the fixtures and library for the agreed verification phase.

When delegating an independent build, start with fresh context where available.
Pass the kit location and a filled-in brief, without prior engine discussions.
A directory alone does not enforce isolation. State any shared access or
prior implementation knowledge that affects an independence claim.

> Build NAME in HOST targeting TARGET from the supplied kit. Own only your
> new implementation directory. Read language/README.md, the numbered
> specification, grammar, stdlib/README.md and conformance/README.md in the kit.
> Use the supplied language and fixtures as read-only inputs. Build from these inputs without
> consulting or invoking existing Santa engines. Return reproducible build commands,
> adapter paths, tests, reports, limitations and minimal examples of spec gaps.
> Leave shared integration files to the integrator.

## Build in observable increments

1. Parse source and preserve Unicode coordinates. Reject static errors before
   effects. Link literal imports, including those in untaken branches.
2. Implement tagged values, display, errors and operators. Exercise arbitrary
   integers, mixed numeric ordering versus typed equality, grapheme indexing,
   immutable updates and observable collection order.
3. Implement lexical locations and forward function references, patterns,
   placeholder expansion, saturation, transfers and proper tail calls.
   Test a captured binding after shadowing and a mutually recursive tail call.
4. Implement replayable sequences. Test a yielded nil, an exhausted stream,
   a producer error just beyond a requested prefix and failed match arms.
5. Bootstrap `stdlib/standard.santa` with the operators and public services in
   `stdlib/README.md`. Preserve closures and function identity. Start programs
   in fresh child environments. First establish source behaviour, then measure
   any native replacements against it.
6. Add Runner sections, tests, isolated snapshots and module caches. Then
   exercise CLI formats, exit codes, working directories and transport.
   Keep host-specific extensions separate from the Santa grammar.

## Prove each milestone

In the kit, set `CORE` and `CLI` to absolute executable paths. The Core adapter
must reject sections, accept `-o json FILE` and preserve actual diagnostics.
Use the normal executable for Runner and CLI. Start with focused cases.
For example, the script `1 + 2` should exit 0 with a JSON object containing
`"type":"script"`, `"status":"complete"`, `"value":"3"`, `"console":[]` and
a numeric `duration_ms`. Language errors exit 2. Check §11 for the full schema.

```sh
python3 conformance/run.py --profile core --match '^(syntax|reject)[.]' -- "$CORE"
python3 conformance/run.py --profile core --core-api --library-mode source --report source.json -- "$CORE"
python3 conformance/run.py --profile core --core-api --library-mode optimized --report optimized.json -- "$CORE"
python3 conformance/run.py --profile runner --report runner.json -- "$CLI"
python3 conformance/run.py --profile cli --report cli.json -- "$CLI"
```

In the test adapter, load the file named by `SANTA_CONFORMANCE_LIBRARY`
when set, even when it matches the bundled library. Disable library shortcuts
for that run. Verify a missing override file fails. Keep this test mode off
the production CLI. Run isolated mock transport tests separately per
`conformance/host-coverage.md`. Report which paths actually ran, missing
features, platform limits and timeouts. Hand off to `$santa-integrate-engine`
with the exact tested revision and build dependencies.
