# Working on Santa

This is the Santa 2.0 monorepo. Start in the repository root. Check the branch,
revision and working tree before using an existing build or comparison. Read
[the build guide](tooling/) and the nearest project guide as needed.

**Do a lot with a little.** Try expressing a feature in ordinary Santa first.
[The numbered specification](language/specification.md) defines behaviour.
[Design decisions](language/decisions.md) explain why. A fast engine, a majority
vote among engines and a previous benchmark are all fallible evidence.

## Pick the skill that fits the task

Read the linked file directly if your client does not discover repository skills.
Commands in these guides run from the repo root unless stated otherwise.
In Codex, type `$` followed by the skill name to select it explicitly.

| Task | Skill |
| --- | --- |
| Build a new implementation from the spec in isolation | [$santa-new-engine](.agents/skills/santa-new-engine/SKILL.md) |
| Add an engine to the registry, launcher, CI and site | [$santa-integrate-engine](.agents/skills/santa-integrate-engine/SKILL.md) |
| Explain a disagreement, fix a runtime, revise the language or library | [$santa-conformance](.agents/skills/santa-conformance/SKILL.md) |
| Profile, optimise or compare builds and Advent of Code solutions | [$santa-benchmarks](.agents/skills/santa-benchmarks/SKILL.md) |
| Write, migrate or review idiomatic Santa programs and puzzles | [$santa-write](.agents/skills/santa-write/SKILL.md) |
| Develop the shared formatter or static checker | [$santa-tinsel](.agents/skills/santa-tinsel/SKILL.md) |
| Work on Interpreting Santa, Compiling Santa, the shared reader or Lean | [$santa-hosted](.agents/skills/santa-hosted/SKILL.md) |
| Change the Lisp dialect, macros or stage-zero seed | [$santa-sleigh](.agents/skills/santa-sleigh/SKILL.md) |
| Check a release candidate or a linked pair of PRs | [$santa-review](.agents/skills/santa-review/SKILL.md) |
| Change the website, playground, articles or published evidence | [$santa-website](.agents/skills/santa-website/SKILL.md) |

## Working agreements

- Get current desktop engine names from [the registry](implementations/engines.json).
  The reference projects and Sleigh dialect are outside the desktop matrix.
  Use `make help` for current targets. The default is Dancer.
  `IMPL=standard` covers seven engines and `IMPL=all` includes both previews.
- `make check-spec` checks the suite and its supporting tools. It does not prove
  that any engine passes. Report the actual command, scope, build, exclusions
  and failures. Keep source-library checks distinct from normal execution.
- When work is split, give each contributor a specific set of files to own.
  One integrator coordinates shared files and verifies the combined revision.
  For spec-only work, prepare the isolated handoff before opening engine code.
- Keep private puzzle inputs, answer manifests, tokens and raw private runs
  outside the checkout. Use synthetic cases for public regressions.
- Preserve unrelated edits. Use focused Conventional Commits when committing.
  Publishing, pushing and opening PRs are separate from local verification.

## Leave a reproducible handoff

Give the next contributor the branch and commit, any uncommitted work,
the smallest reproducer, exact verification commands and remaining gaps.
For a public review, check the entire proposed commit range for personal
data, private fixtures, local paths and generated artifacts. Review the
merge-base diff and the individual commits, including files later deleted.
