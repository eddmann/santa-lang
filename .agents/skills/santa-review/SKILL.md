---
name: santa-review
description: Check release readiness, coordinated Santa and Advent of Code changes, clean commit history, evidence, privacy, CI and PR scope.
---

# Review the exact candidate

1. Record each base and head with `git rev-parse`. Check `git status --short`,
   `git log --reverse --oneline BASE..HEAD` and `git diff --check BASE...HEAD`
   after substituting those revisions. Compare the proposed merge result
   with the tested tree. Inspect the subjects and intermediate patches for
   unrelated changes, credentials, private inputs, answers, local paths and
   generated binaries. Keep reviewed tips locally before rewriting history.
2. Run `make check-spec check-build`, then consult `tooling/ci.py` and the
   seven workflows. The full `make verify` requires all toolchains, browser,
   firmware and network isolation. Record any checks that still need CI.
   Inspect case counts, mock transport, source and optimised runs separately.
3. Check every link to public evidence against the measured source and
   registry. Distinguish hosted, browser, desktop and device checks. Use
   the [benchmark guide](../santa-benchmarks/SKILL.md) for scope and privacy.
4. For a linked puzzle PR, review per-year changes and each workflow pin.
   The pinned Santa revision must be reachable before those jobs run. Check
   examples separately from private answers. Report omissions and deadlines.
5. Prepare a concise PR summary, tests, exclusions and merge dependencies.
   Keep publication, merging and deployment separate. If authorised to
   replace a public head, use an explicit lease for the reviewed tip and
   stop if the remote moved. Recheck both PR heads and the selected jobs.
