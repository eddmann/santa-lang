# Three Advent of Code solutions with Sleigh macros

Each file keeps the puzzle's original input filename, two parts and sample
tests. Compare the expanded code with the ordinary Sleigh solution one
directory up. No puzzle inputs are distributed here.

| Puzzle | Macro | What stays in the library |
|---|---|---|
| [2018 day 1](aoc2018_day01.sleigh) · [plain](../aoc2018_day01.sleigh) | `folding` introduces accumulator and element bindings, then splices the body | `cycle` and `fold` still handle sequencing and early termination |
| [2021 day 2](aoc2021_day02.sleigh) · [plain](../aoc2021_day02.sleigh) | `transition` turns a state pattern and command rules into a named function | `fold` still applies each command in order |
| [2023 day 12](aoc2023_day12.sleigh) · [plain](../aoc2023_day12.sleigh) | `memo` names a recursive function and `return_if` emits an early return | `memoize` still caches calls |

Run all samples from the repository root with the engines built locally.

```sh
for impl in dancer cupid rudolph donner prancer comet vixen interpreter
do
  for file in dialects/sleigh/examples/macros/*.sleigh
  do
    ./santa --impl "$impl" -t -s "$file" || exit 1
  done
done
```

For a private puzzle run, copy the solution into a writable directory
beside its matching `.input` file. Use `./santa --impl dancer PATH.sleigh`
or `./santa --impl interpreter --input PATH.input --runner PATH.sleigh`.
To inspect the generated code without running the puzzle, use
`./santa --impl interpreter --emit-santa PATH.sleigh`.
