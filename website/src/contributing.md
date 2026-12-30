Start with the [repository]({{repo}}) and the [design principles](../philosophy/). A small failing example makes a good first contribution.

## Add an example

Start with a short file in `examples/fundamentals/`. Add its expected result to `examples/answers.json` and its title and purpose to `website/src/patterns.json`. Run `make examples IMPL=dancer` to check the result and `make serve` to preview the Examples page.

## Check a change

```sh
make check-spec
make test IMPL=dancer
make smoke IMPL=dancer
make conformance IMPL=dancer
```

## Build another implementation

Begin with the [grammar](../grammar.ebnf) and [implementation guide]({{repo}}/tree/main/language). Implement Core, then the puzzle Runner and command line. Load the [Santa standard library](../standard.santa) and implement the 11 public services. The [catalog](../catalog.json) lists the accepted argument shapes.

The [conformance suite]({{repo}}/tree/main/conformance) can run independently of any of the existing implementations.

## Check a language rule

Try the program in [Prancer](../inside/santa-in-santa/) and inspect the syntax tree. Compare the rule with the [executable Lean model](../inside/lean/). The two projects share a parser, so test changes to the grammar against the production engines too.

From a Linux checkout with Dancer built and Lean installed, run `make check-prancer check-lean`. Use `make verify-prancer verify-lean` to compare Prancer against Core and Runner and Lean against the single-file Core profile.
