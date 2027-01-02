# Writing Santa

**santa-lang 2.0 · A guide for authors**

Give the ideas in your problem names. Then show how those ideas fit together.
A reader should be able to follow a solution from its input to its answer
before looking inside any one calculation.

These are recommendations. The [language specification](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/specification.md)
defines what a program means. [Formatting Santa](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/formatting.md) defines what
Tinsel may change. Choosing a helper, moving a declaration or replacing a
callback with a partial application is the author's job.

## A solution in one screen

In *Calorie Counting* (2022, day 1), a blank line separates each elf's
inventory. One part asks for the largest total. The other asks for the sum
of the largest three.

```santa
input: read("aoc://2022/1")

let calories = split("\n\n") >> map(ints >> sum)

part_one: calories(input) |> max

part_two:
  calories(input)
    |> sort(>)
    |> take(3)
    |> sum

test: {
  input: "1000\n2000\n\n4000\n\n500"
  part_one: 4000
  part_two: 7500
}
```

Save this as `calories.santa` and run `santa -t calories.santa`. The test
exercises the split, the inventory sum and both parts without fetching
puzzle input. For another test, add a fourth inventory to catch a solution
that forgets `take(3)`.

The following six decisions describe how to write code like this. The
[layout rules](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/formatting.md#7-source-and-width) cover decisions 7–20.

## 1. Show the path of a value

A pipeline reads from the value to its destination. Keep one or two short
steps together, as in `lines(input) |> north |> load`. Give each stage its
own line when there are three or more pipes, when a two-pipe expression
contains an explicit lambda, or when the line would be too long. Indent
the stages two spaces beyond the input.

```santa
let even? = |n| n % 2 == 0
let square = |n| n * n

1..
  |> filter(even?)
  |> map(square)
  |> take(5)
  |> sum
```

The answer is `220`. Read from the bottom as well. The sum needs only five
squares. The filter draws as many integers as necessary to supply them.
Moving `take(5)` before the filter would change the question.

Design your own functions to work in that position. Put configuration first
and the data last. Given `increases(gap, depths)`, the expression
`depths |> increases(3)` reads in the same way as `depths |> take(3)`.

Use an ordinary call when it reads more naturally. In `zip(xs, ys)` the two
sequences have equally important roles.

## 2. Give reusable transformations a name

Use `>>` to build a function and `|>` to pass a value. In `ints >> sum`,
`ints` extracts the integers and `sum` consumes them. The composition is
itself an argument to `map`.

```santa
let calories = split("\n\n") >> map(ints >> sum)
let largest = calories >> max

largest("1000\n2000\n\n4000")
```

This returns `4000`. Name the transformation at the level at which a reader
will use it. Both parts speak about calories, so both can use `calories`.
There is little benefit in giving the two calls inside `map` separate names.

Keep short compositions together. For a longer composition put the first
function beneath the assignment and lead each continuation with `>>`.
The trailing comma in this example keeps the replacement table expanded.

```santa
let replacements = #{
  "A": 4,
  "B": 8,
  "C": 15,
}

let scores = lines >> map(|code| replacements[code] ?? 0)

scores("B\nC\nA") |> sum
```

The result is `27`. Here a named parameter helps.
`code` tells us what the dictionary is indexed by. See
[composition layout](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/formatting.md#13-pipelines-and-composition) for a
longer example.

### Share a function across files

If several programs need the same calculation, finish its file with a
small Dictionary such as `#{score, rank}`. Bring the names you need into
scope with `let #{score} = import "./game.santa"`. A file with one useful
value can end with that value directly. Keep setup and puzzle sections in
the entry file. Every file already has the standard library.

## 3. Let the parts say what they compute

Use a single expression when a part needs only one. Put a longer expression
on the next line. Reach for a block when a part needs local names, multiple
statements or an explicit control transfer.

```santa
input: [2, 9, 4]

part_one: input |> max

part_two: {
  let highest = max(input)
  let lowest = min(input)

  highest - lowest
}

test: {
  input: [4, 2, 9]
  part_one: 9
  part_two: 7
}
```

A useful file order is input, shared constants and parsers, other helpers,
part one, part two, then tests. Leave a blank line between top-level
sections. Keep simple test fields together. Place `@slow` directly above a
test whose cost warrants opting in.

The Runner evaluates the input once for a solution and gives each part its
own snapshot. Pass `input` explicitly to a top-level helper. The binding
provided to the parts is outside the helper's lexical scope. In test mode,
supply the input in each test that needs it. The real input section is
skipped. See [Runner semantics](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/specification.md#10-advent-of-code-runner).

In a script without puzzle parts, put the result expression at the end.
The same naming, pipeline and grouping conventions apply.

## 4. Choose the smallest clear callback

Start with a function you already have. Use a partially applied function
when only some arguments are known. Use a placeholder for a small, obvious
expression. Give parameters names as soon as their roles matter.

| Intent | Form |
| --- | --- |
| Use a function directly | `map(ints)` |
| Supply initial arguments | `fold(0, +)` |
| Leave a particular argument open | `get(_, scores)` |
| Transform a single value | `map(_ * 2)` |
| Explain the units | `map(\|seconds\| seconds * 1000)` |
| Name the pieces of a pair | `map(\|[x, y]\| x * y)` |
| Select fields by name | `map(\|#{name, score}\| [name, score])` |

Each free placeholder in an expression takes a distinct argument. `_ * _`
multiplies **two** inputs. Write `|n| n * n` to square one. A bare hole
in a call such as `get(_, scores)` reserves a position in that call.

In *Sonar Sweep* (2021, day 1), two adjacent windows of three readings
share their middle two readings. Comparing the outgoing reading with the
incoming one gives the same answer as comparing the sums.

```santa
let increases = |gap, depths| {
  zip(depths, skip(gap, depths)) |> count(|[before, after]| after > before)
}

let depths = [199, 200, 208, 210, 200, 207, 240, 269, 260, 263]

[increases(1, depths), increases(3, depths)]
```

The result is `[7, 5]`. Destructuring explains the direction of the comparison
at the point where the pair arrives. Use `_` for a piece you mean to ignore
and a rest binding for the part you want to keep.

Keep short callbacks inside the call. If a local calculation needs several
lines, a trailing lambda gives its body room.

```santa
["2x3x4", "1x1x10"]
  |> map |line| {
    let [length, width, height] = ints(line)
    length * width * height
  }
  |> sum
```

This returns `34`. A trailing lambda after a call appends an argument.
Check the argument order before using that spelling. For example,
`map(xs) |x| { x * 2 }` supplies `xs` first, whereas `map` expects the
function first. In the pipeline above, `map` receives the callback first
and waits for the data. Keep parentheses or a block around a pipeline
that belongs **inside** the callback.

## 5. Extract a calculation when its name helps

In *I Was Told There Would Be No Math* (2015, day 2), each box needs paper
and ribbon. Each calculation is used just once. Naming them lets us read
both answers without holding the geometry in our heads.

```santa
input: read("aoc://2015/2")

let boxes = lines >> map(ints)
let volume = fold(1, *)

let paper = |[l, w, h]| {
  let sides = [l * w, w * h, h * l]
  2 * sum(sides) + min(sides)
}

let ribbon = |dimensions| {
  let [a, b] = dimensions |> sort(<) |> take(2)

  2 * (a + b) + volume(dimensions)
}

part_one: boxes(input) |> map(paper) |> sum

part_two: boxes(input) |> map(ribbon) |> sum

test: {
  input: "2x3x4\n1x1x10"
  part_one: 101
  part_two: 48
}
```

The definition of `volume` is just a multiplication fold. Look for a
combination of ordinary public operations before inventing a special case.
A short calculation such as `2 * (a + b)` can stay where it is used.

Use `snake_case` for names and a final `?` for predicates such as `even?`.
Keep short names local to a familiar formula. A longer-lived binding
deserves a name that describes what it holds. Group related definitions
together and separate distinct steps with a blank line.

## 6. Make the cases easy to scan

Use `match` when the shape of the data tells you which operation to
perform. Keep one arm per line and expand only the bodies that need the
space. Let the cases read in the order they are tried.

```santa
let score = |value| match value {
  Integer(n) { n }
  String(s) { int(s) ?? 0 }
  List(items) {
    let scores = map(score, items)
    sum(scores)
  }
  _ { 0 }
}

score([40, "2", nil])
```

This returns `42`. The final arm deliberately makes every other value worth
zero. When a missing case should be an error, choose that behaviour
explicitly. Use a guard for an extra condition on a matched value, and an
ordinary `if` for a simple choice between two expressions.

When a function requires a single type, put that requirement in its
parameter. Use a pattern for the parts you need and `require` for an
additional constraint.

```santa
let scale = |Integer(n), [x, y]| {
  require(n >= 0, "Domain")
  [n * x, n * y]
}

scale(3, [4, 5])
```

This returns `[12, 15]`. Passing `false` for `n` raises `Type`. A second
argument that cannot be unpacked by position raises `Pattern`. The
checks happen when both arguments are supplied.

Pay attention to absence. `??` supplies a fallback only for `nil`. A valid
`false` or `0` survives. When taking a sequence apart, an element containing
`nil` is still an element.

```santa
let first_or = |fallback, xs| match uncons(xs) {
  [head, _] { head }
  nil { fallback }
}

[first_or(9, [nil]), first_or(9, []), false ?? true]
```

This returns `[nil, 9, false]`. The two patterns make the difference visible
without a type query or a count of the entire input.

## Learn from complete solutions

In [Parabolic Reflector Dish](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/examples/advent-of-code/dish.santa),
`tilt(true)` packs each row towards its start. Naming the two directions
lets a reader follow a spin without remembering what the flag means.
Each direction reuses the results for rows it has already seen. Transposition brings the columns into the same representation.

```santa
let west = tilt(true)
let east = tilt(false)
let north = transpose >> west >> transpose
let south = transpose >> east >> transpose
let spin = north >> west >> south >> east
```

The [worked puzzles](https://github.com/eddmann/santa-lang/tree/d529d6b6f7134ecd65fc063f99e48723281a31d9/examples/advent-of-code) also show when to use a
local predicate, carry state through a fold, or change the direction of a
search. Each file includes sample input and expected answers.

## Before sharing a solution

Read the parts aloud, then read the helper names. Check that an open range
has a consumer that can finish. Try a small fixture that distinguishes the
right answer from a plausible wrong one. Leave a comment where a reader
would otherwise have to rediscover an insight, such as the overlapping
windows in Sonar Sweep.

For exact whitespace, wrapping, punctuation and file handling, follow
[Formatting Santa](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/formatting.md). The [design principles](https://github.com/eddmann/santa-lang/blob/d529d6b6f7134ecd65fc063f99e48723281a31d9/language/philosophy.md)
explain how the same approach applies to the standard library.
