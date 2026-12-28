# santa-lang 2.0 decision record

The 43 original decision numbers remain stable. See the [seven language areas](#language-areas) for additional implementation rules. This record incorporates the later design and minimality reviews. The revised rules below supersede earlier choices, including 04, 06, 12, 19 and 35. The 76 case IDs below identify the original disputed observations in [the conformance suite](../conformance/). The [specification](../language/specification.md) defines their normative semantics.

## Numbers

- [x] 01 · Mixed Integer and Decimal addition, subtraction and multiplication (§5) — `num.mult`, `num.sub`, `check.mul`, `check.mixnegative`
- [x] 02 · Mixed division and floor semantics (§5) — `num.div`, `num.negmix`
- [x] 03 · Modulo by zero (§5) — `num.mod0`
- [x] 04 · Integer precision beyond signed 64-bit (§4.1) — `num.overflow`
  - Integers and range terms have arbitrary precision. Bit operations have infinite sign extension.
- [x] 05 · Right shift of a negative integer (§9.8) — `num.shift`
  - Use arithmetic right shift, preserving the sign. `bit_shift_right(-8, 2)` gives `-2`.
- [x] 06 · Integer parsing of whitespace, numeric prefixes and decimal strings (§9.1) — `num.intprefix`, `num.intspace`, `check.intdec`
  - Trim surrounding whitespace, then accept only an optional sign and a full string of ASCII digits of any magnitude. Return nil on failure, including `"12xyz"` and `"12.7"`.
- [x] 07 · Numeric promotion in sum (§9.5) — `agg.mixed`, `agg.reverse`
  - Return Decimal if any element is Decimal, regardless of order. Otherwise return Integer, including 0 for empty input.
- [x] 08 · Nonnumeric elements in sum (§9.5) — `check.nonnumeric`
  - Raise a runtime error if any element is nonnumeric.

## Equality and collections

- [x] 09 · Equality across types and set membership (§4.3) — `num.eq`, `num.booleq`, `dict.numeric`
  - Keep equality type-sensitive, including in sets and dictionary keys. `1`, `1.0` and `true` are distinct.
- [x] 10 · Equality of ranges with identical or equivalent bounds (§4.3) — `range.eq`, `more.noteq`
  - Compare start, endpoint or absence, and inclusivity. Direction follows from the endpoints. `1..3` and `1..=2` are unequal even though they enumerate the same values.
- [x] 11 · Duplicate dictionary keys in literals and conversion (§4.2) — `dict.dup`, `more.convert`
  - The last occurrence wins in literals and when building a dictionary from pairs.
- [x] 12 · Present nil versus missing key (§9.2) — `dict.default`
  - Use `includes?(d, k)` for presence. `update` passes nil for both cases. Use `??` when both should receive the same default.
- [x] 13 · Spread in set literals (§4.2) — `col.setspread`
  - Expand iterables in sets until End and deduplicate by normal set equality.
- [x] 14 · Empty input to any? and all? (§9.4) — `agg.any`, `agg.all`
  - On empty input, `any?` returns false and `all?` returns true.

## Bindings and closures

- [x] 15 · Shadowing in the same scope and resolution in the initializer (§6.1) — `scope.shadow`, `check.hidden`, `check.shadow`
  - Allow repeated let declarations. Each creates a new binding. An initializer such as `let x = x + 1` reads the previous x.
- [x] 16 · Which binding a closure retains after shadowing (§6.1) — `scope.capture`, `more.closureargs`
  - Capture the binding visible at definition. Later shadowing leaves it intact. Mutation of that same binding remains visible.
- [x] 17 · Value of assignment (§6.1) — `scope.rebind`
  - An assignment evaluates to the assigned value.

## Functions and syntax

- [x] 18 · Extra arguments to a fixed-arity function (§7.2) — `fn.extra`
  - Reject excess arguments in direct fixed-arity calls. Rest parameters explicitly accept extras.
- [x] 19 · Explicit positions in list mapping (§7.3) — `fn.index`
  - Map calls f(value). For zero-based positions use `zip(0.., xs)` with a pair pattern. For dictionary entries use `seq(d)`.
- [x] 20 · Scope of implicit placeholder expressions (§7.1) — `fn.complex`, `fn.predicate`
  - Lift the whole operator expression inside one argument. Each free underscore introduces a distinct parameter from left to right. Keep positional holes in calls. `_ % 2 == 1` means `|x| x % 2 == 1`.
- [x] 21 · Trailing lambda boundary before a pipeline (§3.2) — `check.trailing`
  - An unbraced trailing lambda ends before the next outer pipeline. Use braces or parentheses to keep a pipeline inside the lambda.
- [x] 22 · Newline before else (§3.1) — `check.nl`
  - Allow a newline before the associated else.

### Statement layout and minus (§§3.1–3.2)

Outside delimiters a complete condition ends at its line break, so a missing
block is reported where it was expected. Parentheses let a condition span
lines. A match guard already sits inside the match braces and needs none. See
`syntax.subjectOperatorBreak`, `syntax.subjectGroupedBreak` and `syntax.guardBreak`.

A minus before parentheses negates unless they hold arguments. The commas of a
lambda such as `|a, x|` belong to its parameters, so a parenthesized pipeline that
ends in a lambda is still negated. See `syntax.minusTrailing` and
`syntax.minusSpread`. After an open range `||` can only be a disjunction,
because no range ends in a function. See `syntax.openRangeOr`.

### Nested calls (§7.2)

A recursive search is an ordinary puzzle solution, so every CLI supports 1,024
nested user calls. Library calls between them do not use up that allowance.
Hosts with a small fixed stack, such as browsers, may stop earlier. See
`recursion.direct` and `recursion.sort`.

## Patterns and destructuring

- [x] 23 · Missing and surplus items in let and parameter destructuring (§6.2) — `match.short`, `match.long`, `more.param`
  - For let and parameter patterns, fill missing positions with nil and ignore surplus items unless captured by rest. Match arms still require exact length without rest.
- [x] 24 · Duplicate names within one pattern (§3.2) — `match.repeat`
  - Reject repeated binding names in one pattern. Repeated wildcards are fine. To require equality, use a guard.
- [x] 25 · Descending range patterns (§6.2) — `match.down`
  - Match the same values the range would enumerate. `4..2` matches 4 and 3.

### Mandatory tag checks (§6.2)

A failed explicit tag in a required binding raises `Type`, including when
nested. A structural mismatch raises `Pattern`. This lets a library
function express a single accepted type in its parameter without changing
its public error or when partial application checks that argument. See
`tags.mismatch`, `tags.parameter`, `tags.innerStructure` and `tags.firstShape`.
The conditional forms keep their ordinary fallback behaviour.

## Indexing and slices

- [x] 26 · Negative slice bounds, inclusive ends and strings (§8.2) — `idx.negstart`, `idx.negend`, `idx.negneg`, `idx.string`, `more.index`
  - Normalize negative positions relative to length, then include a closed endpoint. Apply the same rule to lists and strings, counting graphemes for core strings.
- [x] 27 · Out-of-bounds clipping and empty slices (§8.2) — `idx.clip`, `idx.empty`
  - Clip bounds to the collection. A slice entirely outside it yields an empty value of the same kind.
- [x] 28 · Reversed slice bounds (§8.2) — `idx.down`
  - If the normalized end precedes the start, return an empty slice. Use reverse for backward traversal.
- [x] 29 · Negative indexing of bounded ranges (§8.2) — `idx.range`
  - Allow negative indexing on bounded ranges. `get(-1, 1..5)` returns 4.

## Lazy sequences and ranges

- [x] 30 · Truthiness of an empty range (§4.3) — `bool.range`
  - All ranges are truthy, even `2..2`, consistent with lazy sequences.
- [x] 31 · Preserving ranges through skip and rest (§9.6) — `range.skip`, `range.rest`
  - Preserve BoundedRange for skip and rest on bounded syntax ranges, including empty results.
- [x] 32 · Result type and laziness of filter_map (§9.3) — `lazy.filtermap`
  - Return a LazySequence for filter_map on ranges and lazy inputs. Preserve demand order.
- [x] 33 · Independent traversal of a lazy value (§8) — `lazy.twice`
  - Every traversal starts at the beginning with an independent cursor.
- [x] 34 · Choosing zero items in combinations (§9.7) — `lazy.zero`
  - Choosing zero items produces exactly one empty choice, so collecting the result yields `[[]]`.
- [x] 35 · Finite lazy input to count, scan and join (§8.1, 9.4, 9.9) — `lazy.count`, `lazy.scan`, `lazy.join`
  - Accept lazy inputs for count, scan and join. Return Integer, seed-inclusive LazySequence and String respectively. Scan is also productive on open sources.

## Text and regular expressions

- [x] 36 · Line delimiters, CRLF and terminal newlines (§9.9) — `text.end`, `text.crlf`, `check.crlf`, `check.lines`, `more.lines`
  - Recognize LF and CRLF, preserve interior blank lines and discard the synthetic final field after a terminal newline. Empty text yields []. This also revises the related text.empty example.
- [x] 37 · Trailing empty fields in split (§9.9) — `text.sep`
  - Keep trailing empty fields when splitting on a nonempty literal separator.
- [x] 38 · Literal or regex replacement (§9.9) — `text.replace`
  - Replace every non-overlapping literal occurrence. A dot matches just a dot.
- [x] 39 · Optional capture groups that did not participate (§9.9) — `text.re_opt`, `check.optional`, `more.capture`
  - Preserve group positions. Use nil for an absent optional group and an empty string for a group that matched empty text.
- [x] 40 · Unicode character classes in regular expressions (§9.10) — `text.re_unicode`
  - Use Unicode-aware regex classes in the core. The word class `\w` matches é.

## Advent of Code runner

- [x] 41 · Input-free tests and skipping slow fixtures (§10.3) — `runner.testfail`, `runner.testslow`
  - Allow tests without input when the part needs none. Skip slow tests before evaluating their fixtures unless explicitly included.
- [x] 42 · Sharing mutable state between puzzle parts (§10.2) — `runner.scope`
  - Give both parts the same input and independent mutable state, including captured bindings. Running one part cannot change the other's answer.
- [x] 43 · Expectations for a missing solution part (§10.1) — `runner.testmiss`
  - Reject a test expecting a missing part as an invalid section with exit code 2. Never report a passing test with zero assertions.

### Diagnostics across files and sections (§11.3)

A position means little without its file, so a diagnostic names the imported file
it points into. Loading a module is part of evaluating the import and adds no
frame. See `imports.calleeFrames` and `imports.nestedFrames`. When a source has
several section errors, report the earliest, as in every other static phase. See
`runner.emptyTestFirst`.

## Agreed wording

### 01 · Numeric promotion for addition, subtraction and multiplication

For numeric operands of `+`, `-` and `*`, if either operand is a Decimal, convert any Integer operand to Decimal before computing and return a Decimal. Two Integer operands produce an Integer. Operand order does not affect type selection.

```santa
1 + 2.5       // 3.5
2.5 + 1       // 3.5
3 * 1.5       // 4.5
type(2 * 1.5) // "Decimal"
2 - 3         // -1
```

This also changes the control case `num.coerce`. Division and aggregation are separate decisions.

### 02 · Division

For a nonzero divisor, dividing two Integers returns the quotient rounded toward negative infinity as an Integer. If either operand is a Decimal, promote any Integer operand to Decimal before dividing and return a Decimal, even when the quotient is a whole number.

```santa
7 / 2            // 3
-7 / 2           // -4
7 / 2.0          // 3.5
7.0 / 2          // 3.5
type(-5 / 2.5)   // "Decimal"
```

### 03 · Modulo by zero

Evaluating `x % 0` raises a runtime error. This applies equally to a literal zero and to a divisor that evaluates to zero.

## Santa 2.0 design

The 43 audit decisions above retain the original 76 probe IDs. A probe exercises the current contract and can have a revised program or expected observation.

- **Numbers.** Arbitrary-precision Integer, signed bit operations, finite Decimal and exact mixed comparisons. Test `numbers.` and `num.`.
- **Expression syntax.** Lazy right-associative `??`, composition tighter than piping, dictionary patterns and ordinary let-bound mutual recursion. Closures capture visible locations. Early access to a later function raises Name.
- **Patterns.** Exact tag tests refine existing patterns. Brackets accept Lists, ranges and lazy sequences. Binding tolerates missing slots. Match tests length and shares observed positions. A suffix after Rest reads through End. Test `tags.`, `sequence.` and `positions.`.
- **Collections.** Preserve concrete shapes and order. `seq` requests a lazy view. Dictionary enumeration yields pairs while map preserves keys. Use `zip(0.., xs)` for explicit positions. Callbacks follow ordinary application, including partial results.
- **Demand.** Take is eager and limit is lazy. Scan and chunk are lazy on ranges and streams. Unfold emits nil through a pair. Whole traversals read to End. See `lengths.`, `demand.`, `streams.` and `traversal.`.
- **Composition.** Replace `fold_s` with fold and explicit projection when appropriate. Apply the projection only when the result has the expected shape, including a possible Break payload. Replace `update_d` with update and a nil fallback or explicit key presence. Both former names are available to programs.
- **Library.** The 84 names comprise 71 ordinary Santa definitions and 13 public services. `number?`, `collection?`, `positional?` and `sequence?` are ordinary functions that classify values without traversing them. User code can use the same traversal, construction, validation and Break facilities. The eleven binary operators remain callable. The profiles are Core, Runner and CLI.

## Sequence model

* **Two operations (§§7–8).** Construct a producer with `unfold(seed, step)` and request one element with `uncons(xs)`. Keep the callable capacity rules in P3. The fixed maximum for unfold is now two, including holes. No bounds propagate through transformations.
* **Demand (§§8–9).** A terminating producer may be consumed by any applicable operation. A consuming operation may diverge. This allows a finite result from nested flat_map to flow directly into dict, combinations or min. No preflight calls or callback replay are necessary. See `demand.grid`, `demand.nested` and `demand.suffix`.
* **Effects (§9.6–7).** Zip stops at the first End, preserving earlier pulls in that row. Skip and by can consume the discarded tail while finding End. Test `streams.ziporder`, `runtime.dropped` and `traversal.stride`.
* **Library (§9).** Remove `bound` and `Unbounded`. Express lazy truncation with `limit` and tag validation with `iterable?`. Neither needs a new service. See `demand.limit_entries`, `demand.no_overpull` and `demand.tags`.

## Implementation review

P1–P9 identify the nine clarifications independently of the original decision numbers. Each entry links the rule to distinguishing cases.

- **P1 · Braces (§3).** Apply Body line rules at the brace's own depth before suppressing newlines. An unfinished operator continues the expression. A comma continues an item list across a newline. See `audit.braces`, `audit.bracesComma`, `audit.bracesInfix`.
- **P2 · Placeholder scope (§7.1).** The initial input belongs to the enclosing expression. Each following pipeline stage has independent placeholder scope. See `audit.pipelineInput`, `audit.pipelineStages`, `audit.returnLift`.
- **P3 · Callable shape (§7.2).** Count holes toward maximum arity before returning a partial. Preserve remaining capacity through partial application, composition and memoization. See `audit.holeCap`, `audit.partialWrapped`, `audit.capMemoPartial`.
- **P4 · Keys (§4).** Check literal keys for hashability before evaluating their values. Keep the first equal representative and its position when replacing a value. See `audit.keyOrder`, `audit.firstKey`, `audit.firstMerge`.
- **P5 · Aggregation (§9.5).** Compare each min/max item before the next pull. Keep the first tie and propagate Break. For sum validate items during traversal before choosing the numeric mode. See `audit.maxOrder`, `audit.minBreak`, `audit.sumOrder`.
- **P6 · Range tails (§§4–5, 9.6).** Derive direction anew from the endpoints. Equal endpoints give +1, including singleton and exhausted tails. See `audit.rangeSingleton`, `audit.rangeTails`, `audit.rangeEnd`.
- **P7 · Identity (§§4.3, 10).** Snapshots preserve existing identities and isolate mutable state. Fresh allocations in different branches are distinct. See `audit.snapshot_closure`, `audit.snapshot_stream`, `audit.snapshot_newClosure`.
- **P8 · Puzzle tests (§10).** Give every section a local frame. Run each expectation before its solution on independent snapshots. Continue on mismatch and stop on error. See `audit.roleOrder`, `audit.fixtureFrame`, `audit.helperIsolation`.
- **P9 · Nested capture (§6.1).** Visible bindings win. Resolve remaining needs from the innermost eligible forward declaration outward, respecting intervening ordinary declarations. See `audit.dynamicForward`, `audit.forwardVisible`, `audit.forwardBlocked`, `audit.forwardConditional`, `audit.forwardBoth`.

## Language areas

The following choices complete the language definition alongside decisions 01–43. The original numbers and 76 audit IDs are unchanged. The last column lists representative conformance cases.

| Area | Agreed behaviour | Cases |
| --- | --- | --- |
| Source and grammar (§§2–3) | Decode UTF-8 with an optional leading BOM. Count one-based scalar positions. Allow a single underscore between digits. Braces denote a Set unless the context requires a block or the contents form a statement body. A semicolon can force a block. | `rc.bom`, `rc.braces`, `reject.number` |
| Numeric behaviour (§§4–5, 9.8) | Core uses arbitrary-precision Integers and finite binary64 Decimals. Reject nonfinite results, collapse signed zero, keep a fractional digit on Decimal output and compare mixed magnitudes exactly. Modulo requires Integers. Shift counts must be nonnegative. Open ranges continue across machine-word boundaries. | `rc.zeros`, `rc.wrap`, `rc.bounded`, `edge.bigcmp`, `reject.badshift` |
| Equality and traversal (§§4, 8) | Functions and lazy sequences compare by identity. Sets and dictionaries iterate in insertion order. Replacement preserves position. Keys and values stay aligned. A negative position on finite lazy input uses one traversal. | `edge.identity`, `edge.stream`, `rc.alignment`, `rc.negative` |
| Bindings and calls (§§6–7) | Let-bound lambdas and directly memoized lambdas can recurse. Forward function references use the same let syntax and preserve sequential initialization. Missing nested structures fail binding. Callback application follows the ordinary call rules. Break exits the nearest active breakable handler. All tail calls require bounded stack growth. | `more.fib`, `rc.nested`, `rc.break`, `fn.tail` |
| Standard library (§9) | Core memo entries persist. Sort is stable with observable pairwise merge order and a strict before predicate. Reject negative counts and zero chunk sizes. Cycling empty input ends immediately. Union and intersection accept multiple collections or a List of collections. Empty replacement patterns use unit boundaries. Zip pulls left to right. | `rc.comparisons`, `rc.zip`, `rc.replace`, `library.cycle`, `library.union` |
| Unicode and regex (§§2, 4, 9.9–9.10) | Pin Unicode 15.1.0, with no implicit normalization and locale-independent casing. Apply the specified portable regex subset. Reject lookaround, backreferences and malformed patterns. Advance one scalar after an empty match. | `rc.ahead`, `rc.behind`, `rc.advance`, `reject.regex`, `edge.no_normalize` |
| Runner and CLI (§§10–12) | Complete setup and input before isolating parts. Allow test-local helpers, run only asserted parts and accept an empty suite. Preserve structured JSON, standardize values and error codes, and use JSON Patch for streaming. | `fixture.snapshot`, `fixture.helpers`, `fixture.subset`, `fixture.empty`, `host.streamerror` |
