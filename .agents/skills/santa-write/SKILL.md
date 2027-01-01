---
name: santa-write
description: Write or review idiomatic Santa 2.0, migrate existing puzzle solutions, simplify standard library definitions or prepare runnable Advent of Code examples. Use Tinsel on programs here. Use santa-tinsel to modify Tinsel itself.
---

# Write a solution that reads like the puzzle

Read `language/writing.md` and `language/formatting.md`. Look at a related
program in `examples/advent-of-code/`. For migrations, first capture the old
sample results and any independently known answers. Preserve the project's
directory layout, relative input names, test annotations and puzzle sections.

1. Make the data flow visible. Use a pipeline for a value and composition
   for a reusable transformation. Keep parts focused on the question asked.
   Name a helper when its name explains the calculation.
2. Choose the smallest clear callback. Use a function directly, a partial
   application or a single hole when obvious. Use named parameters for state,
   several inputs or nontrivial scope. Prefer matching a shape to repeated
   indexing when the shape carries meaning.
3. Use typed parameters for a required concrete tag. Use ordinary predicates
   for categories, guards for alternatives and `require` where validation is
   observable. Check empty input and error timing before simplifying a match.
4. Follow lazy demand through the pipeline. Bound an open producer with a
   consumer that finishes. Materialise deliberately for random access, reuse
   or a required concrete result. Distinguish missing values, nil and false.
5. Keep comments for the puzzle insight. Add a small sample that rejects a
   plausible wrong solution. For performance rewrites, retain a simple oracle
   on small inputs and measure the change using `$santa-benchmarks`.

## Verify an edit

Set `file` to one puzzle and `id` to a built desktop engine with Tinsel.
Review formatting differences before applying `fmt --write` to intended files.
A difference or diagnostic can return status 1.

```sh
./santa --impl "$id" fmt --diff "$file"
./santa --impl "$id" fmt --check "$file"
./santa --impl "$id" check "$file"
./santa --impl "$id" -t -s "$file"
```

For a script run it directly and compare its result. For a puzzle verify
actual parts separately when inputs are available. Report sample-only coverage
honestly. Keep private inputs and answers out of examples. For changes to
`stdlib/standard.santa`, follow `$santa-conformance` even after reformatting,
as the library digest changes. Show the final idiom in learning material.
