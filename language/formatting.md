# Formatting Santa

**santa-lang 2.0 · Canonical source layout and Tinsel command specification**

This is the contract for a conforming Santa 2.0 formatter and the
`tinsel` command. The Rust implementation lives in `tooling/tinsel/` in
the monorepo.

[Writing Santa](writing.md) explains the first six decisions for authors.
This document specifies decisions 7–20. The [language specification](specification.md),
especially §§2–3 and 7, determines which program the author wrote. Santa
Core, Runner and CLI conformance impose no house style on input programs.

[Source](#7-source-and-width) · [Spacing](#8-token-spacing) ·
[Grouping](#9-blank-lines-and-grouping) · [Collections](#10-collections) ·
[Calls](#11-calls) · [Lambdas](#12-lambdas) ·
[Chains](#13-pipelines-and-composition) · [Conditionals](#14-conditionals) ·
[Patterns](#15-matches-and-patterns) · [Ranges](#16-ranges-and-indexing) ·
[Puzzles](#17-sections-and-tests) · [Comments](#18-comments-and-strings) ·
[Safety](#19-parentheses-separators-and-verification) · [CLI](#20-tinsel)

## Contract

The words **must**, **must not** and **may** specify requirements and
permissions. Layout rules below are requirements. Examples marked as input
illustrate changes. Other Santa listings show the target layout.

For accepted source `s`, let `F(s)` be the formatted file.

1. **Preservation.** Parsing `F(s)` must give the same program as parsing
   `s` under §19. Keep literal spellings, names, comments, explicit groups,
   statement boundaries, declaration order and callback syntax. Diagnostic
   locations in the resulting program refer to the new source positions.
2. **Idempotence.** `F(F(s))` must be byte-for-byte equal to `F(s)`.
3. **Determinism.** Given the same input bytes and formatter version, the
   output bytes are independent of host, locale, path, terminal and project
   or environment settings.

Formatting never evaluates a program. Source with unbound names, runtime
errors, open sequences or library definitions is eligible. Tinsel must
never fetch puzzle input, run tests, sort keys, reorder declarations,
introduce helpers, replace operators, turn calls into pipelines, rename
variables or translate one spelling of a callback into another.

Resolve competing rules in this order, highest priority first.

1. Preserve the program, literal bytes and comment attachment. Reject
   unsafe output under §19.
2. Honour mandatory breaks, explicit trailing commas and preserved groups.
3. Apply specific construct rules before the general width and spacing
   rules. Choose the compact form wherever the rules allow it and it fits.
4. Exceed the soft limit when there is no safe break.

## 7. Source and width

### Input and output

- Parse the complete UTF-8 program using the [grammar](grammar.ebnf) and
  the lexical, newline, disambiguation and static syntax rules of §§2–3
  of the language specification. Recognise section syntax without requiring
  a Runner invocation. Host-specific section validation belongs to the host.
- Accept one initial BOM as the language does. Emit UTF-8 without that BOM.
  Preserve Unicode scalar sequences without normalisation.
- Use LF for layout and two ASCII spaces per level. Start at level zero.
  Use no tabs for layout. Strip trailing spaces and tabs outside protected
  string content. Blank lines contain no spaces.
- Remove leading and trailing blank lines. End every file with exactly one
  layout LF, including an empty or whitespace-only input. Preserve all
  whitespace inside strings under §18.
- Aim for **88 columns**. Count one column per Unicode scalar, including
  tabs in preserved text, matching Santa's source columns. An 88-scalar
  line fits. Count indentation and punctuation. A line ending adds no width.

### Choosing a layout

A *flat* rendering keeps a construct on one line with canonical spaces.
A *broken* rendering uses the breaks specified for that construct. Ignore
original wrapping except for statement boundaries, comments, literals,
intentional blank lines and trailing commas.

1. Starting at the root, try the flat rendering of each construct including
   its children. A required break anywhere inside rules out that rendering.
   Measure from the current column, including fixed text that must follow
   on that line, such as a comma, closing delimiter or opening brace.
   Trailing comment text alone does not force a line to split.
2. When the flat rendering is unavailable or exceeds 88, use the broken
   form. Choose the enclosing break first, then lay out each child afresh
   at its actual indentation. A long call can therefore contain several
   short calls. A child's forced breaks always survive.
3. Attach opening delimiters to their introducers. Align a separate closing
   delimiter with the indentation of the owning line. Never pad to the
   column of the opening token. A continuation adds one level relative
   to the owning line unless a specific rule says otherwise.
4. Keep a binding prefix such as `let mut n =` with the start of a call,
   collection, block, lambda, `match` or `if`. Break a chain as in §13.
   For another value that cannot fit after its prefix but fits alone,
   break just after `=` and indent once. Apply the same rule after
   assignment `=`, a dictionary field colon, `return` or `break`.
   Section labels have their own rule in §17.
5. For a long ordinary binary expression, break first at the weakest
   precedence outside groups. Put each operator at that level at the end
   of the left operand's line and indent the next operand once relative to
   the first. Align subsequent peers. Recurse into operands as necessary.
   For `??` use leading operators with the same layout as `>>`.
   Keep unary operators with their operand. A named infix operator includes
   both grave accents.
6. Break a long parenthesised group just inside both parentheses, indenting
   the content once. Never add a comma to a group. For a construct without
   a safe break leave the line long. Never split a token, change the
   interpretation of a newline or add parentheses to manufacture a break.

A line ending with a complete expression can end a statement. In particular
do not move an infix minus to the start of a new line in a Body. Use
leading continuations only where the grammar allows them. If a discretionary break would
change the parse, keep those tokens together and continue with the next
available safe break.

## 8. Token spacing

Print `import` and its literal path on one line with one intervening space,
as in `let #{double} = import "./math.santa"`. Preserve the spelling of
the path. Formatting a file never resolves or executes its imports.

Use one space between words and on either side of assignment, arithmetic,
comparison, equality, logical, coalescing, pipe and composition operators.
Space the outside of a named infix operator and keep its name tight between
the grave accents. Operator values have no added padding of their own.

```santa
let plus = |a, b| a + b
let twice = |n| n `plus` n
let valid? = |n| n >= 0 && n < 100
let double = _ * 2
let largest = sort(>) >> get(0)

[twice(3), valid?(4), double(5), largest([8, 1]) ?? 0]
```

| Role | Rule | Examples |
| --- | --- | --- |
| Prefix | Tight after the operator | `-n`, `!valid?(n)` |
| Comma | Tight before, one space after on the same line | `[x, y]` |
| Colon | Tight before, one space after on the same line | `part_one: 42`, `#{key: value}` |
| Call and index | Tight to receiver and inside delimiters | `f(x)`, `grid[y][x]` |
| Group | Tight inside | `(a + b) * c` |
| Range, rest and spread | Tight to endpoints or following expression | `1..=n`, `[x, ..xs]` |
| Collection and pattern | Tight inside, including empty forms | `[1]`, `{x}`, `#{}` |
| Block | One inner space on each side when nonempty and flat | `if ok { x } else { y }` |
| Keyword | One space before operand, pattern or opening block | `let mut x = 0`, `return x` |
| Annotation | Tight after the marker | `@slow` |

If two tokens would merge or change role, insert the minimum separating
space even where the usual spacing is tight. Check `x? ?? fallback`,
adjacent lambda bars and unary minus versus a subtraction function.
Never split a compound token such as `#{` or `..=`.

## 9. Blank lines and grouping

A blank line is an empty physical line between nonblank lines. An attached
comment belongs to its declaration for grouping.

- Insert exactly one blank line between adjacent top-level items if either
  is a section or a multiline definition. Count rendered code lines,
  excluding attached comments. This includes multiline destructuring and
  multiline initialisers.
- Otherwise keep one intentional blank line between items if the source
  had one or more. Consecutive simple definitions can remain adjacent.
  Apply this preservation rule inside blocks too. Never infer grouping
  from names or dependencies.
- Remove leading and trailing blank lines inside delimiters. Collapse runs
  of blank lines to one. Retain intentional blank lines between entries,
  arms or stages by using a broken layout. Keep attached comments with the
  item they describe. See §18 for comment groups.
- An empty required block is `{}`. A block containing one short expression
  or transfer stays flat with inner spaces unless a specific rule forces
  expansion. A block with several items breaks after its opening brace
  and before its closing brace, with one item per line indented once.
  A required break inside a body expands the block. Keep the original
  braces even around a single expression.

## 10. Collections

Lists, sets and dictionaries share one rule. Keep the empty forms `[]`,
`{}` and `#{}`. Otherwise use a compact comma-separated form if it fits,
has no required break and has no trailing comma.

**A trailing comma requests expansion.** For example, the input
`let xs = [1, 2, 3,]` becomes

```santa
let xs = [
  1,
  2,
  3,
]
```

In an expanded collection break after the opening delimiter, indent one
level, put each element or entry on its own line and terminate **every**
item with a comma. Put the closing delimiter on its own line. Any following
outer punctuation belongs on that line. An expanded collection remains
expanded after later edits until its trailing comma is removed and it fits.

```santa
let moves = #{
  "north": [0, -1],
  "south": [0, 1],
  "east": [1, 0],
  "west": [-1, 0],
}

let axes = {"x", "y"}
```

Each child chooses its own layout. Retain dictionary shorthand, spreads,
duplicate entries and source order. An inner trailing comma directly
controls only its own collection. Its forced newline can in turn force
the enclosing collection to expand.

## 11. Calls

A call attaches directly to its callee. Write `f()`, `get(0, xs)` and
`fold(0, +, xs)`. Apply §10 to the argument list, including trailing
commas and the one-argument-per-line rule. Any multiline argument expands
the enclosing list. Never hang arguments under the opening parenthesis.

```santa
let double = _ * 2

map(
  double,
  [
    10,
    20,
    30,
  ],
)
```

A single argument is still an argument list. Preserve spreads, holes,
nested applications and the boundary between a call and its trailing
callback. That callback is outside the parenthesised list when measuring
which arguments force it to expand.

## 12. Lambdas

Use `||` for an empty parameter list and `|x, y|` for a nonempty one.
The empty spelling `| |` may collapse to `||` only in operand position
where it still opens a lambda. Preserve separate bars for a trailing
zero-parameter callback to avoid forming disjunction.
Keep the inner edges tight, put one space after the closing bar before a
same-line body and one before a trailing lambda. Separate adjacent closing
and opening bars where the tokens would otherwise merge. Preserve the
parameter forms, including patterns, wildcards and `..rest`.

Use the flat parameter list if it fits. If the parameters themselves
overflow, have a forced break or have a trailing comma, break after the
opening bar, indent one parameter per line with a final comma and align
the closing bar with the owning line. Empty lists never acquire a comma.

Keep a short expression after the parameter list. A block body keeps its
opening brace on that line and follows §9. For a long unbraced body, keep
a leading `if` or `match` with the parameters when its header fits. Otherwise
start the expression one level deeper on the next line, subject to §19.
Keep a trailing lambda on the same line as its callee or closing parenthesis
where required by statement boundaries.

```santa
let boxes = [[2, 3, 4], [1, 1, 10]]

boxes
  |> map |[l, w, h]| {
    let sides = [l * w, w * h, h * l]
    2 * sum(sides) + min(sides)
  }
  |> sum
```

Prefer short parenthesised callbacks and multiline trailing callbacks when
writing new code. **Never convert between them automatically.** Preserve
expression versus block bodies too. An unbraced trailing lambda stops at
an outer pipe. Composition can still belong to its body. A zero-argument
lambda following an expression needs the author's existing disambiguation
because `||` there is disjunction.

## 13. Pipelines and composition

A chain consists of consecutive operators of the same kind at one expression
level. Do not count operators inside a group, a callback body or another
stage's arguments as part of the enclosing chain. Follow the parsed tree.
Composition binds more tightly than a pipe.

- Keep one or two pipes inline when the expression fits at its current
  column and has no required break. With **two pipes**, break if the input
  or either stage contains an explicit lambda, including a trailing callback.
  A placeholder such as `_ * 2` alone does not trigger this rule.
  **Three or more pipes always break.**
- A composition stays inline if it fits, regardless of the number of
  `>>` operators. Break the whole chain when it does not fit.
- In a broken chain put the input or first function on its own line.
  Lead every continuation with `|>` or `>>`, then one space. Indent the
  operators one level beyond the first expression. Align peer stages.
- After an assignment or section label, break after `=` or `:` and indent
  the entire broken chain once. Use the same rule after a lambda's
  parameter list, a dictionary value's colon or a transfer keyword.
  Inside a delimited item or block the normal item indent already provides
  the base. Do not add a second base indent there.
- Lay out a multiline callback relative to its stage. Return to the stage
  indentation after its closing brace. Do not join stages across comments.
  If only the composition within a stage breaks, keep its first function
  after the pipe and indent its continuations once beyond that stage.

```santa
let totals = [6000, 4000, 11000, 24000, 10000]
let highest = totals |> max

let top_three =
  totals
    |> sort(>)
    |> take(3)
    |> sum

[highest, top_three]
```

A composition that exceeds the width follows the same shape.

```santa
let three_largest_positive_numbers =
  lines
    >> filter_map(int)
    >> filter(_ > 0)
    >> sort(>)
    >> take(3)

three_largest_positive_numbers("2\n-1\n7\n4\n9")
```

## 14. Conditionals

Keep a single `if` or `if let` and its optional `else` on one line if the
complete expression fits and every body can be flat. Keep braces on the
line of their condition and put `else` immediately after the closing brace
with one space on either side. Preserve explicit grouping.

If any branch breaks, expand every branch. Always expand an `else if`
chain, even when all bodies are short. Keep `} else if condition {` and
`} else {` together unless a comment intervenes. For a long condition,
break the condition according to its own expression rules. Keep the
opening brace on the final condition line. The body is one level deeper
than its branch header. Preserve the absence of an `else`.

```santa
let magnitude = |n| if n < 0 { -n } else { n }

let sign = |n| if n < 0 {
  -1
} else if n == 0 {
  0
} else {
  1
}

[magnitude(-3), sign(0)]
```

## 15. Matches and patterns

Keep `match`, the subject and the opening brace together when the subject
fits. Otherwise treat the subject as a continued expression and keep the
brace on its final line. An empty match is `match value {}`. For a nonempty
match, begin each arm on a new line indented once. The closing brace
aligns with the match's owning line. Print no commas between arms.
An arm is delimited by its block, so §10's trailing comma rule does not
apply to arm separators.

Print a pattern, an optional `if` guard and its opening brace with single
spaces. Apply §9 to each body independently. Keep a short arm compact.
Expand a long body or a body with more than one item. If a guard wraps,
keep `if` with the pattern and indent its continued condition once.
Do not pad short patterns to line up braces.

```santa
let score = |value| match value {
  Integer(n) if n > 0 { n }
  String(s) { int(s) ?? 0 }
  List(items) {
    let positive = filter(_ > 0, items)
    sum(positive)
  }
  _ { 0 }
}

score([-1, 40, 2])
```

Binding and matching patterns follow their corresponding collection layouts,
including trailing commas and independent nested layout. Keep shorthand
fields, explicit key spelling, tag names, negative signs, rest positions
and wildcards. A tag contains one pattern. Do not add an argument comma
to it. If necessary, break just inside the parentheses as for a group.

```santa
let person = #{"name": "Ada", "address": #{"city": "York"}, "age": 9}

let #{
  name,
  address: #{city},
  ..rest,
} = person

[name, city, rest["age"]]
```

## 16. Ranges and indexing

Keep `..` and `..=` tight to their endpoints in expressions and patterns.
Keep an open end open. Write `xs[0]`, `xs[1..]`, `xs[i + 1]` and
`grid[y][x]`. Keep arithmetic spacing within a bound. Preserve any
parentheses around a bound. Stepping uses an ordinary call to `by`.

A range operator is never a discretionary line break. In particular,
a line ending in `..` can finish a statement. For a long subscript break
inside the brackets as for grouping and leave the opening bracket attached
to its receiver. Never add a comma. For chained subscripts keep `][` tight.
Use the same token for rest and spread only in their original parsed roles.

```santa
let xs = [10, 20, 30, 40]
let start = 0
let last = 3

[xs[(start + 1)..last], xs[-1], take(3, 1..)]
```

## 17. Sections and tests

Print a section name followed immediately by `:`. Apply these rules to
top-level sections and nested test fields.

- A short expression follows one space after the colon. A multiline
  expression begins one level deeper on the next line. A pipeline follows
  §13 relative to that new base.
- For an existing block put `{` after one space on the label line. Use
  §9 for its contents. Never insert or remove the braces of a Suite.
- Always expand a nonempty `test` block. An empty one is `{}` (§9). Group
  simple fields on consecutive lines. Preserve one intentional internal
  blank line between groups, including test-local helpers. Keep the original
  field and section order.
- An attribute occupies its own line immediately above the section at the
  same indentation. Keep attached comments in source order. In the standard
  Runner, only `@slow` on `test` is valid.
- Separate top-level sections from their neighbours by exactly one blank
  line, placed before any attached comments or attribute.

```santa
input: [1, 2, 3]

part_one: input |> max

part_two: input |> map(_ * 2) |> sum

test: {
  input: [2, 5]
  part_one: 5
  part_two: 14
}

@slow
test: {
  input: 1..=1000
  part_two: 1001000
}
```

## 18. Comments and strings

### Comment attachment

Recognise `//` only outside a String. Preserve every comment, its order and
its relationship to the surrounding code. Never wrap prose, reindent
comment contents as code, convert an end-of-line comment to a standalone
comment or interpret a formatter directive.

- A comment after code on the same physical line is trailing. Keep it on
  the line of the preceding token with two spaces before `//`. Place a
  required comma or retained semicolon before a trailing comment on its
  item. Never put code after the comment on that line. When two
  comments claim one line, as on both sides of a comma, the second moves to
  its own line.
- A standalone comment belongs to the following item or continuation
  when there is no intervening blank line. Indent it like that item.
  A comment before a closing delimiter stays inside the delimiter, one
  level deeper than the opener. Keep a detached group between its original
  neighbours, with each separating run of blank lines reduced to one.
  Comments at EOF remain at EOF. A comment-only delimiter pair expands.
- For a nonempty comment without horizontal whitespace after `//`, insert
  one ASCII space. Leave a bare `//` bare. Preserve existing leading
  spaces beyond the first for indentation, diagrams and commented-out
  code. Replace a first tab after `//` with a space. Keep the remaining
  contents intact apart from trimming trailing spaces and tabs.
- A standalone comment between stages forces a broken chain. A comment
  between `}` and `else` takes priority over the same-line rule. A trailing
  comment on an argument before another argument forces the list to break.
  If punctuation and a comment originally occupy opposite sides of a
  newline, keep the comment attached to the same item.

```santa
let values = [
  2,  // First reading
  5,
  9,
]

values
  // Keep only the two largest readings
  |> sort(>)
  |> take(2)
  |> sum
```

### Strings

Copy each quoted token byte for byte, including quotes, escapes, tabs,
spaces at line ends, blank lines and the exact CR, LF or CRLF sequences.
Do not convert between escapes and literal newlines. Only the first line
receives layout indentation before its opening quote. Resume formatting
immediately after the closing quote. Never insert indentation, even before
a closing quote, while inside the token.

A multiline string forces enclosing groups to break, with one exception
for a directly introduced literal. Keep its opening quote beside a field
or binding prefix when the prefix and first physical line fit. This preserves
the familiar layout of puzzle diagrams. A single long unbreakable string
or comment may exceed the width.

```santa
part_one: input |> lines

test: {
  input: "    [D]
[N] [C]
[Z] [M] [P]
 1   2   3"
  part_one: ["    [D]", "[N] [C]", "[Z] [M] [P]", " 1   2   3"]
}
```

## 19. Parentheses, separators and verification

### Preserve the parse

Keep every explicit pair of grouping parentheses, even a redundant pair.
Grouping and calls remain distinct. Do not change a binding pattern to a
match pattern, a block to an expression, a dictionary shorthand to a key
pair, a placeholder to a lambda or a trailing callback to a parenthesised
one. A compact expression such as `(true || false) && false` would produce
a different answer if its parentheses were removed.

In a Body, separate consecutive items with a line break. Replace a separating semicolon with a
newline when the same items are still parsed. Remove empty and trailing
separators where safe. When a separator is required, retain one semicolon
attached to the preceding item before any trailing comment, then break
between items. Multiple separators never create additional items. Treat
an attribute and its section as a single item.

For example, input `let x = 10; let y = 20; (x + y);` becomes

```santa
let x = 10
let y = 20
(x + y)
```

An undecided brace in an expression can denote a Set or a Block. The
following four initialisers must keep their distinct parses.

```santa
let singleton = {1}
let block = { 1; }

let difference = {
  1
  -2
}

let set_of_difference = {1 - 2}

[singleton, block, difference, set_of_difference]
```

The result is `[{1}, 1, -2, {-1}]`. A newline before a closing brace does
not by itself establish a block. Retain the semicolon in `{ 1; }`.
An empty expression-position block forced by a separator must likewise
retain one separator, as in `{ ; }`. No such disambiguator is needed in a
required block or in a Suite that already parses as a block.

### Acceptance procedure

1. Decode and parse the whole source without recovery. Retain tokens,
   all explicit delimiters, separators, original line breaks, literal
   spellings, comment attachment and the chosen grammar alternatives.
   Reject lexical, grammar and static syntax failures without edits.
2. Render according to §§7–19. Resolve an ambiguous separator by testing
   the enclosing production in context. Choose the least punctuation
   allowed above that preserves the parse. Where more than one candidate is possible, try
   dropping separators from left to right, keeping each removal only if
   the enclosing parse survives. Do not infer safety from adjacent tokens
   alone.
3. **Reparse the complete candidate** before showing or writing it. Compare
   ordered syntax trees before optimisation or desugaring. Ignore locations,
   layout trivia, redundant separators, optional arm commas and list-ending
   commas only after confirming the same structure. Keep item boundaries,
   expression nesting, operator roles, ranges, patterns, argument grouping,
   holes, section suites, explicit parentheses and literal token bytes.
   Check comment order, attachment and permitted whitespace edits separately.
4. Require the candidate to be a fixed point under the same layout rules.
   If a safe, stable candidate cannot be produced, report a formatting
   error with no replacement. No source evaluation or sampling of program
   results can substitute for the parse comparison.

## 20. Tinsel

There is one style per formatter version. No configuration files, style
flags, editor settings, environment overrides, ignore files or comment
directives affect formatting. The command runs entirely offline. A 2.0
implementation belongs in `tooling/tinsel/` with its own lossless parser,
layout engine and formatter tests. It must be usable without installing a
Santa runtime.

### Invocation

```text
tinsel fmt
tinsel fmt [--] FILE
tinsel fmt (--check | --diff | --write) [--] PATH
tinsel fmt --help
tinsel fmt --version
```

`santa fmt` accepts the same arguments as `tinsel fmt`. For compatibility,
standalone Tinsel also accepts formatter inputs with `fmt` omitted. An initial
`check` selects static analysis. Use `tinsel fmt -- check` to format a file
named check. Root `tinsel --help` lists both commands.

Here parentheses and vertical bars describe alternatives. Select at most
one mode. Without a mode, omit the path to use stdin or give a single
regular file. The three explicit file modes accept one file or directory.
Use `--` to end option parsing before a path beginning with a hyphen.
An unknown flag, repeated or conflicting modes, extra arguments, missing
required paths or a directory in print mode are usage errors.

| Invocation | Standard output | Changes to source files |
| --- | --- | --- |
| `tinsel fmt` | Formatted stdin | None |
| `tinsel fmt solution.santa` | Formatted file | None |
| `tinsel fmt --check .` | One path per file that would change | None |
| `tinsel fmt --diff solution.santa` | Unified diff from original to formatted bytes | None |
| `tinsel fmt --write .` | Empty | Replace changed files only |
| `tinsel fmt --help` | Usage, modes, inputs and exit statuses | None |
| `tinsel fmt --version` | `tinsel VERSION` followed by LF | None |

The version is the formatter's own version. Help and version work without
reading source. Print mode returns only UTF-8 source, with no banners,
colour or diagnostics. Check and diff print nothing for unchanged files.
Diff uses `---` and `+++` file headers, three lines of context, no timestamps
and a missing-final-newline marker when applicable. Check and diff both
report differences with status 1.

### Files and failures

- For a directory, visit regular files whose names end in the exact suffix
  `.santa`, recursively. Include hidden paths. Do not follow symbolic links.
  A directly supplied path must itself be a regular file or directory.
  An explicit regular file need not have the extension. No matching files
  is a successful empty run.
- Visit files in ascending UTF-8 byte order of paths relative to the
  requested directory, using `/` as the path separator in reports. For a
  single file report the supplied path. Separate records with LF. Escape
  embedded backslashes, tabs, CR and LF in displayed names as `\\`, `\t`,
  `\r` and `\n`. Report a path that cannot be represented as UTF-8 as an error.
- Send diagnostics to stderr. Identify the file or `<stdin>`, the reason
  and, for source errors, the one-based line and column under language §2.
  Never emit a partial formatted program for a rejected input. Check valid
  files independently and report errors even if other files would change.
- In write mode, verify the entire candidate before replacing the original.
  Skip identical files. For a change, finish writing and closing a temporary
  file in the destination directory, preserve permission bits where
  supported and replace atomically. Fail safely if replacement cannot
  be guaranteed. Clean up temporary files on failure. Never truncate the
  original in place. Atomicity is per file. Earlier successful replacements
  remain valid if another file fails.

| Exit | Meaning |
| --- | --- |
| `0` | Successful print, write, help or version, or a clean check or diff |
| `1` | Check or diff found differences and there were no errors |
| `2` | Usage, decoding, syntax, verification, filesystem or other formatting error |

Status 2 takes precedence over 1. A successful write returns 0 even when
files changed. The check compares exact bytes, including final newline
and line endings.

## Formatter acceptance cases

A formatter suite should cover all grammar productions and the interactions
above. These examples specify expected output independently of a reindeer.
In this table, `⏎` represents one LF and `·` one space. Adjacent unmarked
spaces are literal. All cells include the final LF where present.

| Input | Required output |
| --- | --- |
| Empty input | `⏎` |
| `let n=1; n+2` | `let n = 1⏎n + 2⏎` |
| `let a={1;}` | `let a = { 1; }⏎` |
| `let a={1⏎-2}` | `let a = {⏎··1⏎··-2⏎}⏎` |
| `let xs=[1,2,]` | `let xs = [⏎··1,⏎··2,⏎]⏎` |
| `f(x,)` | `f(⏎··x,⏎)⏎` |
| `let v=(1+2)*3` | `let v = (1 + 2) * 3⏎` |
| `1//hello` | `1··// hello⏎` |
| `let x=1⏎⏎⏎let y=2` | `let x = 1⏎⏎let y = 2⏎` |

For every success check exact output, a second format pass, structural
equivalence, comment order and literal bytes. Include groups at 87, 88
and 89 columns, nested forced breaks, significant newlines after open
ranges, both spellings of callbacks, comments between stages and CRLF
inside strings. Exercise mixed invalid and valid directories, malformed
UTF-8, unreadable files and failed writes. Test that no code executes
even when the source contains `read`, `puts` or an unbounded traversal.

Use valid programs from the shared library, conformance corpus and puzzle
examples for broader coverage. Include the 159 Advent of Code
solutions when available without distributing private inputs. Keep invalid
syntax cases as rejection tests. Formatter results are independent of the
Core, Runner and CLI conformance counts.
