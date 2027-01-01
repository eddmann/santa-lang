# Writing a puzzle in Santa

Each file is a complete program. Run `santa examples/advent-of-code/sonar.santa`
to solve its public example, or add `-t` to check the fixtures. To solve your
own input, replace the top-level input expression with `read("input.txt")`.
The tests remain independent of that file. Use `make examples IMPL=all` from
the repository root to compare the sample answers on all nine engines.

## Start with the question

* [Not Quite Lisp](floors.santa) · [2015/1](https://adventofcode.com/2015/day/1).
  Use a one-based index and stop the fold as soon as the floor is negative.
* [Wrapping paper](wrapping.santa) · [2015/2](https://adventofcode.com/2015/day/2).
  Give paper and ribbon separate formulas. Both parts now read the same way.
* [Sonar Sweep](sonar.santa) · [2021/1](https://adventofcode.com/2021/day/1).
  Compare `a + b + c` with `b + c + d`. The middle terms cancel. Pairing each
  reading with the one three places later does all the work.
* [Calorie Counting](calories.santa) · [2022/1](https://adventofcode.com/2022/day/1).
  Compose a parser once. A fourth inventory in the tests catches a missing limit.

## Name the step that matters

* [Treetop Tree House](trees.santa) · [2022/8](https://adventofcode.com/2022/day/8).
  Produce views nearest first. An empty view is clear and its distance is
  zero. The same representation handles corners and interior trees.
* [Monkey in the Middle](monkeys.santa) · [2022/11](https://adventofcode.com/2022/day/11).
  Follow one item across turns. It advances to the next round when
  thrown back to an earlier monkey. The items travel independently and
  share only the inspection counts. Run the 10,000 rounds on the command line.
* [Hill Climbing Algorithm](hill.santa) · [2022/12](https://adventofcode.com/2022/day/12).
  Walk backwards from the summit for both parts. A predecessor can be at
  most one level lower. Only the stopping predicate changes.
* [Distress Signal](packets.santa) · [2022/13](https://adventofcode.com/2022/day/13).
  Two local functions parse nested lists. Counting packets at or below
  each divider gives its insertion position, including equal packets.
* [Parabolic Reflector Dish](dish.santa) · [2023/14](https://adventofcode.com/2023/day/14).
  Name the directions and compose a spin. Store the first turn of each
  complete layout. Once a layout recurs, look up the answer inside its period.

See [Writing Santa](../../language/writing.md) for the conventions behind
these choices and [the library review](../../stdlib/design.md) for the
operations they build on.
