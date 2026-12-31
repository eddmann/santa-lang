# Why Santa works this way

The [specification](specification.md) says what Santa does. This guide explains why, one topic at a time. The rules follow from the [design principles](philosophy.md). Keep the language small, keep information until the program discards it, and let a reader predict what runs and when.

Section numbers point to the rule in the specification, which decides any disagreement. Names such as `num.div` are cases in the [conformance suite](../conformance/) that show the rule at work. Run one with `python3 conformance/run.py --match '^num[.]div$' -- ./santa`.

## Numbers

**Integers have no size limit (§4.1).** Puzzle answers often outgrow 64 bits, and a wrong answer that looks right is the worst outcome. Counts, indices, ranges and bit operations follow the same rule. A negative Integer behaves as if its sign extended forever, so shifting right keeps the sign.

```santa
9223372036854775807 + 1  // 9223372036854775808
bit_shift_right(-8, 2)  // -2
```

**A Decimal makes the result a Decimal (§5).** Integer and Decimal are separate types, and mixing them keeps the fractional one whatever the order. `sum` chooses the same way for the whole input, so one Decimal at the end is enough.

```santa
1 + 2.5  // 3.5
2 * 1.5  // 3.0
sum([1, 2.0])  // 3.0
```

**Integer division rounds down (§5).** Rounding toward negative infinity makes `/` and `%` agree on both sides of zero, which suits grids and clocks that wrap. With a Decimal operand the division is exact to the precision of a Decimal.

```santa
-7 / 2  // -4
-7 % 3  // 2
7 / 2.0  // 3.5
```

**Impossible arithmetic is an error (§§4.1, 5).** Dividing by zero, or leaving the range of a Decimal, stops the program. There is no infinity or not-a-number to spread through later results. Zero has one form, `0.0`.

**`int` reads a whole number or gives nil (§9.1).** It ignores surrounding whitespace, then expects the entire text to be a number. Text such as `"12xyz"` is more likely to be a parsing mistake than twelve. Use `ints` to pick numbers out of a sentence.

```santa
int(" 42 ")  // 42
int("12.7")  // nil
ints("move 3 to 7")  // [3, 7]
```

Cases: `num.mult`, `num.sub`, `num.coerce`, `num.div`, `num.negmix`, `num.mod0`, `num.overflow`, `num.shift`, `num.intprefix`, `num.intspace`, `check.mul`, `check.mixnegative`, `check.intdec`, `check.nonnumeric`, `agg.mixed`, `agg.reverse`, `rc.zeros`, `rc.wrap`, `rc.bounded`, `edge.bigcmp`, `reject.badshift`.

## Equality and collections

**Values of different types are never equal (§4.3).** `1`, `1.0` and `true` are three different values, also as Set members and Dictionary keys. Comparing order is a separate question, so `1 < 1.5` works. Two ranges are equal when they are written the same way, even though `1..3` and `1..=2` give the same items.

```santa
1 == 1.0  // false
#[1, 1.0, true]  // #[1, 1.0, true]
(1..3) == (1..=2)  // false
```

**Functions and lazy sequences compare by identity (§4.3).** Looking inside them would mean running them.

**Sets and Dictionaries remember insertion order (§4.2).** Iterating or printing one gives the same order on every engine. Writing to an existing key replaces the value and keeps its place, so the last value wins. Among equal keys, the first one stays.

```santa
#{"a": 1, "b": 2, "a": 3}  // #{"a": 3, "b": 2}
```

**A key is checked before its value runs (§4.2).** An unusable key such as a function fails at once, without evaluating a value that would be thrown away.

**A stored nil is different from a missing key (§9.2).** Lookup gives nil for both, because most programs want the same fallback. `includes?` tells them apart, and `update` passes nil for a missing key so that `??` can supply a starting value.

```santa
let d = #{"a": nil}
[d["a"], d["b"], includes?(d, "a"), includes?(d, "b")]  // [nil, nil, true, false]
```

Cases: `num.eq`, `num.booleq`, `dict.numeric`, `dict.dup`, `dict.default`, `range.eq`, `more.noteq`, `more.convert`, `col.setspread`, `edge.identity`, `edge.stream`, `rc.alignment`, `audit.keyOrder`, `audit.firstKey`, `audit.firstMerge`.

## Names and closures

**`let` always makes a new binding (§6.1).** Reusing a name is convenient when refining a value step by step. The right side sees the earlier binding, and a function keeps the one it was created with.

```santa
let x = 1
let f = || x
let x = x + 1
[f(), x]  // [1, 2]
```

**Assignment changes a `let mut` binding for everyone who holds it (§6.1).** Closures share the variable itself, so a counter works as expected. An assignment is an expression and gives the value assigned.

**Functions can call functions defined later (§6.1).** Two functions that call each other need no special syntax. The later one becomes usable when its own `let` runs, and calling it too early raises `Name`. If a visible binding already has that name, the function uses the visible one.

```santa
let even? = |n| if n == 0 { true } else { odd?(n - 1) }
let odd? = |n| if n == 0 { false } else { even?(n - 1) }
even?(10)  // true
```

A function passed straight to `memoize` can call itself through the memoized name, because that is how recursive solutions are written.

Cases: `scope.shadow`, `scope.capture`, `scope.rebind`, `check.hidden`, `check.shadow`, `more.closureargs`, `more.fib`, `audit.dynamicForward`, `audit.forwardVisible`, `audit.forwardBlocked`, `audit.forwardConditional`, `audit.forwardBoth`.

## Layout and syntax

**A line break ends a statement that is complete (§3.1).** Pipelines and compositions are the exception, since they read best with one stage per line. `|>`, `>>`, `??` and `else` can therefore begin a line.

```santa
[1, 2, 3, 4]
  |> filter(_ % 2 == 0)
  |> map(_ * 2)
  |> sum  // 12
```

The condition of an `if` and the subject of a `match` end at a line break too, so a missing block is reported where it belongs. Parentheses let a long condition span lines. A guard already sits inside the braces of its `match` and needs none.

**Each kind of bracket has one meaning (§3.2).** A brace always opens a block, and a block gives its last value. The three collections are `[1, 2]`, `#[1, 2]` and `#{"a": 1}`. The mark stands for hashing, which is how a Set finds its members and a Dictionary its keys.

```santa
let a = #[1, 2]

let b = {
  let n = 1
  n + 1
}

[a, b]  // [#[1, 2], 2]
```

**A pipeline ends an unbraced trailing lambda (§3.2).** Otherwise the next stage would silently become part of the lambda. Use braces or parentheses to keep a pipeline inside.

```santa
[1, 2, 3]
  |> map |x| x + 1
  |> sum  // 9
```

**A minus before parentheses negates (§3.2).** It calls the subtraction operator only when the parentheses hold arguments. The commas of a lambda such as `|a, x|` belong to its parameters.

```santa
-([1, 2, 3] |> fold(0) |a, x| a + x)  // -6
-(_, 1)(4)  // 3
```

After an open range, `||` can only mean "or", because no range ends in a function.

Cases: `check.trailing`, `check.nl`, `rc.braces`, `reject.number`, `audit.braces`, `audit.bracesComma`, `audit.bracesInfix`, `syntax.subjectOperatorBreak`, `syntax.subjectGroupedBreak`, `syntax.guardBreak`, `syntax.minusTrailing`, `syntax.minusSpread`, `syntax.openRangeOr`.

## Patterns

**`let` is forgiving and `match` is exact (§6.2).** Taking apart a value whose shape you know should be short, so `let` and parameters fill missing positions with nil and ignore extra ones. A `match` arm chooses between shapes, so it needs every position and key to be there.

```santa
let [a, b] = [1]

let shape = match [1] {
  [_, _] { "pair" }
  [_] { "single" }
}

[a, b, shape]  // [1, nil, "single"]
```

**A tag checks the type where the value arrives (§6.2).** `Integer(n)` in a parameter raises `Type` for anything else, so a function can state what it accepts without a separate check. A value of the wrong shape raises `Pattern`. In `match` and `if let` either one simply moves on.

**A name appears once in a pattern (§3.2).** Repeating it could mean "equal" or "last one wins". Use a guard to compare. A range pattern accepts the values the range would produce, so `4..2` matches 4 and 3.

**Arms share what they have read (§6.2).** Matching a lazy sequence reads each item once, however many arms look at it, so effects and work do not depend on the number of arms.

Cases: `match.short`, `match.long`, `match.repeat`, `match.down`, `more.param`, `rc.nested`, `tags.mismatch`, `tags.parameter`, `tags.innerStructure`, `tags.firstShape`.

## Functions and calls

**Every call follows one rule (§7.2).** Too few arguments give a function that waits for the rest. Too many are an error, which catches a misplaced argument early. A function with a rest parameter accepts any number. Operators, library functions, compositions and memoized functions all behave this way.

```santa
let add = |a, b| a + b
[add(1)(2), map(add(10), [1, 2])]  // [3, [11, 12]]
```

**A callback receives the item and nothing else (§7.3).** No hidden index or key is passed, so any function of one argument fits. Ask for positions when you need them.

```santa
zip(0.., ["a", "b"])
  |> map(|[i, x]| x * (i + 1))
  |> list  // ["a", "bb"]
```

**A placeholder covers the expression around it (§7.1).** `_ % 2 == 1` is one function, and each `_` is a new parameter, read from left to right. Every stage of a pipeline has its own. As a complete argument, `_` leaves that position open instead.

```santa
[1, 2, 3] |> filter(_ % 2 == 1)  // [1, 3]
```

**Calls in tail position use no stack (§7.2).** A loop written as a function can run for as long as it needs. Other calls can nest at least 1,024 deep on every command line, because a recursive search is an ordinary puzzle solution. Library calls, compositions and lazy stages in between do not use up that allowance. Hosts with a small fixed stack, such as browsers, may stop earlier.

**`break` leaves the nearest reduction (§§6.3, 9.4).** `fold`, `reduce`, `each` and `scan` can stop early with an answer. `breakable` gives your own functions the same ability.

```santa
fold(0, |a, x| if a > 10 { break a } else { a + x }, 1..)  // 15
```

Cases: `fn.extra`, `fn.index`, `fn.complex`, `fn.predicate`, `fn.tail`, `rc.break`, `recursion.direct`, `recursion.sort`, `recursion.stages`, `audit.holeCap`, `audit.partialWrapped`, `audit.capMemoPartial`, `audit.pipelineInput`, `audit.pipelineStages`, `audit.returnLift`.

## Sequences

**Two operations describe every sequence (§8).** `uncons` takes one item from a sequence and `unfold` builds a sequence one item at a time. The rest of the library is written with them, and so can yours be. Each step returns a pair, which lets a sequence contain nil without ending.

```santa
unfold([0, 1], |[a, b]| [a, [b, a + b]]) |> take(6)  // [0, 1, 1, 2, 3, 5]
```

**The consumer decides how much runs (§8.1).** Nothing is produced until something asks, and asking for three items never computes a fourth. A sequence does not need to say how long it is. An operation that needs the end, such as `size`, reads until it finds one and will not finish on an endless sequence.

```santa
1..
  |> map(_ * 2)
  |> filter(_ % 3 == 0)
  |> take(2)  // [6, 12]
```

**A result keeps the shape of its input (§9.3).** Mapping a List gives a List and mapping a range gives a lazy sequence. A Dictionary keeps its keys. `take` returns a List because the amount is known, and `limit` is its lazy counterpart. Skipping part of a range leaves a range.

**Every traversal starts again (§8).** Reading a lazy value twice gives the same items twice, without one reader affecting the other.

**`zip` reads from left to right and stops at the first end (§9.7).** Anything already read from earlier columns stays read, which matters only when reading has effects.

**All ranges are true (§4.3).** Finding out whether a lazy sequence is empty would mean running it, so lazy sequences and ranges are always truthy.

**A range runs toward its end (§5).** `5..1` counts down. What remains after taking items is an ordinary range between the points that are left.

Cases: `bool.range`, `range.skip`, `range.rest`, `lazy.filtermap`, `lazy.twice`, `lazy.zero`, `lazy.count`, `lazy.scan`, `lazy.join`, `demand.grid`, `demand.nested`, `demand.suffix`, `demand.limit_entries`, `demand.no_overpull`, `demand.tags`, `streams.ziporder`, `runtime.dropped`, `traversal.stride`, `rc.negative`, `rc.zip`, `audit.rangeSingleton`, `audit.rangeTails`, `audit.rangeEnd`.

## Indexing and slices

**A negative position counts from the end (§8.2).** This holds for Lists, Strings and anything with an end. A position outside the collection gives nil, so a grid lookup needs no bounds check.

```santa
let xs = [10, 20, 30]
[xs[-1], xs[9], (1..5)[-1]]  // [30, nil, 4]
```

**Slices stop at the edges (§8.2).** Both ends are clipped to the collection. If the end comes before the start, the slice is empty. Use `reverse` to go backward.

```santa
"abcd"[1..-1]  // "bc"
[1, 2, 3][1..9]  // [2, 3]
[1, 2, 3][2..0]  // []
```

Cases: `idx.negstart`, `idx.negend`, `idx.negneg`, `idx.string`, `idx.clip`, `idx.empty`, `idx.down`, `idx.range`, `more.index`.

## Aggregating and sorting

**`max` and `min` keep the first of equal items (§9.5).** Each item is compared before the next is read, so an error appears at the item that caused it. `sum` rejects anything that is not a number. For empty input `any?` is false, `all?` is true and `sum` is 0.

**Sorting asks whether one item comes before another (§9.6).** Any two-argument function fits, including `<` and `>`. Equal items keep their order. The order of comparisons is fixed as well, so a comparator with effects behaves the same everywhere.

```santa
sort(>, [2, 3, 1])  // [3, 2, 1]
sort(|a, b| size(a) < size(b), ["bb", "a", "cc"])  // ["a", "bb", "cc"]
```

**Edge cases have the least surprising answer (§§9.6–9.7).** There is exactly one way to choose nothing, so `combinations(0, xs)` holds one empty List. Repeating an empty sequence ends at once. A negative count or a chunk size of zero is an error.

Cases: `agg.any`, `agg.all`, `rc.comparisons`, `library.cycle`, `library.union`, `audit.maxOrder`, `audit.minBreak`, `audit.sumOrder`.

## Text

**A String is made of the characters a reader sees (§4.2).** `size("é")` is 1 however the accent is stored, and an emoji built from several code points counts once. Santa never changes the stored text, so two spellings that look alike are still different Strings. Every engine uses Unicode 15.1.0, which keeps answers the same as the standard grows.

**`lines` fits puzzle input (§9.9).** It accepts both common line endings and ignores the final newline that most files have. Blank lines inside the text stay, because puzzles use them to separate groups. `split` keeps every field, including empty ones at the ends.

```santa
lines("a\n\nb\n")  // ["a", "", "b"]
split(",", "a,,")  // ["a", "", ""]
```

**`replace` works on plain text (§9.9).** A dot replaces a dot. Regular expressions have their own functions.

**Regular expressions are a small common subset (§9.10).** Host languages disagree about the rest, so lookaround and back references are rejected. Letters such as é count as word characters. A group that took no part gives nil, which keeps the other groups in position. A pattern without groups gives the matched text, so an empty List always means that nothing matched.

```santa
regex_match("(a)|(b)", "b")  // [nil, "b"]
regex_match("[0-9]+", "day 25")  // ["25"]
```

Cases: `text.end`, `text.crlf`, `text.sep`, `text.replace`, `text.re_opt`, `text.re_unicode`, `check.crlf`, `check.lines`, `check.optional`, `more.lines`, `more.capture`, `rc.replace`, `rc.bom`, `rc.ahead`, `rc.behind`, `rc.advance`, `reject.regex`, `edge.no_normalize`.

## Puzzles

**The two parts cannot affect each other (§10.2).** Both start from the same input and their own copy of everything mutable, including memoized results. Running one part, or both, gives the same answers.

**A test needs only what it uses (§10.3).** It can leave out the input, and it checks only the parts it mentions. Tests marked `@slow` are skipped before any of their code runs. A test with nothing to check, or one for a part that does not exist, is an error, so a passing run always means something was tested.

**The expected answer is worked out before the solution (§10.3).** Each uses its own copy of the setup. Names defined inside a test help to describe the expectation and are not visible to the solution.

Cases: `runner.testfail`, `runner.testslow`, `runner.scope`, `runner.testmiss`, `runner.emptyTestFirst`, `fixture.snapshot`, `fixture.helpers`, `fixture.subset`, `fixture.empty`, `audit.snapshot_closure`, `audit.snapshot_stream`, `audit.snapshot_newClosure`, `audit.roleOrder`, `audit.fixtureFrame`, `audit.helperIsolation`.

## Errors

**An error ends the program (§12).** There is nothing to catch, so a wrong assumption cannot turn into a wrong answer. Where a miss is expected, functions return nil and `??` supplies a fallback.

**The whole program is parsed before it runs (§§2, 3.3).** That includes imported files and code that would never be reached. A missing bracket in part two shows up before part one has spent a minute. When there are several syntax errors, the earliest one is reported. A misspelled name is an error only when the program reaches it, because a function can use names defined later. `santa check` finds it sooner.

**A diagnostic points at the source you wrote (§11.3).** It gives the line, column and calls that led there, and the file when that is an imported one. Problems inside the library are reported at your call. Loading a file is part of evaluating the import and adds no call of its own.

Cases: `host.streamerror`, `imports.calleeFrames`, `imports.nestedFrames`, `imports.staticFile`.

## The library

**Most of the library is Santa (§8.3).** Of its 83 functions, 72 are ordinary [definitions](../stdlib/standard.santa) that a program could contain itself. The other 11 need something from the engine, such as building a lazy value or matching a regular expression. An engine may replace a definition with faster code, provided no program can tell the difference.

**A function has to earn its place.** If a short composition says the same thing, the composition is enough. Counting with a fallback is `update(k, |n| (n ?? 0) + 1, d)`, and keeping part of a fold's result is a lookup on that result.

```santa
fold([0, 1], |[a, b], _| [b, a + b], 0..10)[0]  // 55
```

Cases: `library.update`, `library.fold`, `library.unfold` and the other `library.` cases, one for each function.
