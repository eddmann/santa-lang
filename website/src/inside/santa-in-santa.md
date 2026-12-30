## Learn by changing Prancer

[Building Santa in Santa](../prancer/) takes you through 15 working examples. [Change the precedence of addition](../prancer/precedence/) to make `2 + 3 * 4` give 20. Read the [implementation guide](../../implementations/prancer/) to run Prancer locally.

## Read a program in three steps

1. **Tokens** splits the text into names, numbers, operators and punctuation. The scanner also records source locations. The demo shows the words alone.
2. **Syntax tree** groups those words into expressions. Try `2 + 3 * 4`. Look for a multiplication inside the right side of the addition.
3. **Run** evaluates the tree in a fresh scope. The multiplication gives 12, so the whole expression returns 14.

For a closer look, choose **A captured cell**. Both calls to `bump` update the same location. The interpreter keeps a function’s lexical environment even after the function that created it has returned.

## Where the library comes from

**Run** makes the host’s library available to your program. **Use library source** starts the guest program with just the 11 public services, then evaluates all 72 definitions from [standard.santa](../../standard.santa). Choose **Even squares** and compare the answers. The second path runs [filter](../../library/#fn-filter), [map](../../library/#fn-map), [take](../../library/#fn-take) and [sum](../../library/#fn-sum) through the interpreter itself.

Both paths use Dancer for the interpreter’s own operations. This editor runs single-file Core scripts. Use the [playground](../../playground/#project=imports) for imports, Runner sections and tests.

## Run the interpreter on itself

From a Linux checkout with [Dancer](../../implementations/dancer/) built, ask the interpreter to read its own source. The inner interpreter then runs the even-squares example. Both routes below return `220`.

```sh
export SANTA="$PWD/implementations/dancer/target/release/santa"
example=examples/fundamentals/squares.santa
implementations/prancer/run --self "$example"
implementations/prancer/run --stdlib "$example"
```

## Inspect the reference

Explore [the parser](../../prancer/parser.santa), [module loader](../../prancer/modules.santa) and [tree walker](../../prancer/evaluator.santa). Download [the bundled interpreter](../../interpreter.santa) or [the Runner](../../runner.santa). Look for `parse_as`, `evaluate` and `isolated` to see how the interpreter builds trees, evaluates expressions and restores state between tests.

Run `make check-prancer` for examples and `make verify-prancer` for both Core modes and the Runner fixtures. The [reference guide]({{repo}}/tree/main/implementations/prancer) explains the host dependency and the limits of guest diagnostics. The [specification](../../specification/) defines the language when implementations disagree.
