# Inside Tinsel

Tinsel is one Rust workspace with two source tools. No crate depends on
an engine's parser or evaluator. Every engine forwards the command and
arguments to one native binary. Browsers load one WebAssembly module.

| Crate | Responsibility |
| --- | --- |
| [diagnostics](crates/diagnostics/src/lib.rs) | Source locations, errors, findings and reports |
| [syntax](crates/syntax/src/lib.rs) | Lossless lexing and parsing for both tools |
| [fmt](crates/fmt/src/lib.rs) | Canonical layout and structural verification |
| [analysis](crates/analysis/src/lib.rs) | Scopes, patterns, inferred types and library call rules |
| [check](crates/check/src/lib.rs) | Parse source, report findings and encode each file as JSON |
| [cli](crates/cli/src/main.rs) | Dispatch, filesystem access, output and exit codes |
| [wasm](crates/wasm/src/lib.rs) | UTF-8 buffers for in-browser formatting and checking |

The [checker](CHECKING.md) walks the parsed tree without reprinting it. Analysis
uses the library catalog embedded at build time. The formatter follows this path.

```text
UTF-8 bytes
  → tokens, exact spelling and trivia
  → concrete syntax tree
  → measured document and layout plan
  → candidate bytes
  → scan and parse again
  → compare structure, tokens and comments
  → check that layout is stable
  → stdout, report, or per-file replacement
```

## Reading a file

[lexer.rs](crates/syntax/src/lexer.rs) borrows slices of the input. Offsets retain the
gaps between tokens. The token following each gap records significant
break opportunities, blank lines and ordered comments, including whether
a comment trailed code. EOF carries any final comments. A string remains
one indivisible token even across physical line endings. The lexer checks
escapes and numeric spellings without rewriting literals.

[parser.rs](crates/syntax/src/parser.rs) implements the [grammar](../../language/grammar.ebnf)
with recursive descent and precedence climbing. Each node keeps a token
interval, a kind and ordered children. A chain of operators at one
precedence is stored in order with association fixed by the grammar.
Groups and trailing calls remain explicit. The parser carries three
context flags through expressions.

- In a Body, a significant newline ends a complete item.
- Before a required block, a brace can terminate the preceding subject.
- In an unbraced trailing callback, an outer pipe ends the callback.

A brace always opens a block. Sets and Dictionaries begin with the tokens
`#[` and `#{`, so the first token of a construct decides how to read it.

The parser checks bindings, rest positions, keys and pattern tags.
Name lookup, evaluating a section and deciding what a registered host may
do with it are outside the formatter. Recursive parser nesting and chains
of postfix or range nodes have protective limits of 384. A limit failure
produces a diagnostic.

## Checking multiple files

The checker resolves import paths with a native reader or a browser file
map. It visits the dependency graph in source order before checking values,
rejecting cycles, unresolved imports and sections in dependencies. The
resolver limits nesting to 64 modules. The formatter only parses the source
it receives.

Each file has a separate interval in the analysis token array. Byte offsets
remain local to the file. This lets an imported function retain its syntax
and lexical environment when a caller in another file supplies arguments.
The analyzer keeps the inferred final type and findings of each module, and
uses the same Dictionary field inference for local and imported values.

## Scopes and branches

Analysis copies an environment for every closure and every branch.
[scope.rs](crates/analysis/src/scope.rs) keeps one in a persistent balanced tree, so
a copy shares everything and a binding replaces one path. Memory grows with the
source, not with the square of the number of functions. A binding that a Body
declares later is visible only to closures created in that Body.

[flow.rs](crates/analysis/src/flow.rs) splits each condition into the facts for its
two sides. A side without facts cannot happen, so its branch is skipped. For
the side on which several operands could have decided `&&` or `||`, only what
they agree on is kept. Facts concern the variables of one scope, so a condition
says nothing about a name that it also declares. An operand or `else if` that
may be skipped gets a scope of its own, and each name it declares joins the
enclosing one with the old and the new value. A `return` or `break` marks control as gone until the
branch or function ends.

[words.rs](crates/analysis/src/words.rs) phrases types, arguments and unknown
names as the engines do. It reads the argument types from the same catalog that
the analysis uses. Every Syntax error names the token at its position, so the
parser reports only where it stopped. Similar names are looked up for each
unknown one, until a file with thousands of them has used up a million
comparisons.

## Choosing breaks

[printer.rs](crates/fmt/src/printer.rs) first builds a measured document tree. Each
group has a flat alternative and a construct-specific broken layout. The
flat measurement counts Unicode scalars and saturates above the width.
An explicit trailing comma, an internal comment, a multiline string or
a mandatory break can rule out a flat group. The second pass chooses
breaks from the outside in. It reserves space for following punctuation
and measures child groups at the columns they actually occupy.

For example, in `map(f, [1, 2,])` the list's final comma forces the list
open. This expands the call and gives it a final comma too. In
`map(f, [1, 2])` both alternatives fit on one line.

Each token has a layout slot for preceding whitespace, indentation and
normalised punctuation. The emitter walks the original token stream once,
using these slots to restore comments and copy string bytes verbatim.

Separators move to the end of the preceding item. A blank line on either side
of one therefore belongs to the next item, and one next to an operator to the
line that the operator or its operand starts. Any other blank line has no place
in a broken layout and must not cause one. Of two comments around a comma, only
the first can stay at the end of the line.

## Refusing an unsafe replacement

[lib.rs](crates/fmt/src/lib.rs) reparses every proposed result, including print and
check mode. [verify.rs](crates/fmt/src/verify.rs) compares node kinds, child order and
token intervals numbered by non-separator tokens. This permits a trailing
comma or statement separator to change only when item boundaries and all
other structure survive. It compares token spellings, then checks each
comment's anchor, placement and normalised content. A second rendering
must match the candidate byte for byte. A refusal points at the source token
where the results part.

These checks share Tinsel's parser. Two independent ones catch an error common
to both parses. [engines.rs](crates/fmt/tests/engines.rs) includes Rudolph's parser
in the ordinary tests. Over the conformance sources and random programs in
awkward layouts, both must accept the same ones, and the formatted text must
have the same tree. [tests/corpus.py](tests/corpus.py) can also compile a small
[Cupid adapter](tests/compare.ml) and compare the OCaml trees before and after
layout. Both ignore source positions and keep the remaining data, including
captured names and argument order.

## Host boundary

[main.rs](crates/cli/src/main.rs) dispatches to [fmt](crates/cli/src/fmt.rs) and [check](crates/cli/src/check.rs) for argument parsing, file traversal, diagnostics
and exit statuses. [diff.rs](crates/cli/src/diff.rs) computes line matches with a
linear-space longest-common-subsequence split and prints unified hunks.
The worst-case diff takes quadratic time in the line counts. Other modes
do not compute a diff.

Write mode creates a temporary file beside the original, writes verified
bytes, preserves the owner and permissions, syncs and closes it, then checks
that the original still matches the bytes read. A same-directory rename commits
the replacement. This gives per-file atomicity. It provides no directory
transaction or locking against concurrent editors. A rename needs no permission
on the file itself and would detach other hard links, so write mode refuses a
file it could not write to, one with several links and one whose owner it
cannot preserve. Access control lists and extended attributes are not copied.

A failure to write stdout ends the run with status 2 and one line on stderr.
