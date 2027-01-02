## From a tree to a value

For `2 + 3 * 4`, the scanner finds five tokens. The parser puts the multiplication on the right side of the addition. Each branch is an ordinary Santa List with a tag that tells the evaluator what to do.

```santa
["binary", "+", ["value", 2], ["binary", "*", ["value", 3], ["value", 4]]]
```

The evaluator needs the value of each branch before it can add them. The product is `12`, so the expression returns `14`. The [compiler](../compiler/) reads the same tree and generates WebAssembly instead.

A function needs more than a tree. In **A captured cell**, the two calls to `bump` share a [location in memory]({{repo}}/blob/main/reference/interpreter/environment.santa). Both refer to the same `n`, so the second call sees the first call’s change.

## Who runs the library?

**Run** uses the host’s library. **Use library source** starts with 11 public services and evaluates the other 72 functions from [standard.santa](../../standard.santa) in the interpreter. Both routes produce `220` for **Even squares**. On the second route the interpreter also executes the definitions of `filter`, `map`, `take` and `sum`.

The editor handles single-file Core programs. The [playground](../../playground/#project=imports) supports imports, puzzle sections and tests.

## Run the interpreter on itself

In a Linux checkout, Dancer can run an interpreter that reads a second copy of its own source. The inner copy then evaluates the example. All three commands after setup print `42`.

```sh
make build IMPL=dancer
export SANTA="$PWD/implementations/dancer/target/release/santa"
example=examples/fundamentals/double.santa
reference/interpreter/run --walk "$example"
reference/interpreter/run --stdlib "$example"
reference/interpreter/run --self "$example"
```

`make verify-interpreter` checks the interpreter against Core in both library modes and the Runner fixtures. The [host guide]({{repo}}/tree/main/reference/interpreter/) explains the limits of I/O and diagnostics.

[Architecture](../../interpreter-architecture.md) · [Bundled interpreter](../../interpreter.santa) · [Puzzle Runner](../../runner.santa)
