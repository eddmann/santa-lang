# Contributing to Santa

For examples and library code, follow [Writing Santa](language/writing.md). Use [Formatting Santa](language/formatting.md) for layout and formatter behaviour. Keep the two documents in sync when a convention changes. The fenced Santa examples in both documents are checked against the grammar by `make check-spec`. Use test mode for their puzzle fixtures.

## Change a rule

First describe a small program whose result is surprising. Check the [specification](language/specification.md), [philosophy](language/philosophy.md) and [reasons behind the rules](language/decisions.md). Describe any observable differences in values, evaluation order, errors, termination or host effects.

1. Edit the canonical Markdown specification. Keep its grammar block identical to [grammar.ebnf](language/grammar.ebnf).
2. Update applicable conformance cases in the same change. Preserve IDs. Standard library coverage belongs to Core. The Runner and CLI add host behavior. Generated cases and harness details are in the [suite guide](conformance/README.md).
3. Change [standard.santa](stdlib/standard.santa) once. Regenerate signatures with `python3 conformance/catalog.py` if headings change. Implementations can optimise an operation while preserving all specified observations.
4. Run `make check-spec`. After library changes, run `make compare-core IMPL=all` and review the library digest guard in Olive’s `santa_compile.erl`. Use `make test` and `make conformance` on a machine with the five toolchains, or choose one with `IMPL=cupid|dancer|rudolph|donner|olive` and check the full CI matrix before merging.
5. Add a runnable example and update the [site](website/README.md). Record the change in [CHANGELOG.md](CHANGELOG.md).

## Check a rule against the reference projects

Use [Prancer](implementations/prancer/) to inspect the parse tree, then compare the two evaluators. Update the [Lean model](reference/lean/) whenever a Core rule changes. Write a small witness and, where possible, a theorem about the function the model executes. Document the assumptions and check for new axioms. Both paths depend on one parser, so also check the independent engines.

Run `make check-prancer check-lean` with Dancer built on Linux, or set `SANTA` to an absolute host path. Run `make verify-prancer verify-lean` for Prancer Core, source library and Runner checks and the Lean single-file profile. Use `make verify-lean OPTIONS="--scope all"` to include unsupported fixtures in a strict comparison. See the [reference guide](reference/) for the scope of each result. Keep these projects out of the production engine registry.

Prancer’s [15 lessons](website/src/prancer.md) use editable excerpts of its actual source and the shared library. When moving a rule, update the [lesson anchors and experiments](website/prancer.py), regenerate the [website observations](website/README.md#reference-projects) and run `make check-website`. If the tree for `double.santa` changes, refresh the [Inside Santa captures](website/README.md#inside-santa) too. CI compares them with `python3 website/capture.py --check`.

## Change the static checker

Read [santa check](tooling/tinsel/CHECKING.md). Keep parsing shared with the formatter and check
inferred constraints against the generated catalog. Add both a diagnostic
and a nearby legal counterexample. Run `make check-tools` to test all
production launchers or select one engine with `IMPL=dancer`.

## Change the formatter

Follow [Formatting Santa](language/formatting.md) and [Tinsel’s architecture](tooling/tinsel/ARCHITECTURE.md). Add a small before-and-after test for each new layout case. Run `make check-tinsel`. With Cupid built, run `python3 tooling/tinsel/tests/corpus.py --cupid` for an independent syntax tree comparison. Keep local puzzle corpora outside Git.

## Change a runtime

Start in that implementation's README and architecture guide. Keep languages and build systems independent. When you move or rewrite code that an Inside Santa chapter quotes, update its `@source` line. Add local regression tests for memory, compiler or VM behavior. Run `make smoke IMPL=dancer` for fast integration checks during development, followed by the [complete suite](conformance/README.md). Run transport adapters in an isolated network with IPv4 loopback enabled. CI uses Linux network namespaces. Native Santa programs inherit the invoking user's privileges.

An optimisation can keep every answer and still copy a collection on each step. `make test` runs
[common puzzle shapes](tooling/scaling.py) at two sizes and rejects quadratic growth. Add a shape there when
you fix or risk one. Compare optimisations using the [benchmark suite](benchmarks/README.md). Check answers, distinguish CPU time from elapsed time and include the build revision, toolchain and machine details. Keep personal puzzle inputs and credentials out of fixtures and published reports.

When a public workload changes, follow the [refresh instructions](benchmarks/results/)
and run `make check-website`. Keep the raw output under `build/`. Review the compact
tables and their measurement notes together. Treat the historical snapshots as
records of earlier builds.

## Continuous integration

[Santa 2.0](.github/workflows/deploy.yml) runs on pull requests, pushes to
`main` and manual dispatch. Open a draft PR for automatic feedback on a branch.
A branch push with an open PR gets one run through the PR event. Use **Run
workflow** to check a branch in full. It publishes only if you ask it to.

[The selector](tooling/ci.py) compares the PR head with its merge base. It
combines the checks for every changed path, including deleted files and both
sides of renames. Here are common cases.

| Change | Checks selected on a PR |
| --- | --- |
| Website content or assets | Website, including the playground, browser Core suite and Tinsel parity |
| Inside Santa exercises or captures | Website, plus the exercises and captures on all five engines |
| One production engine | That engine's tests, examples, launcher integration, conformance and both Core library modes, plus the website, which quotes its source |
| Dancer | Its engine checks plus Prancer, Lean and the website, which depend on Dancer |
| Cupid or Rudolph | Its engine checks plus Tinsel's syntax tree comparisons |
| Prancer | Prancer, Lean (which uses its parser) and the website course |
| Lean | Lean and the website's captured observations |
| Tinsel | Shared tool tests, all five launchers' `fmt` and `check` dispatch, and the website |
| Examples | Examples on all five engines, Tinsel and the website. Fundamentals and algorithms also exercise Prancer |
| Shared specification, grammar, library, conformance fixtures, build or CI code | Full verification |

Unrecognised code paths or a missing merge base select full verification.
Standalone documentation such as this guide needs only the selection job. Removing or
renaming a guide also builds the website, which links to several of them.
Changes to published language guides also run their relevant checks.
The [routing tests](tooling/test_ci.py) run under `make check-build`. Update
them when adding a dependency between projects.

Full verification runs [spec](.github/workflows/spec.yml),
[Tinsel](.github/workflows/tinsel.yml), [implementations](.github/workflows/implementations.yml),
[Prancer](.github/workflows/prancer.yml), [Lean](.github/workflows/lean.yml)
and [website](.github/workflows/website.yml) independently. The shared spec
and Tinsel suites run once. When all five engines run conformance, a final
engine job checks their combined reports against the checked-out revision.
The selected jobs vary, so make **Required checks** the one status that branch
protection requires. It reports on every run and fails if any selected job
failed or was cancelled. Merging to `main` does not publish the website. To publish it, use
**Run workflow** on `main` and tick **Publish the website**. Every check must pass first. The deployment
checks that the commit is still current and uses the website artifact tested
in that run.

## Release policy

Tag a coordinated language release as `v2.0.0` when approved. Runtime fixes may be released independently using tags such as `dancer/v2.0.1`. Record both the implementation and the tested language revision in release notes. Check text presentation, host-specific behavior and [manual review items](conformance/host-coverage.md) alongside automated results. Publishing a new language version is a separate release decision.
