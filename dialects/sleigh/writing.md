# Writing Sleigh

Choose the spelling that makes the next step easiest to see. The examples
here and in [the puzzle collection](examples/) use Santa's ordinary standard
library. The [specification](specification.md) defines what each form means.

## Put the data first

A pipeline reads in the order of execution. Name the transformation if it
describes a reusable idea. Give the seed and each operation their own place.

```lisp
(let calories (>> (split "\n\n") (map (>> ints sum))))

(part_one: (|> (calories input) max))

(part_two:
  (|> (calories input)
    (sort >)
    (take 3)
    sum))
```

Use `>>` to build a function and `|>` to apply a sequence of functions to
a particular input. Prefer `sum` as a stage. `(sum)` invokes a function
without arguments. Reserve nested calls for small expressions with a single
obvious reading, such as `(+ 1 (size xs))`.

## Let the shape explain the work

```lisp
(let advance
  (fn [[x y] [dx dy]]
    [(+ x dx) (+ y dy)]))

(let move (advance _ [1 0]))
(move [3 7])
```

The outer brackets name two parameters. The inner brackets destructure each
one. Use an ordinary function when you need a variable twice. For example,
`(fn [n] (* n n))` squares a number while `(* _ _)` multiplies two numbers.
Use `call` only when you mean an ordinary application of a special head or
operator, especially when a partial application should capture an effect now.

Use a typed parameter for a required input shape. Use `if-let` to try a
single shape and `match` when several shapes give different answers.
When a sequence might be empty, inspect the pair returned by `uncons`.
This preserves the distinction between an absent element and a present nil.

```lisp
(let describe
  (fn [xs]
    (match (uncons xs)
      (nil "empty")
      ([nil _] "starts with nil")
      ([_ _] "has a value"))))
```

## Keep production and consumption separate

```lisp
(let fibonacci
  (unfold [0 1]
    (fn [[a b]] [a [b (+ a b)]])))

(|> fibonacci
  (filter (== (% _ 2) 0))
  (take 5))
```

Here the producer never decides how much work to do. The consumer asks
for five even values. Use `into` at a boundary that needs a concrete
collection, such as a resulting Set. Keep the intermediate steps lazy.

## Prefer functions until syntax matters

A function is enough for eager value transformations. Use a macro when
a function would force an argument too early, obscure a binding or require
a thunk at every call site. Keep the expansion easy to picture.

```lisp
(macro folding [[acc seed] [item xs] ..body]
  `(fold ,seed (fn [,acc ,item] ,@body) ,xs))

(folding [total 0] [n [1 2 3]]
  (if (> n 2) (break total))
  (+ total n))
```

The caller supplies the two names used in the body. `fold` still
controls iteration and `break`. Each comma inserts one piece of syntax.
If a computation should happen once, bind its result once in the
template. Every extra insertion could repeat an effect.

See [frequency calibration](examples/macros/aoc2018_day01.sleigh) for
this loop, [submarine commands](examples/macros/aoc2021_day02.sleigh)
for a local vocabulary of rules and [Hot Springs](examples/macros/aoc2023_day12.sleigh)
for early returns in memoized recursion.

## Read further

Start with [calorie counting](examples/aoc2022_day01.sleigh), then follow
[state transitions](examples/aoc2021_day02.sleigh) and
[memoized recursion](examples/aoc2023_day12.sleigh). Compare the
[implementation of the library](stdlib/standard.sleigh) with its
[Santa source](../../stdlib/standard.santa). Both rely on the same public
operations.

## Share code at the phase that uses it

Return a function or Dictionary from a runtime module and bind the result
of `import`. Use `import_macros` for syntax that controls which forms run.
Keep a macro library free of runtime initialization. Prefer quotation for
a fixed template. Use `syntax_form` when the caller supplies the shape.
Pass the offending argument to `syntax_error` so the author sees where
to fix it. Use `syntax_site` when the invocation as a whole is wrong.

See the [module example](examples/modules/main.sleigh) and its
[syntax library](examples/modules/syntax/forms.sleigh).
