# Do a lot with a little

A Santa program should read like the solution to its puzzle. Use the same small set of ideas to write the solution and the library it calls.

```santa
let product = fold(1, *)
let parse = lines >> filter_map(int)
let solve = parse >> product
solve("2\n?\n3")
```

The initial value and multiplication operator leave one argument of `fold` open. That makes `product` an ordinary function. It composes with `parse` just as a handwritten function would.

## Before adding a feature

- Can a Santa program express it already? Try writing the library definition first.
- Does it compose with functions, partial application, pipelines and pattern matching?
- Which information survives? Check a missing element, a stored nil, false, zero and an empty collection separately.
- How much work is demanded? Check an empty input and the first item of an open sequence. Count callback invocations, including failures.
- Can independent runtimes implement and explain the same result? Write a small conformance case that distinguishes the plausible interpretations.

The [specification](specification.md#design-principles-informative) describes these principles and the numbered rules that decide behavior. [Past choices](decisions.md) include alternatives considered for numbers, functions and sequence traversal.
