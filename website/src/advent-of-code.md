A puzzle file brings together the input, two answers and tests. Start with [Not Quite Lisp](floors/), the first puzzle of 2015.

## Solve your first puzzle

Read `()())` from left to right. An opening parenthesis moves Santa up one floor and a closing parenthesis moves him down one. Which floor does he reach?

```santa
let moves = |ch| if ch == "(" { 1 } else { -1 }

"()())" |> map(moves) |> sum
```

Starting from zero, Santa visits floors 1, 0, 1, 0 and −1. Part two asks when he first entered the basement. Pair the moves with their positions using [zip](../library/#fn-zip) and stop the fold at the first negative floor.

[Open both parts in the playground](../playground/#example=floors.santa) and choose **Run tests**. The Runner replaces the input with the test case and checks both answers. Change one expected answer and run the test again to see the difference.

## Use your input

The browser uses inline data. On your machine, replace the input with `input: read("input.txt")` or `input: read("aoc://2015/1")`. For authenticated downloads the CLI reads `SANTA_CLI_SESSION_TOKEN`. Keep credentials and private inputs out of shared links and Git.

```sh
santa floors.santa
santa -t floors.santa
santa -t -s floors.santa
```

The final command includes slow tests. [Read the Runner contract](../specification/#s10).

## Worked puzzles
