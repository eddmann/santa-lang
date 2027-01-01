---
name: santa-conformance
description: Diagnose differences between Santa engines, specify a language or library change, add regression fixtures, or verify Core, Runner, CLI and source versus optimized behaviour. Use when deciding whether a failure is a spec gap or implementation bug.
---

# Resolve a Santa behaviour question

## Reproduce before deciding

1. Record revision, engine, library mode and exact command. Reduce to the
   smallest program with one distinguishing observation. Include effects
   before an error, source location, lazy pulls or termination when relevant.
2. Find the numbered rule in `language/specification.md` and the rationale and
   cited cases in `language/decisions.md`. Compare independent engines.
   Interpreting Santa and Lean share a Santa parser. Agreement between them cannot
   independently confirm a parsing rule.
3. Classify the gap. If a rule is clear, fix the implementation or incorrect
   expectation. If two readings remain, present the smallest distinguishing
   examples, trade-offs and a recommendation. Separate proposals from agreed
   rules. Keep an implementation fix within its existing language contract.

## Write a regression with an observable result

Read `conformance/README.md` and an adjacent fixture. Keep existing IDs.
Use `conformance/core/` for semantics, `conformance/stdlib/` for library cases,
`conformance/runner/` for puzzle sections and `conformance/cli/` for process
behaviour. Check generated cases via `--dump` and change the generator where
appropriate. Prefer a positive example and a nearby negative control.

| Area | Try to distinguish |
| --- | --- |
| Sequences | Empty, yielded nil and a failing next pull. Use a terminating sentinel to expose excess demand. |
| Calls and patterns | Partial versus saturated calls, failed shape versus tag, callback order, captured locations. |
| Collections | Stored false or nil versus absence, mixed numeric keys, overwritten key order and aliases after updates. |
| Runner and imports | Link-time failures before output, a module evaluated once per execution, mutations isolated across puzzle branches. |
| CLI | Output channel, JSON versus JSONL, status, file identity, Unicode coordinates and error stack. |

## For an agreed language change

- Apply `language/philosophy.md`. Try writing it in Santa first. Update the
  canonical specification, identical EBNF copy if needed, design rationale,
  examples, library and fixture coverage together.
- Follow `stdlib/README.md` for the bootstrap. Refresh the catalog with
  `python3 conformance/catalog.py` when signatures change. Review
  `stdlib/arguments.txt`, Prancer's library digest guard, Tinsel and Sleigh's
  source library. Include native replacements and section-free adapters.
- Check counted inventories in suite guides, `conformance/host-coverage.md`
  and `conformance/test_spec.py`. Check Interpreting Santa, Lean, Sleigh, website examples
  and the design decisions. Use `$santa-hosted` for their actual coverage boundaries.

## Verify at the right scope

Set `id` to a built desktop engine key. Replace the filter with the case IDs.
Consult `conformance/host-coverage.md` for isolated transport and manual review.

```sh
make check-spec
bin=$(make -s cli-path IMPL="$id")
python3 conformance/run.py --profile core --match '^library[.]' -- "$bin"
make conformance IMPL="$id"
make compare-core IMPL="$id"
```

Use `IMPL=all` for a full desktop comparison. Runner includes Core and CLI
includes Runner. The section-free API has additional rejection tests. Avoid
adding overlapping counts. Inspect both Core reports and prove that a forced
source run loads the requested file with library substitutions disabled.
Preserve a failing report before a retry. Report filtered cases, unavailable
transport, manual review, exclusions and timeouts separately.
