A Santa puzzle file holds the input, both solutions and their tests. [Not Quite Lisp](floors/) uses five characters to move Santa between floors.

## Solve your first puzzle

Start on floor zero. Each `(` moves Santa up one floor and each `)` moves him down one.

```santa
let moves = |ch| if ch == "(" { 1 } else { -1 }

"()())" |> map(moves) |> sum
```

Santa visits floors 1, 0, 1, 0 and −1. The final floor is **−1**. The first move into the basement is move **5**.

[Open the complete solution](../playground/#example=floors.santa). The Runner evaluates `part_one` and `part_two` against the same `input`. Choose **Run tests** to use the sample in the `test` block and check both answers.

## Use your input

In the browser, put the sample directly in the file. On your machine, use `input: read("input.txt")` or `input: read("aoc://2015/1")`. The CLI reads `SANTA_CLI_SESSION_TOKEN` for authenticated downloads. Keep your credentials and personal inputs out of shared links and Git.

With [Santa built](../learn/#run-locally), run the puzzle, its tests or all tests including slow ones.

```sh
./santa examples/advent-of-code/floors.santa
./santa -t examples/advent-of-code/floors.santa
./santa -t -s examples/advent-of-code/floors.santa
```

[Browse all worked puzzles](../examples/#puzzles) · [Read the Runner contract](../specification/#s10)
