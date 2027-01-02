## Follow a pipeline

`let` names a value. Here `double` is a function, and the bars around `x` mark its parameter. Read the next line from left to right.

- `1..=6` counts from 1 through 6.
- `|> map(double)` passes that range to [map](../library/#fn-map), which doubles each number.
- `|> sum` adds the results. The script returns its last value, **42**.

Replace `sum` with `list` to see the six doubles. For a shorter version, try `map(_ * 2)`. The placeholder `_` stands for each number.

[Open the original](../playground/#example=double.santa) · [Compare the Sleigh dialect](sleigh/#double) · [Look inside the engines](../inside/#trace)

## Functions that return functions

`scale(3)` returns a function that remembers its factor. Applying it to each number gives 3, 6 and 9, which add up to **18**.

```santa
let scale = |factor| |x| x * factor
let triple = scale(3)
[1, 2, 3] |> map(triple) |> sum
```

## Partial application and composition

Calling `fold(1, *)` leaves one argument open for the collection. The operator `>>` combines functions into a new one.

{{pipeline.santa}}

`parse` splits the lines and keeps successful integer conversions. The question mark drops out, so `product` multiplies 2, 3 and 7 to get **42**.

## Values and bindings

[assoc](../library/#fn-assoc) returns an updated Dictionary. Ada still has two gifts in the original and five in the new one.

{{collections.santa}}

Bindings are fixed unless you use `let mut`. Integers have arbitrary precision. Mixing an Integer and a Decimal in addition produces a Decimal.

A List preserves order. A Set keeps distinct members in insertion order. Both work with sequence functions, as do Strings.

{{groups.santa}}

Here `join` separates whole characters, including the flag. The Set drops the repeated 3 before `chunk` groups the values into pairs.

## Patterns and guards

A pattern can bind several values at once. The first arm below matches pairs with positive scores. The fallback returns `nil`, so `filter_map` skips Lin.

{{patterns.santa}}

A typed parameter like `|Integer(n)|` rejects `false` with a `Type` error. A failed binding like `let [x] = 42` raises `Pattern`. In `match` and `if let`, a mismatch lets you try another branch.

Zero, `false`, `nil` and empty concrete collections and strings are falsey. Ranges and lazy sequences are truthy. Use `??` to supply a fallback only for `nil`.

## Lazy sequences

The range `1..` has no end. [take](../library/#fn-take) collects just five even squares, so `sum` can finish. The answer is **220**.

{{squares.santa}}

[unfold](../library/#fn-unfold) builds a sequence from a starting state. Each call returns an item and the next state.

{{fibonacci.santa}}

Returning `nil` ends the sequence. Returning `[nil, next]` emits a value and continues. Use `let [first, ..rest] = xs` to read a prefix and keep a lazy tail.

## Recursion

A named binding lets a function call itself. Functions in the same body can also call each other once both bindings exist.

{{recursion.santa}}

The greatest common divisor is **21**. When recursive calls repeat the same work, [memoize](../library/#fn-memoize) can cache their results. Here it counts routes up a staircase with one or two steps per move.

{{memo.santa}}

## Share code between files

Every file starts with the standard library. An imported file supplies its last value. In `math.santa`, return a Dictionary containing `double`.

```text
let double = _ * 2
#{double}
```

In `main.santa`, destructure that Dictionary to recover the function.

```text
let #{double} = import "./math.santa"
1..=6 |> map(double) |> sum
```

[Edit both files](../playground/#project=imports). Paths are relative to the importing file. Santa checks every file up front and runs each imported module once, on first use.

## Run locally

The default engine is [Dancer](../inside/dancer/). On Linux, install Git, Make, Python 3.10+, Rust 1.85.1 or newer, Cargo, a C compiler, pkg-config and development headers for libcurl, OpenSSL and zlib. From an existing checkout, start at `make build`.

```sh
git clone {{repo}}.git
cd santa-lang
git checkout {{revision}}
make build
./santa examples/fundamentals/double.santa
./santa -t examples/advent-of-code/floors.santa
```

The first program prints **42**. The second command runs a puzzle test. [Write a puzzle solution](../advent-of-code/) or [check and format a file](../tinsel/).
