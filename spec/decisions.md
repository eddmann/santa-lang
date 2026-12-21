# santa-lang 2.0 decision record

The original 43 decision numbers and [eight areas for RC1](#release-candidate-1) remain stable. This record incorporates the later design and minimality reviews. The revised rules below supersede earlier choices, including 04 and 06. The 76 case IDs below identify the original disputed observations in [the conformance suite](../conformance/). The [specification](../docs/lang.txt) defines their normative semantics.

## Numbers

- [x] 01 · Mixed Integer and Decimal addition, subtraction and multiplication (§5) — `num.mult`, `num.sub`, `check.mul`, `check.mixnegative`
- [x] 02 · Mixed division and floor semantics (§5) — `num.div`, `num.negmix`
- [x] 03 · Modulo by zero (§5) — `num.mod0`
- [x] 04 · Signed 64-bit overflow (§4.1) — `num.overflow`
  - Check ordinary Integer arithmetic and raise `Numeric` on overflow. Explicit bit operations retain signed 64-bit representations.
- [x] 05 · Right shift of a negative integer (§9.8) — `num.shift`
  - Use arithmetic right shift, preserving the sign. `bit_shift_right(-8, 2)` gives `-2`.
- [x] 06 · Integer parsing of whitespace, numeric prefixes and decimal strings (§9.1) — `num.intprefix`, `num.intspace`, `check.intdec`
  - Trim surrounding whitespace, then accept only an optional sign and a full string of ASCII digits in range. Return nil on failure, including `"12xyz"` and `"12.7"`.
- [x] 07 · Numeric promotion in sum (§9.5) — `agg.mixed`, `agg.reverse`
  - Return Decimal if any element is Decimal, regardless of order. Otherwise return Integer, including 0 for empty input.
- [x] 08 · Nonnumeric elements in sum (§9.5) — `check.nonnumeric`
  - Raise a runtime error if any element is nonnumeric.

## Equality and collections

- [x] 09 · Equality across types and set membership (§4.3) — `num.eq`, `num.booleq`, `dict.numeric`
  - Keep equality type-sensitive, including in sets and dictionary keys. `1`, `1.0` and `true` are distinct.
- [x] 10 · Equality of ranges with identical or equivalent bounds (§4.3) — `range.eq`, `more.noteq`
  - Compare start, bound, step and inclusivity. `1..3` and `1..=2` are unequal even though they enumerate the same values.
- [x] 11 · Duplicate dictionary keys in literals and conversion (§4.2) — `dict.dup`, `more.convert`
  - The last occurrence wins in literals and when building a dictionary from pairs.
- [x] 12 · Present nil versus missing key in update_d (§9.2) — `dict.default`
  - Apply the default only to absent keys. Pass an explicitly stored nil to the updater.
- [x] 13 · Spread in set literals (§4.2) — `col.setspread`
  - Accept spread of finite iterables in sets and deduplicate by normal set equality.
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
- [x] 19 · Optional index arguments to list mappers (§7.3) — `fn.index`
  - List map passes the value and, when requested, its zero-based index. A unary callback receives one argument.
- [x] 20 · Scope of implicit placeholder expressions (§7.1) — `fn.complex`, `fn.predicate`
  - Lift the whole operator expression inside one argument. Each free underscore introduces a distinct parameter from left to right. Keep positional holes in calls. `_ % 2 == 1` means `|x| x % 2 == 1`.
- [x] 21 · Trailing lambda boundary before a pipeline (§3.2) — `check.trailing`
  - An unbraced trailing lambda ends before the next outer pipeline. Use braces or parentheses to keep a pipeline inside the lambda.
- [x] 22 · Newline before else (§3.1) — `check.nl`
  - Allow a newline before the associated else.

## Patterns and destructuring

- [x] 23 · Missing and surplus items in let and parameter destructuring (§6.2) — `match.short`, `match.long`, `more.param`
  - For let and parameter patterns, fill missing positions with nil and ignore surplus items unless captured by rest. Match arms still require exact length without rest.
- [x] 24 · Duplicate names within one pattern (§3.2) — `match.repeat`
  - Reject repeated binding names in one pattern. Repeated wildcards are fine. To require equality, use a guard.
- [x] 25 · Descending range patterns (§6.2) — `match.down`
  - Match the same values the range would enumerate. `4..2` matches 4 and 3.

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
  - Return a LazySequence for filter_map on ranges and lazy inputs. Preserve any known finite upper bound.
- [x] 33 · Independent traversal of a lazy value (§8) — `lazy.twice`
  - Every traversal starts at the beginning with an independent cursor.
- [x] 34 · Choosing zero items in combinations (§9.7) — `lazy.zero`
  - Choosing zero items produces exactly one empty choice, so collecting the result yields `[[]]`.
- [x] 35 · Finite lazy input to count, scan and join (§8.1, 9.4, 9.9) — `lazy.count`, `lazy.scan`, `lazy.join`
  - Accept known finite lazy inputs for count, scan and join. Return Integer, seed-inclusive List and String respectively.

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

## Revised RC1 design record

The earlier RC1 revision is preserved at `1d4305643ca08f13d2766f4b4b703c535b30596c`. The following points record the 33 review recommendations independently of the historical audit numbering.

- **01–03 · Numbers.** Checked signed 64-bit arithmetic, nil for failed text and out-of-range numeric conversion, and demand-driven Numeric errors on open range exhaustion. Unsupported input tags still raise Type. See `numbers.*`.
- **04 · Stepping.** `by(n, xs)` samples in traversal order. It works on sequences, including descending and open ranges. No new range operator.
- **05–07 · Functions.** Ordinary `let` supports mutual recursion. An unresolved name may capture a later function in the same lexical body. An early read raises `Name`. Visible bindings keep their identity. Proper tail calls include mutual calls. Only an explicit positional parameter requests metadata. Rest alone never requests an index. See `calls.*`.
- **08–11 · Syntax and data.** Dictionary patterns with aliases, nesting and remainder capture. Lazy right-associative `??`, tighter composition than piping, insertion order and existing brace rules. See `patterns.*`, `presence.*` and `order.*`. Successful binding requires a non-nil subject in if-let. Mapped selection preserves falsey non-nil results.
- **12 · Generation.** `unfold(seed, f)` ends on nil and separates the emitted item from the next state.
- **13–18 · Collections.** Boolean sort predicates mean strictly before. Use `sort(>)` to request descending numbers. String take, skip and chunk use profile units. A range or lazy input makes zip lazy. A range or lazy outer source makes flat_map lazy, with an unknown result bound unless the outer bound is zero. Vector dimensions must agree. See `streams.*` and `strings.*`.
- **19–22 · Scope.** Keep `fold_s` because Break bypasses the projection and every state requires validation. Keep signed inclusive `range` and eager-fallback `update_d`. Only `by` and `unfold` join the original 71. Other additions are deferred.
- **23–28 · Implementation.** The [reference library](../stdlib/README.md) defines 64 functions in Santa with nine public services. §8.3 specifies common capabilities. Native optimizations preserve the public contracts. The suite provides language, runtime, library, runner and CLI groups.
- **29–33 · Packaging.** Preserve Runner, Embedded and CLI profiles, include design principles and publish this as revised RC1. Results from different revisions must identify their source.

## Release candidate 1

The following choices complete the language definition alongside decisions 01–43. The original numbers and 76 audit IDs are unchanged. The last column lists representative conformance cases.

| Area | Agreed behaviour | Cases |
| --- | --- | --- |
| Source and grammar (§§2–3) | Decode UTF-8 with an optional leading BOM. Count one-based scalar positions. Allow a single underscore between digits. Braces denote a Set unless the context requires a block or the contents form a statement body. A semicolon can force a block. | `rc.bom`, `rc.braces`, `reject.number` |
| Numeric behaviour (§§4–5, 9.8) | Core uses finite binary64. Reject nonfinite results, collapse signed zero, keep a fractional digit on Decimal output and compare mixed magnitudes exactly. Modulo requires Integers. Shift counts must be 0–63. Open ranges raise Numeric only when the next requested term would overflow. | `rc.zeros`, `rc.wrap`, `rc.bounded`, `edge.bigcmp`, `reject.badshift` |
| Equality and traversal (§§4, 8) | Functions and lazy sequences compare by identity. Sets and dictionaries iterate in insertion order. Replacement preserves position. Keys and values stay aligned. A negative position on finite lazy input uses one traversal. | `edge.identity`, `edge.stream`, `rc.alignment`, `rc.negative` |
| Bindings and calls (§§6–7) | Let-bound lambdas and directly memoized lambdas can recurse. Forward function references use the same let syntax and preserve sequential initialization. Missing nested Lists fail binding. Supply metadata only on positional demand. Break exits the nearest active breakable traversal. All tail calls require bounded stack growth. | `more.fib`, `rc.nested`, `rc.break`, `fn.tail` |
| Standard library (§9) | Core memo entries persist. Sort is stable with observable pairwise merge order and a strict before predicate. Reject negative counts and zero chunk sizes. Cycling empty input ends immediately. Union and intersection accept multiple collections or a List of collections. Empty replacement patterns use unit boundaries. Zip pulls left to right. | `rc.comparisons`, `rc.zip`, `rc.replace`, `library.cycle`, `library.union` |
| Unicode and regex (§§2, 4, 9.9–9.10) | Pin Unicode 15.1.0, with no implicit normalization and locale-independent casing. Apply the specified portable regex subset. Reject lookaround, backreferences and malformed patterns. Advance one scalar after an empty match. | `rc.ahead`, `rc.behind`, `rc.advance`, `reject.regex`, `edge.no_normalize` |
| Runner and CLI (§§10–11, 13) | Complete setup and input before isolating parts. Allow test-local helpers, run only asserted parts and accept an empty suite. Preserve structured JSON, standardize values and error codes, and use JSON Patch for streaming. | `fixture.snapshot`, `fixture.helpers`, `fixture.subset`, `fixture.empty`, `host.streamerror` |
| Embedded (§§12–13) | Use binary32, scalar String units, bounded memoization (default 256) and no regex. Report resource exhaustion explicitly. Preserve other Core behaviour. | `num.precision`, `text.family`, `rc.replace`, `rc.ahead` |
