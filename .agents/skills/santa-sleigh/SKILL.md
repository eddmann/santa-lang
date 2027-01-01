---
name: santa-sleigh
description: Work on the Sleigh Lisp dialect, reader, hygiene, imports, generated seed, self-interpretation and translation between Santa and Sleigh.
---

# Follow one form from source to evaluation

Start with `dialects/sleigh/README.md` and the dialect conformance guide.
Isolate the smallest form and an equivalent Santa program. Decide whether
a failure occurs in reading, expansion, lowering, module linking, emission
or evaluation. Compare the printed expansion with the direct evaluator.

```sh
make build
file=dialects/sleigh/examples/macros/aoc2021_day02.sleigh
./santa --impl interpreter --emit-santa "$file"
./santa --impl interpreter --sleigh --stdlib -t "$file"
./santa -t "$file"
```

Edit the hand-written sources in `dialects/sleigh/compiler/` and its sibling
`stdlib/` directory. Check headers before touching `src/`. Retain a working
seed for the first compilation. For new syntax, teach the compiler to read
it before adopting the syntax in compiler code. Use `make bootstrap-sleigh`
to regenerate the seed and review the diff. Keep translation explicit and
preserve the original source, especially comments and user macros.

Exercise capture, shadowing, single evaluation, definition-site references,
splice order, imported macros, expansion limits and diagnostic locations.
Run `make check-sleigh-bootstrap check-sleigh` during development, then
`make verify-sleigh` including self-interpretation. With engines built run
`make check-sleigh-engines IMPL=all`. Changes to shared parsing also affect
the [hosted projects](../santa-hosted/SKILL.md). Verify separate drafts and
translation to a copy if the playground is affected.
