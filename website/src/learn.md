The [tree on the homepage](../) turns a range of numbers into rows of stars. Here we’ll start with the same range and turn it into a single answer. Use **Try in playground** under any example to change it and run it yourself.

## Follow a pipeline

A script returns its last value. The range `1..=6` includes 6. Pass those numbers to [map](../library/#fn-map) with the pipe `|>`. On the homepage the function makes a row of stars. Here it doubles each number.

{{double.santa}}

Use `let` to give the function a name. The bars in `|x|` enclose its parameter. The last pipe hands the doubled numbers to [sum](../library/#fn-sum), which returns **42**. Replace `sum` with `list` to see all six numbers.

Try the shorter form `1..=6 |> map(_ * 2) |> sum`. The placeholder `_` stands for the number that map supplies. [Follow the named version through nine engines and an interpreter written in Santa](../inside/#trace).

### Try the Sleigh dialect

[Write the same pipeline in Sleigh](sleigh/). Compare both spellings side by side, then use a macro to turn two tables of submarine commands into a [puzzle solution](sleigh/#dive).

## Functions that return functions

A function can keep a value from its surroundings. Here the function returned by `scale(3)` remembers the factor 3.

```santa
let scale = |factor| |x| x * factor
let triple = scale(3)
[1, 2, 3] |> map(triple) |> sum
```

This gives `18`. The shorter expression `_ * 3` creates the same one-argument operation.

## Partial application and composition

Give a function fewer arguments and you get a function waiting for the rest. The operator `>>` connects two functions. Here, `filter_map` discards failed integer conversions and `fold` multiplies the remaining numbers.

{{pipeline.santa}}

The result is `42`. Change the question mark to zero and the result becomes zero.

## Values and bindings

A Dictionary maps keys to values. Use [assoc](../library/#fn-assoc) to give Ada five gifts while keeping the original counts.

{{collections.santa}}

The result is `[2, 5]`. Use `let mut` if a name needs to be reassigned. A List keeps its order. A Set keeps distinct items. Integers have arbitrary precision. Adding a Decimal to an Integer gives a Decimal.

Zero, `false`, `nil` and empty concrete collections and strings are falsey. Ranges and lazy sequences are always truthy. The operator `??` supplies a fallback only for `nil`.

Both [join](../library/#fn-join) and [chunk](../library/#fn-chunk) work on sequences. Join puts a separator between the visible characters in text. Chunk groups the distinct members of a Set in their first-insertion order.

{{groups.santa}}

## Patterns and guards

A pattern can bind several values at once. Match arms run in order. A guard narrows the cases accepted by an arm.

{{patterns.santa}}

Type patterns such as `List(items)` check a value and bind it. Destructure a prefix with `let [first, ..rest] = xs`. The remaining tail can stay lazy.

Use a typed parameter when a function accepts one type. In `let double = |Integer(n)| n * 2`, calling `double(false)` raises `Type`. A failed structural binding such as `let [x] = 42` raises `Pattern`. In `match` and `if let`, a mismatch lets you try an alternative.

## Lazy sequences

An open range such as `1..` has no last element. `take` collects a finite prefix. `limit` leaves that prefix lazy. Place a limit before operations that need the end, such as `sum`.

{{squares.santa}}

Use `seq` to request a lazy view of a concrete collection. `uncons` reads one item and its tail. `unfold` creates the next item and state from the current state.

{{fibonacci.santa}}

Returning `nil` from the step ends the sequence. Returning `[nil, next]` emits a real nil value and continues.

## Recursion

Bind a closure to a name to call it recursively. Functions in the same body can refer to each other after both bindings have been initialized.

{{recursion.santa}}

This computes the greatest common divisor, `21`. When repeated calls have the same result, `memoize` can cache them. The [standard library](../library/#fn-memoize) covers its key rules. Here each call counts paths up a staircase when you can climb one or two steps at a time.

{{memo.santa}}

## Share code between files

Every file starts with the whole standard library. To share your own function, make it part of the last value in a file. Save the following as `math.santa`.

```text
let double = _ * 2
#{double}
```

In `main.santa`, ordinary dictionary destructuring gives that function a local name.

```text
let #{double} = import "./math.santa"
1..=6 |> map(double) |> sum
```

The result is **42**. Paths start at the file doing the importing. Santa checks all the files up front, then runs a module the first time it’s used. Importing it again in the same execution gives you the same value. [Edit both files in the playground](../playground/#project=imports).

## Write an interpreter

You now know enough to start [Interpreting Santa](../inside/interpreter/). Use the same functions and patterns to turn text into a syntax tree, run a program and eventually interpret the interpreter itself. Then try [Compiling Santa](../inside/compiler/) to generate WebAssembly from the same syntax trees.

## Put it together

[Writing Santa](../writing/) shows how to name a transformation and choose a callback. [Solve the first puzzle](../advent-of-code/) and use [Tinsel](../tinsel/) to format and check your own code. The [formatting guide](../formatting/) explains each layout rule.
