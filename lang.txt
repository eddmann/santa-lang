# santa-lang 2.0

Language, standard library and execution specification

Edition 2.0 · Conformance suite 2.0.0 · Edd Mann's santa-lang

**Do a lot with a little.** Santa is an expression-oriented language for solving problems, especially Advent of Code puzzles. A small set of rules lets a programmer build a vocabulary for the problem at hand.

```text
let product = fold(1, *)
let parse = lines >> filter_map(int)
let answer = parse >> product
answer("2\n?\n3")   // 6
answer("2\n0\n3")   // 0
```

One application rule makes `fold(1, *)` a function waiting for its input. Composition connects the stages. The parser keeps zero because it is a value. The same rules work for a function the programmer wrote five minutes ago.

### Design principles (informative)

* **Compose first.** Prefer a general operation that works in a pipeline, a partial application and a direct call. For example, stepping through a range uses the same `by` function as sampling a sequence.
* **Make functions ordinary values.** A closure, operator, partial and library function share a calling convention. Give each shorthand a precise expansion and evaluation order.
* **Keep information until the programmer discards it.** Distinguish absence from falsehood, a stored nil from a missing key, and an emitted nil from exhaustion.
* **Let consumers drive traversal.** One operation produces a sequence and one takes it apart. Compose the rest from these two. Ask for a prefix with `limit` or `take` and for an actual count with `size`.
* **Make effects predictable.** A reader should be able to work out what gets evaluated, how many times and in what order. Test these observations across implementations.
* **Write Santa in Santa.** Start with the simplest library definition that composes existing rules. Specialize a common operation when useful. Preserve the full observable contract, including errors and demand.
* **Design for solving problems.** Keep puzzle input, fixtures and independent solution parts easy to express. Isolate their host effects so the same language can run in a browser or terminal.
* **One language, many implementations.** Judge programs by their specified observations. A bytecode VM, tree interpreter and native compiler share the same contracts.

For example, a programmer can define a lazy view with the same two public operations used by the library.

```text
let seq = |xs| unfold(xs, uncons)
let squares = [1, 2, 3, 4] |> seq |> map(|x| x * x)
let [a, b, ..more] = squares
[a, b, take(1, more)]   // [1, 4, [9]]
```

These principles guide evolution. The numbered rules below decide conformance.

## 1. Conformance

This document defines the observable behaviour of a santa-lang program. A reader can implement it without consulting a reindeer. The normative parts are the rules, grammar, algorithms and library contracts. Examples, rationale, the design guide and tests are informative. If a test conflicts with a rule, correct the test. Within this document a specific rule overrides a general rule. The key words MUST, MUST NOT, SHOULD and MAY have the meanings of BCP 14 (RFC 2119 and RFC 8174) only in capitals. Indicative statements of behaviour are requirements too.

* **Core** implements §§2–9 and §12, including all 83 named functions and the eleven operator functions. Its host supplies UTF-8 source and receives a value or a language error. The Core entry point accepts a script without sections.
* **Runner** adds §10 to Core. **CLI** adds §11 to Runner. Optional hosts can provide external bindings in an outer environment. They MUST document these and any additional section handlers. In standard mode extensions MUST NOT change standard behaviour.
* A claim identifies the edition, profile, resource limits and extensions. It covers all valid inputs and all specified rejections. A finite test suite supplies evidence only. Timing, physical representation and explicitly unspecified orders may vary. Implementations MAY optimize when all required observations, including effects, demand, errors and termination, are preserved.

Read §§2–3 for syntax, §§4–5 for values and operators, §6 for bindings and control flow, §7 for calls, §8 for traversal, §9 for the library and §§10–11 for hosts. §12 defines failures across all layers. Section numbers refer to this edition.

## 2. Source and tokens

Decode strictly as UTF-8 (RFC 3629). Discard one initial U+FEFF if present. Preserve all other scalar values without normalization. Locations start at line 1 column 1. Count one column per Unicode scalar including tabs. CRLF counts as one line break, as do lone CR and LF. An EOF location follows the final scalar. A discarded BOM occupies no column. Locate a decoding failure immediately after the longest valid decoded prefix, including when the final encoding is incomplete. Unicode properties throughout are from Unicode 15.1.0, including its versions of UAX #29, UnicodeData, SpecialCasing and derived properties.

Scan left to right. Outside strings ignore spaces, horizontal tabs and `//` through the next line break (excluding the break). Keep line breaks for §3. Use the longest token, including `??` before any question mark in a name, `..=` before `..`, `||` before `|`, and `#[` and `#{` as one token each. Quoted punctuation in §3 forms tokens. The token Grave is U+0060. No other characters are permitted outside tokens and trivia.

* Name matches ASCII `[A-Za-z][A-Za-z0-9_?]*` excluding the exact keywords `let mut if else match return break true false nil import`. Stop scanning a name before two consecutive question marks. Thus `x??0` means `x ?? 0`. Separate a final predicate suffix with whitespace before `??`. Names are case sensitive. Section names and built-ins are ordinary names. A single `_` is a token. Reject `_` immediately followed by a name continuation. In this and the numeric rule below, the first character of `??` is never a name continuation.
* Digits is `[0-9](_?[0-9])*`. Integer is Digits. Decimal is Digits, a dot and Digits, with no intervening trivia. Remove separators before conversion. Signs are operators. Reject a numeric token followed immediately by a name continuation. No exponent, base prefix or leading dot. Thus `1..2` has three tokens.
* String begins and ends with U+0022. It may span physical lines. Preserve literal newlines including their encoding as CR or LF scalars. Backslash must introduce one of `\" \\ \n \r \t \b \f` meaning quote, backslash, LF, CR, tab, backspace and form feed respectively. No interpolation.
* A decoding, token, escape or grammar error is `Syntax`. Scan and parse the whole file and check static restrictions before running anything, even inside unreachable code or skipped tests.

## 3. Grammar

EBNF uses `=` for definition, `.` for termination, juxtaposition for sequence, `|` for choice, parentheses for grouping, brackets for optionality and braces for zero or more repetitions. Name, Integer, Decimal, String and Grave are lexical tokens from §2. Sep denotes one or more semicolons or significant line breaks. All input must be consumed. The disambiguation and restriction rules below form part of the grammar.

```ebnf
Program     = Body .
Body        = [ Sep ] [ Item { Sep Item } [ Sep ] ] .
Item        = Section | "return" Expr | "break" Expr | Expr .
Section     = [ "@" Name [ Sep ] ] Name ":" Suite .
Suite       = Block | Expr .
Block       = "{" Body "}" .
Expr        = "let" [ "mut" ] Bind "=" Expr | Name "=" Expr | Coalesce .
Coalesce    = Or [ "??" Coalesce ] .
Or          = And { "||" And } .
And         = Equality { "&&" Equality } .
Equality    = Relation { ( "==" | "!=" ) Relation } .
Relation    = Pipe { ( "<" | "<=" | ">" | ">=" ) Pipe } .
Pipe        = Compose { "|>" Compose } .
Compose     = Interval { ">>" Interval } .
Interval    = Sum { "..=" Sum | ".." [ Sum ] } .
Sum         = Product { ( "+" | "-" ) Product } .
Product     = Prefix { ( "*" | "/" | "%" | Grave Name Grave ) Prefix } .
Prefix      = ( "!" | "-" ) Prefix | Postfix .
Postfix     = Primary { "(" [ Items ] ")" | "[" Expr "]" | Lambda } .
Primary     = "import" String | Literal | Name | "_" | Operator | "(" Expr ")" | Lambda
            | If | Match | "[" [ Items ] "]" | "#[" [ Items ] "]"
            | "#{" [ Entries ] "}" | Block .
Literal     = Integer | Decimal | String | "true" | "false" | "nil" .
Operator    = "+" | "-" | "*" | "/" | "%" | "==" | "!="
            | "<" | "<=" | ">" | ">=" .
Items       = Spreadable { "," Spreadable } [ "," ] .
Spreadable  = [ ".." ] Expr .
Entries     = Entry { "," Entry } [ "," ] .
Entry       = Expr ":" Expr | Name .
If          = "if" [ "let" Bind "=" ] Expr Block [ "else" ( Block | If ) ] .
Match       = "match" Expr "{" { Arm [ "," ] } "}" .
Arm         = Pattern [ "if" Expr ] Block .
Lambda      = ( "||" | "|" [ Params ] "|" ) Suite .
Params      = Param { "," Param } [ "," ] .
Param       = Bind | Rest .
Bind        = Name "(" Bind ")" | Name | "_" | "[" [ BindItems ] "]" | "#{" [ Fields ] "}" .
Fields      = Field { "," Field } [ "," ] .
Field       = Name [ ":" Bind ] | String ":" Bind | Rest .
BindItems   = Param { "," Param } [ "," ] .
Rest        = ".." ( Name | "_" ) .
Pattern     = Name "(" Pattern ")" | Name | "_" | String | "true" | "false" | "nil"
            | [ "-" ] Decimal | Signed [ ".." [ Signed ] | "..=" Signed ]
            | "[" [ Patterns ] "]" | "#{" [ Tests ] "}" .
Tests       = Test { "," Test } [ "," ] .
Test        = Name [ ":" Pattern ] | String ":" Pattern | Rest .
Signed      = [ "-" ] Integer .
Patterns    = Element { "," Element } [ "," ] .
Element     = Pattern | Rest .
```

### 3.1 Statement boundaries

In a Body, a physical line break separates items when the preceding item can end there. Continue an incomplete construct, including a required operand or block, and continue before `|>`, `>>`, `??` and an associated `else`. Outside delimiters a line break also ends a complete `if` or `match` subject and a complete `if let` initializer, so only the block or `|>`, `>>` or `??` may follow. Ignore breaks within delimited argument, parameter, pattern, grouping, subscript, collection and arm lists except inside a nested Body. A break never substitutes for a comma. A line ending in an eligible bare operator value or `..` completes that expression. An infix token already following its left operand requires its right operand except for `..`. A semicolon always separates, never continues. A line break after a section attribute belongs to the Section. Separator runs add no values. Adjacent statements on one line require a semicolon. Match arms use block delimiters and optional commas.

### 3.2 Parsing choices

1. Use the indicated precedence, from weakest Expr to strongest Postfix. Repeat binary and postfix operators left to right. Prefix, assignment and `??` nest to the right. Thus `xs |> f >> g` means `xs |> (f >> g)`, and `a || b ?? c` means `(a || b) ?? c`. Extend each expression as far as permitted. A range end is present if a Sum starts here, except before a required body brace or a pipeline, composition or coalescing operator. Interpret a following relational, equality or logical token as infix on the open range. Thus `1.. |> take(3)` pipes an open range and `1.. || true` is a disjunction. Use parentheses around an operator value in an ambiguous position. At a required body boundary the brace after a complete subject, guard or condition starts its block.
2. A brace always opens a block. When a Suite starts with `{`, it is a Block and ends at the matching `}`. Thus `part_one: {1} + 1` is a syntax error. Write `part_one: ({1} + 1)` for a larger expression. In `let f = || {1} ()` the call applies to the lambda itself. A test section requires this direct Block form, even when skipped. Grouping a block in parentheses gives the expression form and raises `Section` for a test. In an expression `{x}` is the value of x and `{}` is nil. Write a Set as `#[a, b]`, a List as `[a, b]` and a Dictionary as `#{k: v}`. A dictionary entry with a colon uses the full key expression. A lone Name is shorthand for its spelling as String mapped to its value.
3. In operand position, `||` opens a lambda. Following an expression it denotes disjunction. Parenthesize a zero-parameter argument, as in `f(|| 1)`. A single bar following an expression begins a trailing lambda. For adjacent nested lambda delimiters separate the bars with whitespace to avoid a double-bar token. An operator in primary position is a function value. Prefer unary minus when an operand follows, except when the next parentheses hold an empty argument list, a spread or arguments separated by commas. Commas between the parameters of a lambda do not separate arguments. Thus `-(x)` and `-(xs |> fold(0) |a, x| a + x)` negate, while `-(_,1)`, `-(..xs)` and `(-)(x,y)` call subtraction. Prefer `if let` over an ordinary let condition. Associate else with the nearest eligible if.
4. A trailing lambda immediately following a call's closing parenthesis appends one final argument to that call. Otherwise it constructs a call with one argument. An unbraced trailing lambda ends before the next pipeline at its own delimiter depth. Parentheses or a block enclose an internal pipeline. Other lambda expressions consume a whole expression.
5. Each list pattern has at most one Rest. In Params, Rest occurs at most once and last. All bound names within one pattern or parameter list must be distinct, recursively. A dictionary pattern allows at most one Rest, last. Key spellings after String decoding must be distinct in that pattern. Repeated wildcards are allowed. Violations are `Syntax`. Section placement and attributes are validated in §10. Core alone rejects sections with `Section`.
6. In a binding or matching pattern, Name followed by an opening parenthesis introduces a tag test. The name MUST be one of the twelve exact tag spellings in §4. Reject an unknown tag with `Syntax`, including in unreachable code. A bare Name binds normally even if it spells a tag. A tag introduces no binding of its own. Its argument is exactly one pattern of the surrounding mode. In expressions the same spelling remains an ordinary call.

```text
let a = {1
-2}            // block yielding -2
let b = #[1,
-2]            // Set #[1, -2]
let c = #[1
-2]            // Set #[-1]
```

### 3.3 File imports

An import is a primary expression. It takes a literal String. Parenthesized arguments and computed paths are Syntax errors. The expression's value is the last value of the imported Body, or nil for an empty Body. It may be any Santa value. There is no export declaration. For example, the following two files expose a function by Dictionary shorthand and bind it locally.

```santa
// math.santa
let double = _ * 2
#{double}
```

```santa
// main.santa
let #{double} = import "./math.santa"
1..=6 |> map(double) |> sum
```

1. **Resolve.** The host supplies an entry identity and a source resolver. Decode the literal as in §2. Require a path beginning with `./` or `../` and ending in `.santa`, using slash separators, without backslash or NUL. Resolve relative to the importing file's directory. Discard empty and dot components and resolve parent components lexically. A normalized path identifies one module, regardless of the spelling of the import. Do not expand environment variables or fetch URLs. A virtual file map cannot be traversed above its root. A native CLI uses local files. A source without a resolver, including CLI stdin and `-e`, cannot resolve imports.
2. **Link.** Check every reachable source before running user code, including imports in untaken branches and skipped tests. For each file, including the entry, finish decoding, tokenization, parsing, pattern validation, literal range validation and section validation before resolving any import from that file (§12). Visit its import expressions in source order. Resolve each edge and finish linking the target and its dependencies before proceeding to the next edge. Thus `false && import "./absent.santa"; 5 +` raises `Syntax` even if the file is missing. Without the incomplete addition it raises `Import`. Reject a path outside the resolver, an invalid path, unreadable or missing file, or an edge back to an active file (including the entry) with `Import`. Report the importing site. Invalid UTF-8 or malformed source raises `Syntax`. Only the entry may contain Runner sections. A section in any dependency raises `Section`. Report errors inside a source in that source's coordinates. Compiled artifacts must preserve the linked programs without reopening sources at execution time.
3. **Evaluate.** On first evaluation, execute the module in a fresh program scope over the same standard environment (§8.3), without caller bindings, Runner names or host externals. A transfer escaping a module raises `Control`. Save a normal result, including nil, in the current execution's module cache. Further evaluations for that identity return the very same value, including function identity and captured locations. Different identities initialize independently. Unused modules are never evaluated.
4. **Isolate.** A cache belongs to one program execution. Use a fresh cache for each active Runner test and include the cache and reachable state in every §10 snapshot. A module first used inside a branch initializes locally to that branch. Setup values are shared subject to the same rollback as other bindings. The single standard library file is bootstrapped before any module. Imported files receive all 83 functions without an explicit import.

## 4. Values and representation

The disjoint tags are Nil, Boolean, Integer, Decimal, String, List, Set, Dictionary, BoundedRange, UnboundedRange, LazySequence and Function. Nil has one value `nil`. Boolean has `true` and `false`. No implicit conversions apply except as specified.

### 4.1 Numbers

Integer represents every mathematical integer. Literal conversion, arithmetic, counts, indices and range terms have arbitrary precision. There is no wraparound or machine-word limit. Bitwise operations use the infinite two’s-complement expansion with sign extension. Implementations may use a fixed-width fast path and must promote before loss of information. Actual storage exhaustion is governed by §12.

Decimal is finite IEEE 754 binary64. Round source decimals from exact base ten, Integer conversions and each operation separately to nearest with ties to even. Preserve subnormals, collapse both zeros to positive zero and reject nonfinite results with `Numeric` (static for literals). No fused rounding across operators. Check a zero divisor after operand type checks and before converting an Integer to Decimal. Raise `ZeroDivision` for either kind of zero. Conversion to a nonfinite Decimal raises `Numeric` even when a later operation might reduce the magnitude.

### 4.2 Data

A String is an immutable sequence of Unicode scalars. Its **units** are default extended grapheme clusters under UAX #29, without tailoring. Segment the resulting scalar sequence afresh after concatenating or editing. Equality, comparison, literal substring search and regex operate on scalars. No implicit canonical equivalence applies.

Lists are finite ordered sequences of values. Sets are finite collections of distinct hashable values. Dictionaries are finite partial functions from hashable keys to arbitrary values. All are persistent. A change produces a value and leaves every prior value observable as before. Elements may still reference closures with mutable captured cells.

Hashable values are Nil, Boolean, Integer, Decimal, String, recursively hashable Lists and Sets. Every set insertion or lookup and dictionary key operation checks this restriction and raises `Hash` on failure. Report the first unhashable descendant in depth-first, left-to-right order. Equal keys select the same entry. In a Dictionary literal evaluate the key, check its hashability immediately, evaluate the value, then insert. An invalid key suppresses the value expression. In a Set literal evaluate and check each member before inserting. Complete each insertion before starting the next item. Ordinary calls still evaluate their arguments before dispatch (§7.2). Keep Set members and Dictionary keys in first-insertion order. For equal members or keys preserve the first representative and its position, even when two equal Sets have different display order. A repeated key replaces only the associated value. This applies equally to constructors, push, assoc, updates, merges, transformations and spread. Removing then reinserting appends at the end. Merge and union process right entries in order. Difference, intersection, filtering and updates retain the relative order of surviving entries. When mapping collapses duplicates the first emitted occurrence determines position. Order affects traversal and Display. Equal ignores order. Spread expands an iterable (§8) in place into list elements, set members or arguments. Dictionary literals have no spread form.

### 4.3 Equality, order and truth

Equal(a,b) is false for unlike tags. For like tags compare scalar values by value, Lists by length and pairwise Equal, Sets by membership, Dictionaries by key domain and Equal values, and syntax ranges by start, end or absence and inclusivity. Direction is derived (§5). Functions and LazySequences compare by identity of the constructed value. Copying a reference retains identity, including across Runner snapshots (§10). Each closure evaluation, partial, composition, memo wrapper or lazy constructor creates a fresh identity. Repeated lookup of one built-in or operator denotes the same function. Equality never executes callbacks or enumerates streams.

Order compares two numbers by exact mathematical magnitude of the represented values, including mixed tags. Two Strings compare lexicographically by Unicode scalar number, proper prefix first. Other pairs raise `Type`. Numeric order ties need not imply Equal.

Truth is false for nil, false, both numeric zeros, the empty String, List, Set and Dictionary. Everything else is true, including all ranges, functions and lazy values. Testing truth makes no pulls.

### 4.4 Display

Display is the portable external spelling. Use lowercase keywords, signed base-ten Integers with no leading zeros and no leading plus. For nonzero Decimals select the shortest significant digit sequence that rounds back to the magnitude, then the nearest such decimal, breaking ties by an even last digit. Write fixed-point decimal with a leading zero for magnitudes below one and at least one fractional digit, stripping unnecessary trailing fractional zeros. Prefix minus when negative. Zero is `0.0`.

Double-quote Strings and escape quote, backslash and the five named control characters as in §2. Emit other scalars literally. Use `[a, b]`, `#[a, b]` and `#{k: v, j: w}` with recursive Display, exactly one space after commas and colons, no interior padding and traversal order (§8). Empty containers have no contents. Print ranges as source without spaces, lazy values as `<LazySequence>` and all callables as `<Function>`. Text(v) returns the raw contents of a String and Display(v) otherwise.

## 5. Operators

Always evaluate operands left to right once, subject to short circuiting and §7. The following exhaustive rules apply both in expressions and to the eleven binary Operator values of §3. Unsupported operand combinations raise `Type`.

* For numeric `+ - * /`, if either operand is Decimal, convert both to Decimal before the operation. Return Decimal even for a whole result. Otherwise use Integer arithmetic. Integer division gives floor(a/b). Integer-only `%` gives a − b × floor(a/b). A zero divisor raises `ZeroDivision`. Unary `-` negates a number in its type.

* String plus any value appends Text of the right operand. List plus List concatenates. Set plus Set is union. Dictionary plus Dictionary inserts all right entries into the left, replacing duplicates. Set minus Set removes right members. A List or String times an Integer repeats the left operand that many times, zero yielding the corresponding empty value. Negative count raises `Domain`.
* `==` applies Equal and `!=` negates it. `< <= > >=` test Order. `!` negates Truth. `a && b` returns false if a is falsey, otherwise Truth(b). `a || b` returns true if a is truthy, otherwise Truth(b). Skip b in the decisive cases.
* `a .. b` and `a ..= b` require Integers and construct BoundedRange with start a, end b and the corresponding inclusivity. Derive step −1 if b < a and +1 otherwise on every construction, including tails. Equal endpoints always give direction +1, with one item if inclusive and none otherwise. Emit a + i × step for i starting at zero until reaching (exclusive) or passing (inclusive) b. Check termination using mathematical integers before computing another language value. `a..` requires an Integer and constructs UnboundedRange with step +1 and no end. Pull i produces a + i for every nonnegative i. A syntax range has no independently stored direction observable by Equal or Display. Sampling a syntax range with `by` (§9.6) yields a LazySequence. Constructing a stepped sequence from Integers with `range` (§9.7) also yields a LazySequence.

* `a ?? b` evaluates a once. Return that value immediately unless it is nil, in which case evaluate and return b. This preserves zero, false, empty values and identity. `??` has no eager operator value.
* Evaluate `collection[key]` as collection then key and use `get` semantics. A backtick call evaluates its left operand, resolves the named function, evaluates its right operand and calls with both. For `x |> f` evaluate x then f and call f with x. For `f >> g` evaluate and require both functions immediately. The result accepts the remaining argument shape of f and calls g with the completed result of calling f. A partially supplied composition waits for f's required arguments before calling either.

Examples include `-7 / 2 == -4`, `7 % -3 == -2`, `1 + 2.5 == 3.5`, `3 * 1.9 == 5.699999999999999` and `1 != 1.0`.

## 6. Execution and bindings

The abstract machine consists of an environment (an ordered chain of frames), a store from fresh locations to values or the private marker Uninitialized, and an ordered sequence of host effects. Each frame maps names to locations and mutability flags. Start with immutable standard function bindings, external bindings if provided, and an empty program frame. Lookup searches innermost first. A program frame shadows outer host and standard frames. An unresolved executed name raises `Name`. Never resolve via the caller's local frame.

Evaluation yields Normal(value), Return(value), Break(value) or Error(code,location). Evaluate subexpressions in source order except where a rule defers or skips one. Propagate the first non-Normal completion immediately, retaining effects. A body evaluates its executable items in order and returns the final value, or nil when empty. A block pushes an empty frame, evaluates the body and restores the previous environment on every exit. Captured locations survive. Grouping has no scope or evaluation effect.

Formally, let Eval(node, E, S) yield a triple (completion, E′, S′). E is a chain of immutable name-to-location maps. S includes the store, allocation state, identity and effect log. Extending the current frame produces a new E. The following equations fix state threading. In the algorithms, `?` immediately propagates any abrupt completion with its resulting state and otherwise unwraps Normal. Node lists exclude registered sections.

```text
Eval(Body(items), E, S):
    reserve fresh function locations for this execution of items (§6.1)
    v ← nil
    for node in items in source order:
        (v, E, S) ← ? Eval(node, E, S)
    return (Normal(v), E, S)

Eval(Block(body), E, S):
    (c, local, S1) ← Eval(body, PushEmpty(E), S)
    return (c, E, S1)

Eval(Binary(left, op, right), E, S):
    (a, E1, S1) ← ? Eval(left, E, S)
    if op = && and not Truth(a): return (Normal(false), E1, S1)
    if op = || and Truth(a): return (Normal(true), E1, S1)
    if op = ?? and a ≠ nil: return (Normal(a), E1, S1)
    (b, E2, S2) ← ? Eval(right, E1, S1)
    if op = ??: return (Normal(b), E2, S2)
    if op in {&&, ||}: return (Normal(Truth(b)), E2, S2)
    return ApplyOperator(op, a, b, E2, S2)
```

Binary here denotes arithmetic, equality, ordering, coalescing and Boolean operators. ApplyOperator returns the triple for §5, including allocation and errors. A call evaluates the callee and arguments with the same left-to-right state threading. Function execution restores the caller's environment as for Block, using the callee's captured environment as the parent of its parameter frame.

### 6.1 Binding algorithm

Evaluate declarations in source order. A function can refer to itself or to a function declared later in the same scope. The later function becomes usable when its declaration executes.

```text
let even? = |n| if n == 0 { true } else { odd?(n - 1) }
let odd? = |n| if n == 0 { false } else { even?(n - 1) }
even?(4)  // true
```

1. **Identify function bindings.** A simple name bound by `let` or `let mut` directly to a lambda is a function binding. Include lambdas produced by placeholder expansion (§7.1) and a lambda passed as the sole argument to `memoize` when that name resolves to the standard binding at the declaration. Determine this from lexical bindings without executing the initializer. Ignore grouping. An alias, ordinary call, partial application or composition does not qualify just because its result is callable.
2. **Reserve locations.** On each entry to a program or block Body, reserve a fresh location per direct function declaration, including separate locations for redeclarations. Initialize these to Uninitialized. Reservation does not extend the visible frame or evaluate any code. A function binding outside a direct Body item still gets a fresh location for self-reference when evaluated.
3. **Capture.** A lambda captures the visible mapping to locations at its definition. For a function binding include its own location under its name, even when it shadows a previous definition. In the memoized form that location will hold the wrapper. Resolve each remaining free occurrence by the forward lookup rule below. A reservation used by one reference does not install a visible binding for other occurrences. Parameters and local bindings shadow captured names as usual.
4. **Initialize.** Evaluate the initializer once in the previous environment with the capture rule above. Decompose in binding mode (§6.2). On success store the function in its reserved location, or allocate fresh initialized locations for ordinary bindings. Extend the current frame with all the bindings simultaneously and return the initializer value. Only `let mut` cells are writable. Ordinary reads such as `let x = x + 1` use the previous x. Redeclaration never retargets an existing capture.
5. **Access and assignment.** Reading or assigning an uninitialized location raises `Name` at that access. Uninitialized is distinct from nil. For assignment resolve the name and check writability (`Immutable` on failure) before evaluating the right side. Replace the contents of that location and return the assigned value. Only a Name can be assigned.

**Forward lookup.** First use a binding already visible at closure creation, including parameters, the self binding and visible outer, standard or host bindings. Determine visibility from actual frame extensions on the evaluated path (§6). A skipped declaration inside an expression creates no binding. A capture made solely to service another forward reference is not a visible frame extension.

For a still-unresolved occurrence inside a lambda, search from the innermost enclosing lambda outward. At each lambda creation site inspect only the remaining direct items of its lexical Body, after the containing item. The first subsequent direct let binding the name in that Body decides eligibility. A function binding supplies its reserved location. An ordinary binding blocks further forward search for that name. Do not search inside sibling blocks, sections or callers. If no candidate occurs there, propagate the unresolved need through the enclosing closure and repeat at its definition site. A block without an intervening enclosing lambda does not itself extend the search to a parent Body. An unresolved name raises `Name` only on access.

Resolve inner needs before propagating them outward. Multiple closures targeting the same declaration in a given execution share its location. Capture a location even when its declaration has not run. Never initialize it early. The rule applies to reads and assignments as well as calls. For the special memoized form use the actual lexical binding of `memoize` at the declaration, never the value returned by executing an initializer. If that binding depends on an earlier conditional frame extension, reserve a candidate location and confirm eligibility when the declaration is reached. An ineligible candidate stays unresolved for earlier captures.

```text
let f = || {
  let h = || g()
  let g = || 2
  h()
}
let g = || 3
f()  // 2. With a visible let g = || 1 before f, the answer would be 1.
```

```text
let double = |x| multiply(x, 2)
// Calling double(5) here would raise Name.
let multiply = |a, b| a * b
double(5)  // 10
```

### 6.2 Patterns

Binding mode applies to let, if-let and parameters. Matching mode applies to match arms. Walk a pattern recursively from left to right. A wildcard succeeds with an empty mapping. A name succeeds with that name bound to the subject. A literal tests Equal. An integer range tests that the subject is Integer and lies between the bounds in traversal direction, respecting inclusion. An open pattern `a..` is a lower-bound test (subject ≥ a), identical to Integer membership in that range.

A tag pattern `Tag(p)` compares the exact §4 tag of the subject with Tag. On agreement, apply p to that same value in the same mode. Otherwise fail without traversing or converting it. The tag is independent of lexical shadowing. For example, `List([a,b])` accepts only a concrete List, while `[Integer(a),Integer(b)]` can also inspect a range or stream.

A bracket pattern accepts a List, either range or a LazySequence. Other tags fail. Use `seq` to request positional enumeration of a String, Set or Dictionary. Let p be the number of positions before Rest (all positions if absent) and q the number after Rest. Visit subpatterns from left to right, stopping on the first failure. Only for a List in matching mode, preflight length before visiting children. Require exactly p items without Rest or at least p + q with Rest in that preflight. Then use the following algorithm for all eligible subjects in both modes. A range or stream never uses the List preflight.

1. Start from the current subject without probing for its length. With a suffix, prefix failures still stop the match before the suffix is read.
2. Read each prefix position by §8 in order and immediately test its subpattern. On End, fail in matching mode. In binding mode give nil to it and each missing position. Missing nested structures can still fail. A wildcard occupies one position.
3. Without Rest, binding stops here and ignores surplus. Matching requires End at position p. Probe at most one further item. Thus an empty match pattern probes for End, while an empty binding pattern consumes nothing.
4. With a final Rest, stop without probing further. Give its name the remainder starting after the prefix, preserving List, range or lazy traversal as in repeated uncons. Discard `.._` without evaluating that remainder. Once End has been observed, an exhausted remainder answers End without invoking the producer again.
5. With a suffix, read to End to determine the actual length n. Matching requires n ≥ p + q. Give Rest a concrete List of positions p through n − q exclusive, empty when n − q ≤ p. Give suffix slot j (starting at zero) position n − q + j if that position is at least p, otherwise nil. Test these slots in order. For example, binding `[a, ..mid, y, z]` to `seq([1,2])` gives 1, [], nil and 2.

Within one match, evaluate the subject once. Pattern probes at each structural path (root followed by absolute positions or dictionary keys) share one traversal. Remember inspected items and End across failed arms and guards. A shorter successful prefix passes any already observed remainder to its tail, then continues from the saved state. A captured lazy tail fixes its already inspected items and any observed End at binding time. After replaying those items it returns End if already observed, otherwise it resumes from the saved state. Future probes through the original subject or another arm do not extend this fixed prefix. Each captured lazy tail is a fresh value. A range retains its descriptor after the corresponding drops. Guard and body expressions start ordinary traversals of any sequences they use. Distinct paths and separate bindings have independent observations. Errors and transfers during probes propagate immediately, even when a producer raises `Pattern`. Only failure of the test itself selects another arm. No partial bindings escape.

```text
let mut calls = 0
let xs = 1.. |> map(|n| { calls = calls + 1; n })
match xs {
  [a, b]      { false }
  [a, ..tail] { [calls, take(3, tail), calls] }
} // [3, [2, 3, 4], 4]
```

A dictionary pattern requires a Dictionary. A different tag fails the pattern. In a pattern `#{x}` means `#{"x": x}` and `#{x: y}` means `#{"x": y}`. A key name denotes its literal spelling here, unlike a key expression in a dictionary value. A quoted key permits arbitrary Strings. Visit each named field in pattern order. Binding mode supplies nil for an absent key. Matching mode requires presence even if the subpattern would accept nil. Recurse in the same mode. Extra keys are permitted in either mode. A final `..remaining` receives a Dictionary of all unselected entries in their original order, including non-String keys. `.._` discards them. No partial bindings escape failure.

For a mandatory binding (`let`, `let mut` or a function parameter), the first failing subpattern determines the error, even inside another pattern. A tag mismatch at `Tag(p)` raises `Type`. When the tag agrees, the inner pattern determines success or failure. A failed bracket or dictionary binding raises `Pattern`. Test a supplied nil for a missing position or field exactly as an explicit nil. For example, `let [Integer(x)] = []` raises `Type` and `let List([#{x}]) = [false]` raises `Pattern`. No later subpattern is inspected.

In if-let, either mismatch selects the alternative. In match, either mismatch proceeds to the next arm. These rules apply only to the pattern test itself. Errors during evaluation, including a `Type` or `Pattern` raised by a lazy producer, propagate unchanged. An empty sequence is still a present subject. Consequently `if let [x] = seq([])` binds x to nil. To test for a first item, use `if let [x, tail] = uncons(xs)`.

### 6.3 Branching and transfers

If evaluates the condition once, then only the selected branch. If-let evaluates its initializer once and selects the first branch only for a non-nil subject and successful binding. False, zero and empty collections are present. Introduce its immutable names in a fresh frame around that branch only. A missing alternative returns nil.

Match evaluates the subject once. Try arms in order. After pattern success, install immutable bindings in a fresh frame and evaluate its optional guard there. Falsey guards discard that frame and continue, preserving external mutations. The first accepted arm evaluates its block in that environment and supplies the result. No accepted arm means nil.

`return e` and `break e` evaluate e then issue Return and Break respectively. The nearest user function invocation consumes Return and yields its value. Break crosses user calls and is consumed by the nearest dynamically active `breakable` invocation (§9.4), including while pulling a traversal input. Its result replaces the traversal result, except `each` always returns nil. Other contexts propagate it. Uncaught transfers at script or section boundaries raise `Control`.

## 7. Functions

### 7.1 Placeholder expansion

Before execution, treat each statement expression, initializer, assignment right side, return or break operand, control subject, guard, branch body, lambda body, direct section expression, collection item, entry key or value, argument, subscript key, right operand of `|>` and composition operand as a separate region. Parentheses alone preserve the region. A pattern wildcard never contributes. Process nested regions first.

* A bare `_` occupying a complete call argument reserves one argument position. A spread of a hole is `Syntax`.
* Within the remaining expression, replace free placeholders in source order by distinct fresh names and wrap the entire region in a lambda over those names. A single free placeholder alone gives the identity lambda. A call's callee and an index's receiver belong to the enclosing region. Prefix, arithmetic, logical, coalescing, comparison and range operators do not split regions.
* Evaluate the resulting code by the ordinary rules. In particular effects in a lifted expression occur at invocation. `filter(_ % 2 == 1)` passes one unary predicate. `_ * _` takes two arguments. `f(_,2)` is a positional partial.

A pipeline splits off each stage **after** a pipe. Its initial input stays in the enclosing region. In `let solve = _ |> filter(_ > 0) |> map(_ * 2) |> sum` the expansion is `|xs| xs |> filter(|a| a > 0) |> map(|b| b * 2) |> sum`. Names in expansions are fresh. In contrast, `f(_)` holds an argument open, `_(2)` expands to `|g| g(2)`, `_[0]` to `|xs| xs[0]` and `xs[_]` indexes with the identity function. Parentheses alone do not turn a complete argument hole into a function. In `map |x| x+1 |> sum` the pipe is outside the lambda. In `map |x| x+1 >> sum` composition remains inside the unbraced body. Use `map(|x| x+1) >> sum` to compose after mapping.

### 7.2 Application

Evaluate the callee then the arguments left to right, expanding spreads and retaining holes. Require a Function (`Type`). The callable's shape is a pair (minimum, maximum) of argument counts. The minimum is the number of required positions. The maximum is the total capacity, possibly infinity. For fixed arity k both counts are k. For a user Rest parameter or an unrestricted variadic service the maximum is infinity. Operators have shape (2, 2). The shape of unfold is (2, 2). A composition takes the remaining shape of its first stage. A memo wrapper takes the remaining shape of its target.

1. For a partial, fill existing holes from left to right. A new hole consumes a position but leaves it open. Append any remaining arguments. Retain previously supplied values without reevaluation.
2. Check total capacity **including holes** before testing saturation. Excess positions raise `Arity` even if other positions remain open. Pad missing required positions with holes. If holes remain return a fresh partial. Otherwise invoke immediately. An omitted optional position creates no hole. Delay type, domain and pattern checks until invocation.
3. For a user function bind fixed arguments from left to right in binding mode (§6.2), capture surplus values into a List for Rest, and execute the body in a fresh frame of immutable parameters over its captured environment. Return the normal body result or consumed Return value. For built-ins dispatch by §9. An explicit zero-argument call to a zero-required function executes it.
4. Proper tail calls are required. A chain of calls in tail position between Santa functions, including mutual, indirect and partial calls that saturate, MUST run without unbounded growth of the control stack. The final expression of a function and every explicit return operand are in tail position. Propagate tail position through grouping, the final item of a block, selected if and match branches, the fallback of `??`, the final invocation of a pipeline or backtick call, and the last stage of a saturated composition. Arguments, conditions, guards, the left side of `??` and earlier composition stages have pending work. Preserve fresh captured locations and dynamic Break handlers. Tail calls can still allocate data, including memo entries and closures.
5. Calls outside tail position nest until a disclosed limit raises `Resource` (§12). A CLI MUST support at least 1,024 nested calls of user functions, including those made through library callbacks such as `map`, `fold` and `sort`. Count only calls of user functions. The library functions, operators, partials, compositions, memo wrappers and lazy stages between them do not count. A browser, or an implementation running on another Santa engine, MAY support fewer.

A fresh target starts with an empty stored vector. Hole is distinct from every language value, including nil. A partial retains its original target and original limits. Infinity minus a finite count is infinity.

```text
Supply(target, stored, minimum, maximum, actual):
    slots ← copy(stored)
    pending ← indices of Hole in stored, ascending
    for x in actual:
        if pending is empty: append x to slots
        else: slots[removeFirst(pending)] ← x
    if length(slots) > maximum: raise Arity
    while length(slots) < minimum: append Hole to slots
    h ← number of holes in slots
    if h > 0:
        remaining ← (h, h + maximum − length(slots))
        return Partial(target, slots, minimum, maximum, remaining)
    return Invoke(target, slots)
```

Thus `unfold(0)` has shape (1, 1) and `unfold(0, f)` constructs a lazy sequence. Both `unfold(_, f, 0)` and `memoize(unfold)(_, f, 0)` raise Arity. The same capacity rule applies after composition.

### 7.3 Library callbacks

Use ordinary §7.2 application for every callback. Check that the callback is a Function when its enclosing library call saturates. Check its own arguments only when actually invoked. An element callback receives one argument, a reduction step receives accumulator and item, and a comparator receives two items. An unfold step receives state, an iterate step receives the preceding value and an update receives the previous value or nil. A nullary body of breakable receives no arguments.

No implicit index, key or arity adjustment occurs. A callback with too few supplied arguments returns a partial, which is then used like any other result. A nullary mapper raises `Arity` when called. Write `map(|_| 4, xs)` for a constant. For positions use `zip(0.., xs) |> map(|[i,x]| i+x)`. For dictionary entries use `seq(d) |> map(|[k,v]| [k,f(v)]) |> dict`.

## 8. Iteration, demand and indexing

An Iterable is a List, Set, Dictionary, String, range or LazySequence. Enumeration yields List elements, String units, range terms and lazy items in order. A Set yields members and a Dictionary yields concrete `[key, value]` Lists in first-insertion order. This is the order used by uncons, seq, into, constructors and spread. Dictionary transformations in §9.3 operate on values while retaining keys. Reductions, searches and numeric aggregates on a Dictionary use its values in key order. Membership uses keys.

Each traversal begins at the start. A probe produces End, one item and a continuation, or an abrupt completion. End is permanent for that traversal. A yielded nil, false or empty collection is a real item. A continuation resumes without replaying earlier pulls. Each traversal of the original value recomputes using captured locations as they stand on demand. Each traversal of a continuation starts from its saved state. Independent positions may share references to mutable cells. Stop immediately once the consumer is answered.

```text
Probe(unfold(seed, f)):
    pair ← ? Apply(f, [seed])
    if pair is nil: return End
    if pair is not a List of length 2: raise Pattern
    return Yield(pair[0], unfold(pair[1], f))
```

The initial constructor executes no step. A single step may require several upstream probes. A filter on an infinite source may never produce even its first item.

### 8.1 Demand and termination

The two public traversal operations are `uncons` and `unfold`. A producer need not declare a length or prove termination. Consumers request items in order, stopping immediately on End, an abrupt completion or a satisfied request. Never evaluate a producer in advance to determine its length or whether it will finish. A step that emits nil as its item still yields one item.

A prefix request for zero items makes no probe. A request for n items stops after the nth yield without testing for End. A search can stop at a match. An operation that needs the end, including collection, spread, negative positional lookup and a bracket suffix, proceeds until End unless interrupted by an error or transfer. Such an operation on an infinite sequence can run forever or exhaust resources (§12). A host may cancel execution. Cancellation and timeouts do not produce a language value or a sequence error.

`limit(n, xs)` lazily truncates the output to at most n items. `take(n, xs)` materializes a prefix. Neither limits the upstream work needed to produce each item. For example `1.. |> limit(3) |> list` yields `[1, 2, 3]`, while `1.. |> filter(|_| false) |> limit(3) |> list` never obtains a first item.

Implementations may use stored collection sizes or direct range arithmetic. A bounded syntax range contains |end − start| items plus one if inclusive. Optimizations MUST preserve observable probes, including effects and failures in discarded items and incomplete zip rows. An independent traversal of a LazySequence cannot use a count learned by a previous traversal to skip its steps.

### 8.2 Position and slice algorithm

For a positional lookup require an Integer. For nonnegative i pull at most i + 1 items and return item i or nil. For negative i determine actual length n in one traversal and use n + i with no further normalization. Outside [0,n) return nil.

For slicing a List or String with a range key of start a, possible end b and inclusive flag c, use mathematical integers as follows.

```text
normalize(i) = i < 0 ? n + i : i
clip(i)      = min(n, max(0, i))
lo           = clip(normalize(a))
hi           = end absent ? n : clip(normalize(b) + (c ? 1 : 0))
result       = positions lo through hi − 1, empty when hi ≤ lo
```

Reassemble in forward order and preserve the receiver type. Range traversal direction does not reverse a slice. For example `"abcd"[1..-1]` is `"bc"` and `[1,2,3][1..=-1]` is `[2, 3]`.

### 8.3 Standard environment

Install the eleven operators and eleven public services once. The services are `int`, `memoize`, `unfold`, `breakable`, `require`, `split`, `upper`, `lower`, `md5`, `regex_match` and `regex_match_all`. The remaining 72 named operations have ordinary Santa definitions in the distribution. Evaluate those definitions in order using lexical scope, ordinary application and forward references (§6.1). Place the program in a fresh child frame. A program declaration can shadow a name without changing the bindings captured by earlier definitions. No reserved helper names, special callback invocation, catalog-injected guards or privileged language operations are needed.

An implementation MAY implement any operation directly while preserving its observable contract. The numbered rules decide conflicts. Preserve ordering, types, errors, identity, callback counts, termination, demand and control transfers. Report a library failure at the responsible program call, preserving failures in user callbacks at their origin.

## 9. Standard library

Each heading gives the public spelling, argument order, arity and ordinary result. A union uses `|`. Value means any value, Number means Integer or Decimal, Range means either syntax range, Lazy means LazySequence, Iterable means §8, and Sequence means Iterable except Dictionary. A parameter named f is a Function. The names in signatures document positional parameters and introduce no call-site syntax. A parameter named n is an Integer. Other untyped parameters accept Value unless narrowed in the contract. Variadic tails are written with two dots before the final parameter. Traversal follows §8.1. Check parameter types left to right before domain checks. Wrong types raise `Type`. Errors, ordinary callback calls, partial application, hashability and abrupt completions apply uniformly. All indices start at zero.

The machine-readable catalog and reference source in the distribution illustrate one implementation of this section. The public signatures below are authoritative.

The eleven Operator functions in §3 also belong to the immutable initial environment. Each has signature `op(left, right)`, fixed arity two, and exactly the return tags and errors of its corresponding binary operation in §5. Syntax always selects these functions independently of named bindings.

### 9.1 Conversion and inspection

#### `int(x)` → Integer | Nil

Integer is unchanged. Boolean yields 1 or 0. Decimal rounds to the nearest Integer with ties away from zero. For String trim Unicode White_Space at both ends, accept exactly an optional ASCII plus or minus followed by one or more ASCII digits, and convert in base ten. Invalid text gives nil. The valid text `"0"` gives Integer zero. Use `int(text) ?? 0` to request a fallback. Reject other tags.

#### `ints(s: String)` → List

Scan left to right for non-overlapping maximal occurrences of `-?[0-9]+` and apply int to each. Keep all runs regardless of magnitude and ignore intervening text. A leading zero never makes a valid run disappear. Thus `"3-4 +5"` gives `[3, -4, 5]`.

#### `into(target: List | Set | String | Dictionary, xs: Iterable)` → List | Set | String | Dictionary

Starting with target, apply push(item, current) to each enumerated item and use the result as the next target. Return the final target, preserving its kind. Stop at the first failure. This traversal installs no Break handler.

#### `list(xs: Iterable)` → List

Materialize xs in order, using `[key, value]` for each dictionary entry.

#### `set(xs: Iterable)` → Set

Insert each element of xs, collapsing duplicates.

#### `dict(xs: Iterable)` → Dictionary

For each enumerated item require it to be a List of exactly two values (`Pattern` on failure). Insert first as key and second as value, last duplicate winning.

#### `number?(x)` → Boolean

Return true exactly for Integer and Decimal. Inspect only the tag. Boolean and numeric text return false.

#### `id(x)` → Value

Return x unchanged, preserving identity.

#### `memoize(f)` → Function

Return a wrapper of the same remaining shape and its own initially empty cache. After saturation require a hashable List of arguments supplied to this wrapper, including variadic elements in order. Exclude values already stored by a wrapped partial. Cache keys use Equal, so `let f=memoize(list); [f(#[1,2]),f(#[2,1])]` gives `[[1, 2], [1, 2]]`. On a hit return the stored value. On a miss call f once and store its normal result including nil. Never cache an error, Break or incomplete computation. Recursive reentry before storage is a miss. Retain entries for the wrapper's lifetime subject to resource failure. Memoizing a function with effects skips those effects on cache hits.

### 9.2 Access and persistent modification

#### `get(k, xs: Iterable)` → Value

The evaluator implements subscript directly and get delegates to that operation. For Dictionary return the value of k or nil. For Set return k if present or nil. For List and String with Range k slice by §8.2. In remaining cases use positional lookup.

#### `collection?(xs)` → Boolean

Return true exactly for List, Set, String and Dictionary, the concrete targets of `into`. Inspect only the tag, without traversing the subject.

#### `positional?(xs)` → Boolean

Return true exactly for List, BoundedRange, UnboundedRange and LazySequence. These accept positional destructuring directly (§6.2). Inspect only the tag, without requesting an item.

#### `sequence?(xs)` → Boolean

Return true exactly for the Sequence tags, namely List, Set, String, BoundedRange, UnboundedRange and LazySequence. A Dictionary is iterable but requires explicit conversion here. Inspect only the tag, without requesting an item.

#### `iterable?(xs)` → Boolean

Return true exactly for the Iterable tags in §8, including Dictionary. Inspect only the tag. No traversal occurs.

#### `lazy?(xs)` → Boolean

Return true exactly for BoundedRange, UnboundedRange and LazySequence. No traversal occurs.

#### `uncons(xs: Iterable)` → List | Nil

Make one §8 probe. Return nil on End, otherwise a new List `[item, tail]`. List, String, Set and Dictionary tails retain their kind with the first element, unit, member or entry removed. A nonempty bounded range tail advances its start by the derived step, keeping its end and inclusivity. Derive direction afresh, including for a singleton. After the final term return the empty exclusive range with both endpoints at the old end. An open range advances by one. A lazy tail is a fresh LazySequence over the saved continuation. Thus `uncons([nil])` returns `[nil, []]`.

#### `seq(xs: Iterable)` → Lazy

Return a fresh lazy view of the iterable, equivalent to `unfold(xs, uncons)` after input validation. Construction performs no pull, including on an already lazy source.

#### `size(xs: Iterable)` → Integer

Count all elements of xs, counting entries for a Dictionary and units for a String. Traverse a lazy input once to End, preserving all callback effects. For example `size(unfold(0, |i| if i < 3 { [i,i+1] }))` returns 3.

#### `first(xs: Sequence)` → Value

Pull once. Return the first item or nil on End.

#### `second(xs: Sequence)` → Value

Skip one item and return the next or nil on End.

#### `last(xs: Sequence)` → Value

Return the last item of xs or nil if empty.

#### `rest(xs: Sequence)` → Sequence

Drop the first String unit and return the remaining String, empty if exhausted. Otherwise apply skip(1,xs).

#### `keys(d: Dictionary)` → List

List the keys of d in traversal order.

#### `values(xs: Iterable)` → Iterable

For Dictionary return a List of values in key order, preserving duplicates. For any other Iterable return xs unchanged, preserving identity.

#### `push(x, xs: List | Set | String | Dictionary)` → List | Set | String | Dictionary

Append x to a List, insert it in a Set or append Text(x) to a String. For a Dictionary require a concrete two-element List x (`Pattern` otherwise), then insert or replace its first element as key with its second as value. Return the updated collection of the same type.

#### `assoc(k, x, xs: List | Dictionary)` → List | Dictionary

Insert or replace k with x. For List require Integer k, normalize negatives once by length and raise `Domain` if still negative. Extend with nil through missing intermediate positions. Return the updated collection.

#### `update(k, f, xs: List | Dictionary)` → List | Dictionary

Validate the destination as for assoc. Call f with the old value, nil if absent, and assoc the result at k.

For a nil fallback use `update(k, |v| (v ?? 0) + 1, d)`. To distinguish a stored nil from absence, test `includes?(d, k)` first.

### 9.3 Transformation

For transform, map, filter and filter_map, visit once per source item with an element callback. Preserve List, Set and Dictionary shape, inserting retained results under their original keys for Dictionary and deduplicating for Set. String gives a List. Range and Lazy give a new LazySequence. On a pull, continue through discarded items until the next output or End. For eager inputs complete the traversal before returning.

#### `transform(f, xs: Iterable)` → Iterable

Call f exactly once per visited item. A nil result skips it. A concrete singleton List emits its element, including nil for `[nil]`. Any other result raises `Pattern` at that step. A Dictionary passes only its value to f and pairs a retained result with its original key. For example map is `transform(|x| [f(x)], xs)`.

#### `map(f, xs: Iterable)` → Iterable

Emit f's result for every item, including nil and false.

#### `filter(f, xs: Iterable)` → Iterable

Emit the original item exactly when f's result is truthy.

#### `filter_map(f, xs: Iterable)` → Iterable

Emit f's result exactly when that result is non-nil. Preserve false, both zeros and all empty values. Check hashability only on insertion. Never call f twice to test and emit.

#### `flat_map(f, xs: Iterable)` → List | Lazy

Flatten exactly one level. Each callback must produce a List, Range or Lazy, otherwise raise `Type` when that result is encountered. Call f once per visited outer item, using Dictionary values. Exhaust the current group before requesting the next outer item. For a List, String, Set or Dictionary source return a List eagerly. For Range or Lazy input return a fresh LazySequence. Only open a group on demand, skipping empty groups in order. For example `flat_map(_ * 2, [[1,2]])` yields `[1, 2, 1, 2]` by List repetition. `list(flat_map(|x| [x,x], 1..3))` yields `[1, 1, 2, 2]`. With infinite groups, request a lazy source first. `seq([3]) |> flat_map(repeat) |> take(3)` yields `[3, 3, 3]`.

#### `each(f, xs: Iterable)` → Nil

Breakable. Invoke f for each element in order, discarding results. Return nil on End or Break.

### 9.4 Reductions and search

A reduction step calls f with the current accumulator and the next element as in §7.3, replacing the accumulator with the result. Fold, reduce and eager scan are breakable. A Break returns its operand immediately without postprocessing. The function `each` uses the same handler, discards the operand and returns nil. Collection constructors, searches and numeric aggregations install no handler.

#### `breakable(f)` → Value

Call f() once with ordinary application under a fresh dynamic Break handler. Remove the handler on exit. Return its normal result or the payload of the first Break that reaches it, including nil. A required argument left open by f() produces a partial as usual. Neither errors nor ordinary returns are intercepted by this handler.

#### `require(ok: Boolean, code: String)` → Nil

Accept exactly the codes `Type`, `Arity`, `Pattern`, `Domain`, `Empty`, `Hash`, `Numeric`, `ZeroDivision` and `Regex`. An unsupported code raises `Domain` even on success. If ok is true return nil. Otherwise terminate with the given error at the call. This function never recovers from an error.

#### `reduce(f, xs: Iterable)` → Value

Use the first item as accumulator, raising `Empty` if absent. Step through the rest and return the final accumulator. A singleton requires no calls.

#### `fold(seed, f, xs: Iterable)` → Value

Step from seed through all items. Return the final accumulator or seed for empty input.

#### `scan(seed, f, xs: Iterable)` → Value

Emit seed, then each successive accumulator. A Break reaching eager scan returns its payload directly, of any tag. A concrete input gives an eager List, including `[seed]` for empty input. A range or Lazy gives a fresh LazySequence. Emit seed before pulling any item. Each later step probes one input item and calls f once if present. Deferred steps run under the consumer’s active handlers. Construction installs no persistent Break handler.

#### `find(f, xs: Iterable)` → Value

Return the first original item for which f is truthy, nil on exhaustion.

#### `find_map(f, xs: Iterable)` → Value

Return the first non-nil result of f, including false or zero, and nil on exhaustion. Call once per visited element.

#### `count(f, xs: Iterable)` → Integer

Count items in xs for which f is truthy.

#### `any?(f, xs: Iterable)` → Boolean

Return true at the first truthy result of f, false on exhaustion.

#### `all?(f, xs: Iterable)` → Boolean

Return false at the first falsey result of f, true on exhaustion.

#### `includes?(xs: Iterable, x)` → Boolean

For Dictionary test key presence, even for stored nil. For Set test membership. For String require String x and look for a contiguous scalar substring, including the empty substring. For Range test Integer membership arithmetically, returning false for other tags. On an open range `a..` membership means x ≥ a. On a bounded range use its direction and endpoint inclusion. Otherwise search for the first Equal item. Return false when exhausted.

#### `excludes?(xs: Iterable, x)` → Boolean

Negate includes? with identical evaluation, validation and demand.

### 9.5 Aggregation

#### `sum(xs: List | Set | Dictionary | Range | Lazy)` → Number

Traverse once, validating each item as pulled and immediately rejecting the first nonnumeric item with Type. Finish validation before reporting conversion or arithmetic errors. If any item is Decimal, add all values converted to Decimal in traversal order from 0.0, even those before the first Decimal. Otherwise add as Integers from 0. Empty input gives Integer 0. Implementations may buffer values to choose the type without repeating effects.

#### `max(x, ..more)` → Value

With one argument require a List, Set, Dictionary, Range or Lazy. Use Dictionary values. With two or more use the arguments themselves after ordinary argument evaluation. Pull the first item as the candidate, returning nil on End. Then pull one item at a time and immediately compare it to the candidate before requesting another. Replace the candidate only for a strictly larger item. Stop on any error or transfer. A singleton performs no comparison. Install no Break handler. Thus `max(map(|i| if i==2 { 1/0 } else { [1,"a"][i] },0..3))` raises Type on the second item without evaluating the third.

#### `min(x, ..more)` → Value

As max, replacing only for a strictly smaller candidate.

### 9.6 Sequence operations

#### `skip(n, xs: Sequence)` → Sequence

Require n ≥ 0 (`Domain` otherwise). Drop at most n items. List, String and Set return the same kind. Strings drop units and Sets drop the earliest members. For BoundedRange with items remaining advance the start by n original steps, preserve the endpoint and inclusive flag, then derive direction again. Thus `skip(1,3..=2) == 2..=2` is true. This applies also to rest, uncons and bracket tails. On exhaustion return the empty exclusive descriptor with both endpoints at the old end and step +1, including for empty input. Open ranges and Lazy yield a LazySequence dropping on the first demand of each traversal. Pull through the skipped prefix even if no item remains. Stop immediately on End. A consumer making no request triggers no drop.

#### `limit(n, xs: Iterable)` → Lazy

Require n ≥ 0 (`Domain` otherwise). Return a fresh LazySequence. Construction validates both arguments without probing xs. At zero remaining items answer End without probing. Otherwise probe xs once. On End stop, on Yield emit the item and continue with the returned tail and one fewer remaining item. Dictionary input enumerates entries. Strings yield units. An early End never pads the result.

#### `take(n, xs: Sequence)` → List | String

Require n ≥ 0 (`Domain` otherwise). Return up to n items in traversal order as a List, except that a String gives the corresponding String prefix in units. Stop at End or n, whichever comes first.

#### `by(n, xs: Sequence)` → List | String | Lazy

Require n > 0 (`Domain` otherwise). Retain source positions 0, n, 2n and so on. The source determines direction and endpoint inclusion. For List or Set return a List in traversal order. For String rejoin the selected units. For Range or Lazy return a fresh LazySequence. Pull the first item only when requested. For each subsequent output skip n−1 items then pull one, stopping on End. All skipped source effects occur. A request that discovers End can consume a trailing incomplete stride. `10..1 |> by(2) |> list` gives `[10, 8, 6, 4, 2]`. This operation is independent of the signed inclusive `range` constructor.

#### `sort(f, xs: Sequence)` → List

Collect xs into a List once before comparing. Stable order. A Boolean comparator specifies that its first argument strictly precedes its second. An Integer comparator specifies this by a negative result. Raise `Type` for any other result. Thus `sort(<, [3,1,2])` gives `[1, 2, 3]` and `sort(>, [3,1,2])` gives `[3, 2, 1]`.

For deterministic callback order, start with singleton runs. Merge adjacent runs in pairs left to right, carrying a spare run unchanged. At each comparison call f(rightHead, leftHead) once. Take the right head if the answer is true or a negative Integer, otherwise the left. This preserves ties for strict predicates. When either run is exhausted append the remainder without further calls. Repeat until at most one run remains. Empty gives empty. Even an inconsistent comparator follows this schedule. Sorting `[3,1,2]` with `<` compares `(1,3)`, `(2,1)` and `(2,3)` in that order.

#### `reverse(xs: Sequence)` → List | String

Collect xs once and reverse traversal order. Return joined units for String, a List otherwise.

#### `rotate(n, xs: Sequence)` → List

Collect xs into a List once. Move item i to (i + n) mod length using nonnegative mod. Positive rotates right, negative left. Empty yields empty.

#### `chunk(n, xs: Sequence)` → List | Lazy

Require n > 0 (`Domain` otherwise). Partition from the start into consecutive nonempty chunks of n, retaining a shorter final chunk. List and Set inputs give a List of Lists. For a Set, use first-insertion order after duplicate removal. String input gives a List of Strings of consecutive original units. Range and Lazy inputs yield a fresh lazy sequence of Lists. Pull up to n items on demand for each chunk. Never probe ahead after a full chunk. An early End after a partial chunk is remembered. Empty gives empty.

#### `union(x, ..more)` → Value

With one argument require a List of input collections. Otherwise each argument is one collection. Process groups left to right. Each must be a Sequence. Check every group tag before pulling any group. The outer loop is a breakable fold. Insert all their items in order. Return a Set on normal exhaustion or the unmodified payload of a caught Break, of any tag. No input collections gives an empty Set via `union([])`.

#### `intersection(x, ..more)` → Set

Use the union calling convention and validation order with Sequence inputs. Materialize groups in order without a Break handler before reducing. Convert each to Set, then keep members present in all, in the order of the first Set. Zero collections gives an empty Set.

### 9.7 Generators

#### `zip(xs: Sequence, ..more)` → List | Lazy

Require each argument to be a Sequence. Open independent cursors. If any input is Range or Lazy return a fresh LazySequence, otherwise return a List. For each requested row pull once from each source left to right. Stop immediately on the first End, discarding any partial row without probing later sources. Preserve effects and abrupt completions from earlier columns, even when a later column is empty. Emit each complete row as a List, including singleton rows for one input. A prefix consumer that has received its requested rows never starts the next row. For example `list(zip(map(|x| 1/0, 1..), []))` raises ZeroDivision. Reversing the columns yields `[]`.

#### `repeat(x)` → Lazy

Emit x indefinitely, preserving identity.

#### `cycle(xs: Sequence)` → Lazy

Collect xs into a List once at construction. Repeatedly emit the same items in original order. Empty input yields an immediately exhausted sequence.

#### `iterate(f, seed)` → Lazy

Emit seed. Each subsequent pull computes and emits f(previous).

#### `unfold(seed, f)` → Lazy

Return a fresh LazySequence following §8. Each traversal starts with state equal to seed. On each pull call f once with the current state. A nil result ends the traversal permanently. Otherwise require a List of exactly two values (`Pattern` on failure), emit its first element and retain its second as the next state. Either element may be nil. The seed itself is never emitted automatically. Callback type is checked at saturation, result shape only on demand. For example `unfold([0,1], |[a,b]| [a,[b,a+b]]) |> take(6)` yields `[0, 1, 1, 2, 3, 5]`.

#### `combinations(n, xs: Sequence)` → Lazy

Require n ≥ 0 (`Domain` otherwise). Collect xs once at construction, even for n = 0. Enumerate strictly increasing n-tuples of indices in lexicographic order. Emit each selection as a List, even when values coincide. Stop when no next index tuple exists. If n exceeds length emit nothing. For n = 0 emit exactly one empty List.

#### `range(a: Integer, b: Integer, step: Integer)` → Lazy

Reject zero step or (b − a) × step < 0 with `Domain` at construction, using exact arithmetic. Emit a + i × step for i starting at zero through floor(|b − a| / |step|). Include reachable b. Equal endpoints give one item for any nonzero step. This is a finite LazySequence. Syntax ranges are described in §5.

### 9.8 Numbers and bits

#### `abs(x: Number)` → Number

Return x if nonnegative, otherwise unary negation. Preserve the input type.

#### `signum(x: Number)` → Integer

Return −1 for negative, 0 for zero and 1 for positive.

#### `vec_add(a: List | Range | Lazy, b: List | Range | Lazy)` → List

Collect a then b once each. Require equal lengths (`Domain` on mismatch before checking elements). Require numbers in each corresponding pair and append their numeric sum using §5. For deliberate truncation combine `zip` with `map`.

#### `bit_and(a: Integer, b: Integer)` → Integer

On the two infinite sign-extended representations set exactly the bits present in both and interpret as signed.

#### `bit_or(a: Integer, b: Integer)` → Integer

Set bits present in either operand, using infinite sign extension.

#### `bit_xor(a: Integer, b: Integer)` → Integer

Set bits present in exactly one operand, using infinite sign extension.

#### `bit_not(a: Integer)` → Integer

Complement every bit, giving −1 − a.

#### `bit_shift_left(a: Integer, n)` → Integer

Require n ≥ 0 (`Domain` otherwise). Return a × 2^n exactly.

#### `bit_shift_right(a: Integer, n)` → Integer

Require n ≥ 0 (`Domain` otherwise). Arithmetic shift with sign extension, equivalent to floor(a / 2^n).

### 9.9 Text

#### `lines(s: String)` → List

Split on LF or CRLF as a single delimiter. Keep lone CR and interior empty fields. Remove exactly the final synthetic field if the last delimiter terminates the string. Empty input yields `[]`. A single LF yields `[""]`.

#### `split(sep: String, s: String)` → List

For empty sep return the units of s. Otherwise split at all leftmost non-overlapping literal occurrences. Retain all fields, including leading, interior and trailing empties. An absent separator gives `[s]`.

#### `replace(old: String, new: String, s: String)` → String

Replace every leftmost non-overlapping literal occurrence without rescanning replacements. For empty old insert new at each unit boundary, including both ends (once for empty s).

#### `join(sep: String, xs: Sequence)` → String

Consume xs in traversal order. Convert each item with Text and concatenate with sep between adjacent items only. A String supplies its extended grapheme clusters, so `join("-", "abc")` yields `"a-b-c"`. Empty gives the empty String.

#### `upper(s: String)` → String

Apply Unicode default full uppercase conversion, including expansions, without locale-specific tailoring.

#### `lower(s: String)` → String

Apply Unicode default full lowercase conversion, including contextual rules, without locale-specific tailoring.

#### `md5(s: String)` → String

Return the RFC 1321 MD5 digest of the exact UTF-8 bytes of s as 32 lowercase hexadecimal characters in digest byte order. This compatibility function is for puzzle inputs.

#### `regex_match(pattern: String, s: String)` → List

Search using §9.10. For the first match return only captured Strings in opening-parenthesis order, substituting nil for a group that did not participate. A participating empty capture gives `""`. If the pattern has no captures return the whole match as the only element. Return `[]` exactly when nothing matches.

#### `regex_match_all(pattern: String, s: String)` → List

Return whole non-overlapping matches as Strings in search order, ignoring groups. Resume at the previous end. After an empty match advance by one scalar, terminating if already at the end.

### 9.10 Regular expressions

The following language operates on the decoded pattern String. Thus a source literal `"\\w+"` supplies three pattern scalars. Reject unsupported syntax and invalid patterns with `Regex` before searching. This includes lookahead, lookbehind and backreferences, even if the host regex engine accepts them.

* A pattern is one or more alternatives separated by `|`. Each alternative is a possibly empty sequence of atoms, each optionally quantified. A bare scalar matches itself except the metacharacters `\ . ^ $ | ? * + ( ) [ ] { }`. Dot consumes one scalar except LF. `^` and `$` assert absolute start and end. Parentheses enclose a capturing pattern. `(?:...)` groups without capture.
* Outside and inside classes, backslash escapes a metacharacter, hyphen or slash literally. `\n \r \t \f` denote LF, CR, tab and form feed. `\d` is Unicode Decimal_Number, `\s` is White_Space and `\w` is the union of Alphabetic, Mark, Decimal_Number, Connector_Punctuation and Join_Control. Uppercase forms complement those sets. Outside classes `\b` asserts a transition between word and nonword, treating outside the input as nonword. `\B` asserts its complement. No other escapes.
* A class encloses one or more scalar literals, escapes or ascending inclusive scalar ranges in brackets. Initial `^` complements the union. Only unescaped closing bracket ends the class. Unescaped hyphen between items forms a range requiring single scalar endpoints. Leading or trailing hyphen is literal. Parse left to right, consuming each range before starting the next item. A remaining unescaped hyphen that is neither first nor last and lacks an unconsumed left endpoint is invalid. Thus `[a-b-c]` raises Regex.
* `? * + {m} {m,} {m,n}` give repetition intervals 0–1, 0–unlimited, 1–unlimited, m–m, m–unlimited and m–n. Counts use nonempty ASCII digits and m ≤ n. Assertions cannot be quantified directly. A single following `?` makes repetition reluctant.
* Search candidate starts in scalar order including the end. At each start try alternatives in source order, concatenations left to right and repetitions by trying another iteration before stopping (reverse these choices for reluctant forms). Respect limits. After a zero-width iteration stop repeating that atom once its minimum is satisfied. Backtrack on failure, restoring candidate position and captures at each choice. Keep the first complete success. Initialize groups as absent. Entering a repeated atom clears its enclosed captures for that iteration, including its own group. A closing capture stores the substring consumed by that group on this path. Equivalent search algorithms are permitted.


## 10. Advent of Code runner

### 10.1 Validation

A section declares a deferred Suite. Allow at most one each of `input`, `part_one` and `part_two` and any number of `test` sections at program level. Only test accepts an attribute, exactly `@slow`. A test requires a block containing ordinary helper items, at most one input and at most one expected value per part. Require at least one expectation and a corresponding top-level solution for every expectation, even for a skipped test. All other sections, attributes, duplicate singletons or nesting raise `Section` before execution. A host with registered extra handlers validates its own names separately.

### 10.2 Run

1. Register sections without evaluating them. Execute ordinary top-level items once in source order. A script with no parts produces the last ordinary value, nil if none. Skip section declarations during ordinary execution. Execute ordinary let declarations normally.
2. For a solution evaluate the input Suite once, if present, in a fresh frame over the resulting program environment. Bind its result as immutable `input` for the parts. Omitting the section adds no binding. Lookup remains lexical, including inside helpers defined before this binding. A helper defined at top level must receive the section input as an argument if it needs that binding. Each Suite has its own local frame. Discard input-local declarations when the Suite returns.
3. Snapshot after input. Execute the declared parts in order one then two, each from an independent copy of that snapshot. Preserve aliasing within each copy, including closures, lazy captures, memo tables and mutable cells reachable through input. A mutation or cache fill in one part cannot affect another. External effects such as console messages persist in execution order.
4. Return the present part values. Never run test fixtures in this mode.

A snapshot preserves logical identities created before the split, recursively through captured environments, containers, continuations and cache entries. Snapshotting never counts as constructing a function or sequence. Allocate new identities independently in each branch, even at the same source site. Mutable storage, including memo table updates, is isolated per branch. This rule also applies when comparing values from different test branches.

### 10.3 Test

In test mode skip the real input entirely. Process tests in declaration order. Skip slow tests before any evaluation for them unless slow tests are enabled. For each active test start from a fresh program, execute ordinary top-level items then ordinary test helpers in their own frame. Evaluate its local input once if present. Each Suite, including a bare expression after a colon, runs in a fresh frame. Discard that frame on exit, preserving returned values, captured locations and mutations of outer cells. Bind the input result immutably. A missing fixture adds no binding. An unresolved use of input raises `Name`.

Take the fixture snapshot after setup and local input, retaining mutations of outer cells. Visit only asserted parts, one before two. For each part perform these operations in order.

1. Evaluate the expectation to completion in an independent copy of the snapshot, with the program, test helpers and any fixture input visible.
2. Only after success evaluate the solution in another independent copy of the original snapshot. Expose the program and any fixture input. Do not expose test-local helpers through lexical lookup.
3. Compare using Equal before display conversion. Record the assertion and continue even after a mismatch. Returning the same pre-snapshot closure or lazy sequence on both sides passes. Constructing one independently on each side fails.

Any language error immediately aborts the run, including before starting the solution if the expectation failed. A test passes exactly if all its assertions pass. With zero tests there is no execution and the result succeeds with all counts zero.

```santa
let totals = split("\n\n") >> map(ints >> sum)
part_one: totals(input) |> max
part_two: totals(input) |> sort(>) |> take(3) |> sum

test: {
  input: "1000\n2000\n3000\n\n4000\n\n5000\n6000\n\n7000\n8000\n9000\n\n10000"
  part_one: 24000
  part_two: 45000
}
```

## 11. Command line and host interface

### 11.1 Invocation

Accept one file path, `-e SOURCE` (`--eval`) or standard input when neither is supplied. Accept options before the path in any order. `-t` (`--test`) selects §10.3, otherwise §10.2. `-s` (`--slow`) requires test mode. `-o FORMAT` (`--output`) selects text (default), json or jsonl. `-v` (`--version`) with optional output format gives the implementation and its version. `-h` (`--help`) gives usage. Invalid combinations, missing option arguments, repeated options, unreadable source files and unsupported options give a diagnostic on stderr and exit 1. A CLI MAY document additional tooling options. CLIs with Tinsel reserve initial `fmt` and `check` arguments. They forward the command, arguments, standard streams and exit status to Tinsel independently of execution. Look for a sibling `tinsel` executable first, then search PATH. If unavailable, report the missing tool on stderr and exit 2. Use `santa -- fmt` or `santa -- check` to run a file named after a command. See [Formatting Santa §20](formatting.md#20-tinsel) for the formatter. Static analysis is advisory and does not change execution.

The following are the complete standard forms. Switch order within the options is free. Each option occurs at most once across its two spellings. An option taking a value consumes the next argument verbatim, including an empty source or a leading dash. No combined short flags or attached values are required.

| Form | Accepted arguments |
| --- | --- |
| Run or test | Optional output, test, slow (with test) and one source. Eval is an option. A path is the final argument, optionally preceded by `--` to treat the next token as a path even if it starts with a dash. A bare `--` is invalid. With no source use stdin. |
| Version | Version with optional output only |
| Help | Help alone |

Reject options after a path. For any invocation failure, including failure to open a source, leave stdout empty regardless of format. Invalid UTF-8 in a readable program is a language error, except that a CLI MAY treat a command-line argument that is not valid UTF-8 as an invocation failure.

Exit 0 on success including skipped tests, 2 on any language error and 3 on completed tests with one or more mismatches. A later language error takes priority over a mismatch. Text mode reports script result, labelled part results or test outcomes and summary, plus output events in order and diagnostics on error. Styling and timing presentation are implementation-defined. Structured modes reserve stdout for UTF-8 JSON (RFC 8259) and use Display strings for language values including nil.

In text mode print the script value using Display on its own line, or one labelled Display per declared part in execution order. Print each one-based test index and outcome (pass, fail or skip) on its own line in order, then the total, passed, failed and skipped counts including zeros. After the outcome of a failed test show the expected and actual Display of each mismatched part. Print console events on stdout and diagnostics on stderr. Help includes the supported source forms and switches. Text version includes the implementation name and version separated by whitespace. Print a diagnostic as described in §11.5. Other wording, colors and optional timing lines are free.

### 11.2 External functions

* `puts(..xs)` returns nil. With arguments emit one console event containing Text of each argument joined by one space. In text mode append a newline. With no arguments emit nothing.
* `read(path: String)` returns a UTF-8 String with line endings preserved. Reserve only the exact `aoc://` prefix and ASCII case-insensitive `http://` and `https://` prefixes for remote reads. Other spellings such as `http:foo` and `aoc:2024` are local paths. For local files resolve relative paths against the source file's directory, or the working directory for inline and stdin. For absolute HTTP(S) URLs perform GET without puzzle credentials. Follow up to five HTTP(S) redirects (301, 302, 303, 307 or 308), resolving Location against the current URL and rechecking access policy at every hop. A missing or invalid target or an exceeded limit yields nil. Require a final 2xx response. Missing data, denied access, malformed URLs, decoding failures and transport or service failures yield nil. Host access restrictions MUST be documented.
* For `aoc://YEAR/DAY` require the entire spelling, with exactly four ASCII year digits from 2015 and one or more ASCII day digits representing 1–25. Allow leading day zeros. Reject suffixes, queries, fragments, signs and other spellings with nil. Use canonical unpadded numbers for both lookup and GET. Check `aoc{year}_day{day}.input` in the same base directory as local reads, including inline and stdin. Return a cached file verbatim as UTF-8. An unreadable or invalid cached file yields nil without a request. A missing file or a directory occupying its name is a cache miss. On a miss require a nonempty `SANTA_CLI_SESSION_TOKEN`. GET `https://adventofcode.com/{year}/day/{day}/input` with the session cookie restricted to that origin. Never echo credentials. For this authenticated request accept only a direct 2xx response. Decline all redirects, including same-origin redirects, without sending a second request. Cache a successfully decoded response byte for byte when writable. Cache failure leaves the result unchanged. Absent credentials on a miss give nil.
* An optional REPL uses a persistent program environment across submissions. Its `env()` prints visible user bindings and returns nil. Presentation, web bridges and additional host handlers are outside the portable interface.

### 11.3 JSON

Emit one object. In both structured formats reject duplicate field names and non-JSON numbers. The following schemas use field names literally. Omit undeclared parts. All durations and timestamps are nonnegative integer milliseconds. Measure timestamps from CLI start, in nondecreasing order. Every completed run includes `status` equal to `"complete"` and `console`, an ordered array of objects with `message` String and `timestamp_ms` for all emitted events across the run.

* `type` equal to `"script"` requires `value` and `duration_ms`.
* `type` equal to `"solution"` requires one field per declared part named `part_one` or `part_two`. Each contains `status` equal to `"complete"`, `value` and `duration_ms`.
* `type` equal to `"test"` requires `success` (Boolean, true exactly when failed is zero), `summary` and `tests`. The summary contains integer counts `total`, `passed`, `failed` and `skipped` of tests, counting each once. The tests array has one record per test with one-based `index`, Boolean `slow` and `status` equal to `"skipped"` or `"complete"`. A completed record includes exactly the expected part fields, each containing Boolean `passed` and Display strings `expected` and `actual`. Skipped records have no part fields.
* Errors replace the whole result with `type` equal to `"error"`, `code` from §12, nonempty String `message`, `location` with positive integer `line` and `column`, and `stack`, an innermost-first array of frames with a nonempty String `function` and positive integer `line` and `column`. Use the offending token or operator, or the responsible call site for a library failure. Use `<lambda>` and `<top-level>` for anonymous and program frames. Static errors have empty stacks. Tail-eliminated frames may be absent. When a location or frame lies in an imported file, add `file` to that object, the normalized path of the file relative to the directory of the entry source, with slash separators. Omit it for the entry source.
* Version emits only nonempty strings `reindeer` and `version`. Implementations MAY supply extra diagnostic metadata on run objects without changing required fields.

```json
{"type":"script","status":"complete","value":"\"hello\"","duration_ms":0,"console":[]}
```

#### Diagnostic anchors

* Count positions by §2, including EOF immediately after the last scalar. Use the offending token for static errors and the start of a numeric literal for overflow. A missing token points at the unexpected token or EOF. Use the name for failed lookup or assignment, the operator for arithmetic failure, the opening bracket for subscript failure, and the first token of the failing subpattern for a binding mismatch. For example, `let [Integer(x)] = [false]` fails at column 6. A contract violation in a standard library binding uses the public call site under the following rule. Anchor uncaught transfers at the return or break keyword, and literal Hash errors at the offending key or member expression.
* Locate a `Section` error at the start of the declaration it concerns, including its attribute. That is the misplaced or marked section itself, the second of two duplicates, the test without a block or an expectation, and the first unmatched expectation in source order for a missing solution, including in skipped tests. Only a section directly in the block of a test is an expectation. When several errors apply, report the earliest position (§12) and there the first one in the order of §11.5. Use the backslash for an invalid or incomplete escape, the offending separator or suffix for a malformed number, and the leading underscore for an invalid identifier. Where a set lacks a separator, use the unexpected token beginning the next item.
* For a direct call use the first token of the callee expression. For an operator used as a function use its operator token at a direct call or the invoking call site when passed as a value. For a partial use the saturating call. Use the operator token for a pipeline invocation, the opening grave for a backtick invocation and the call of the composed function for its internal dispatch. A delayed library contract failure retains the responsible construction site even if a different consumer forced it. Errors inside a user callback retain their own origin. When a lazy producer invokes a user callback, the caller frame points to the operation that requested the item, even when the producer was constructed in a different function. A spread requests items at its `..` token. When a positional pattern forces an item, use the opening bracket of the pattern doing that work, including a nested pattern or an `if let` subject.
* A runtime stack ends with `<top-level>`, including for section execution. Its first frame gives the failing location. Each subsequent frame gives the call site in the caller that entered the preceding retained frame. Keep the original binding name of a directly let-bound function (§6.1), including a memoized lambda. Use `<lambda>` for other user lambdas. Initializing a module adds no frame. A position in the top level of the module belongs to the frame of the function containing the import, both for an error raised there and for a call made there. Omit implementation, standard library, partial, composition and memo wrapper frames. When omitting tail frames retain the call site that entered the eliminated chain. A stack of more than 1,024 frames MAY keep only its innermost frames, at least 100 of them, and the final `<top-level>`. Static errors have an empty stack. Errors replace the result, with no part, test, success, status or value fields.

### 11.4 JSON Lines

Emit one JSON value per LF-terminated line. Version and pre-execution errors use one batch object. Otherwise begin with the §11.3 object template for the run, replacing statuses by `"pending"`, values, durations, assertions and success by null, console by an empty array and summary counts except total by zero. Include test indices and slow flags. Omit skipped assertion fields.

Each subsequent line is a nonempty RFC 6902 JSON Patch array. Use `replace` on existing fields and `add` for `/console/-` or `/error`. Change the root to `"running"` before execution. Transition each active part of a solution or test record through running to complete in execution order. A skipped test moves directly to skipped. Update associated results and counts on completion. Append console events when emitted. Flush at each transition. Finish by completing the root, producing the batch result apart from timing. On failure set root status to `"error"` and add `error` containing the §11.3 error fields excluding type. Preserve earlier results. Emit nothing after a terminal patch.

```jsonl
{"type":"script","status":"pending","value":null,"duration_ms":null,"console":[]}
[{"op":"replace","path":"/status","value":"running"}]
[{"op":"replace","path":"/value","value":"42"},{"op":"replace","path":"/duration_ms","value":0},{"op":"replace","path":"/status","value":"complete"}]
```

Use one transition per flushed line. Publish the root start by itself. Start a part immediately before its Suite and an active test before its setup. A test record is the unit of progress, including both assertions. Finish a child and publish its results and updated counts in one patch before moving on. Console events append in their emitting phase. Complete the root separately, setting script value and duration or test success in this last patch. On a runtime failure preserve all completed children and counts. An active child stays running with its unfinished fields null. Later children stay pending. Publish the root error and its payload together.

The portable patch subset allows replacement of a status, associated result or summary counts, and equivalent replacements of the current child, tests array or summary object. Other children, total, indices and slow flags stay unchanged. Existing additional root diagnostic fields may be replaced as whole values. Use RFC 6901 escaping for their names. Do not replace a target twice in a patch. Use only the two add paths specified above, appending each event once. A transition cannot be hidden inside a later transition in the same patch. The following examples show a skip followed by an error after a mismatch, then a separate failure in part two.

~~~text
part_one: 1
@slow test: { part_one: 0 }
test: { part_one: 9 }
test: { part_one: 1/0 }
~~~

~~~jsonl
{"type":"test","status":"pending","console":[],"success":null,"summary":{"total":3,"passed":0,"failed":0,"skipped":0},"tests":[{"index":1,"slow":true,"status":"pending"},{"index":2,"slow":false,"status":"pending","part_one":null},{"index":3,"slow":false,"status":"pending","part_one":null}]}
[{"op":"replace","path":"/status","value":"running"}]
[{"op":"replace","path":"/tests/0/status","value":"skipped"},{"op":"replace","path":"/summary/skipped","value":1}]
[{"op":"replace","path":"/tests/1/status","value":"running"}]
[{"op":"replace","path":"/tests/1/part_one","value":{"expected":"9","actual":"1","passed":false}},{"op":"replace","path":"/tests/1/status","value":"complete"},{"op":"replace","path":"/summary/failed","value":1}]
[{"op":"replace","path":"/tests/2/status","value":"running"}]
[{"op":"replace","path":"/status","value":"error"},{"op":"add","path":"/error","value":{"code":"ZeroDivision","message":"Cannot divide by zero.","location":{"line":4,"column":20},"stack":[{"function":"<top-level>","line":4,"column":20}]}}]
~~~

~~~text
part_one: 42
part_two: 1/0
~~~

~~~jsonl
{"type":"solution","status":"pending","console":[],"part_one":{"status":"pending","value":null,"duration_ms":null},"part_two":{"status":"pending","value":null,"duration_ms":null}}
[{"op":"replace","path":"/status","value":"running"}]
[{"op":"replace","path":"/part_one/status","value":"running"}]
[{"op":"replace","path":"/part_one/status","value":"complete"},{"op":"replace","path":"/part_one/value","value":"42"},{"op":"replace","path":"/part_one/duration_ms","value":1}]
[{"op":"replace","path":"/part_two/status","value":"running"}]
[{"op":"replace","path":"/status","value":"error"},{"op":"add","path":"/error","value":{"code":"ZeroDivision","message":"Cannot divide by zero.","location":{"line":2,"column":12},"stack":[{"function":"<top-level>","line":2,"column":12}]}}]
~~~

### 11.5 Messages

A diagnostic says what went wrong in the words below. The same text is the `message` of a structured error. T is a piece of source, N a name or operator and *type* a phrase for the type of a value.

| Error | Message |
| --- | --- |
| Syntax, at a token | Did not expect `T` here. |
| Syntax, at the end | The program ends too early. |
| Syntax, decoding | The program is not valid UTF-8. |
| Numeric | This number is out of range. |
| Section, misplaced | `N` cannot go here. |
| Section, attribute | Only `test` can be marked, and only as `@slow`. |
| Section, repeated | `N` appears twice. |
| Section, test without a block | `test` needs a block in braces. |
| Section, no expectation | This test has nothing to check. |
| Section, no solution | There is no `N` to test. |
| Import | Cannot import T. |
| Import, cyclic | Importing T leads back to itself. |
| Name, unresolved | Unknown name `N`. |
| Name, uninitialized | `N` has no value yet. |
| Immutable | Cannot change `N`. Declare it with `let mut` to allow that. |
| Arity | `N` takes 2 arguments, but got 3. |
| Type, call | Cannot call *type*. |
| Type, binary operator | Cannot use `N` on *type* and *type*. |
| Type, operator with one operand | Cannot use `N` on *type*. |
| Type, subscript | Cannot look up *type* in *type*. |
| Type, spread | Cannot spread *type*. |
| Type, tag test | Expected *type*, but got *type*. |
| Type, library argument | `N` needs *type*, but got *type*. |
| Type, elsewhere in a library function | `N` got a value of the wrong type. |
| Pattern, List pattern | Expected a List, but got *type*. |
| Pattern, Dictionary pattern | Expected a Dictionary, but got *type*. |
| Pattern, library function | `N` got a value of the wrong shape. |
| ZeroDivision | Cannot divide by zero. |
| Domain | `N` got a value out of range. |
| Empty | `N` needs at least one item. |
| Hash | Cannot use *type* as a key or a Set member. |
| Regex | `N` got an invalid pattern. |
| Control | `return` has no function to leave. |
| Control, break | `break` has nothing to stop. |
| Resource | Free wording. |

* T is the token at the error position, or the single scalar there if the source cannot be split into tokens at that point. Of a token that spans lines use the first line. For Import it is the path as written, with its quotes.
* A type reads nil, a Boolean, an Integer, a Decimal, a String, a List, a Set, a Dictionary, a range, a lazy sequence or a function. A pattern names its own tag this way, except that a test for one kind of range that meets the other names them, a bounded range and an open range.
* A library argument needs what its signature in §9 accepts. Number reads a number, Iterable a collection or sequence, Sequence a sequence and Lazy a lazy sequence. Join alternatives as in "a List, Set or Dictionary". The function `read` needs a String. Report the first argument that does not fit. If all of them fit, use the message for elsewhere.
* A failure of `require` called by the program reads "A `require` check failed." Inside the library the message names the function that the program called.
* In Arity, N is the name used in a stack frame (§11.3), an operator or a library name. Any other function reads "This function". Count the arguments this call can still accept and those it supplies, placeholders included. Write "1 argument" and "no arguments".
* Hash names the type that is not hashable, also when it lies inside a List.
* After an unresolved name add "Did you mean `M`?" if a similar name exists. Consider every other name written in the same file, except keywords and section labels, then the library names in §9 order, `puts` and `read`. Compare by the number of single scalar insertions, deletions and replacements. Accept one change for an unknown name of three or four scalars, two for a longer one and none for a shorter one. Prefer the fewest changes, then the earliest name.

Text mode writes a diagnostic to stderr in this form.

```text
Type error in day01.santa, line 4, column 17

  4 | part_one: input |> lines |> size
                      ^^
`lines` needs a String, but got nil.
```

Name the source as given on the command line, or the `file` of §11.3 for an imported one. For inline source and stdin write "at line 4" in place of "in day01.santa, line 4". Show the source line with each tab as one space, then mark the scalars of the token at the error position, or one if there is none. Leave the source line out if the program is not valid UTF-8. A CLI MAY shorten a line of more than 100 scalars or leave it out. If the stack holds more than the program frame, add a line such as `  in add, line 2, column 5` for each frame, innermost first, with the `file` before "line" where §11.3 gives one. A CLI MAY replace frames in the middle of a long stack by one line with their number.

## 12. Failures and conformance evidence

A language error is terminal for this invocation. No catch construct exists. Within each source report the first failing phase in order of decoding, tokenization, parsing and pattern validation, literal range validation and section validation. Prefer the earliest offending source position within a static phase. Then link that source’s imports as in §3.3, stopping at the first failure. Evaluation starts only after the entire graph links successfully. During evaluation use execution order. A host exception or abnormal process termination does not satisfy an expected error.

* `Import` covers static module resolution and cycle failures (§3.3).
* `Syntax`, `Numeric` and `Section` cover the static failures above. Numeric also covers nonfinite results, including a conversion outside the finite Decimal range. A failed in-domain `int` conversion returns nil.
* `Name` and `Immutable` cover failed lookup and forbidden assignment.
* `Type` covers failed explicit tag checks in mandatory bindings (§6.2), incompatible arguments, operands and non-callable invocation. `Arity` covers excess arguments, including those in ordinary callback calls. `Pattern` covers failed structural binding (§6.2), malformed dictionary pairs and malformed transform or unfold results.
* `ZeroDivision`, `Domain`, `Empty`, `Hash` and `Regex` cover the explicit operation failures in §§4–9. `Control` indicates an uncaught control transfer.
* `Resource` signals exhaustion of a disclosed implementation limit such as heap, stack or representable storage. It cannot substitute for a required earlier rejection. A timeout is an inconclusive execution failure, never a language result.

For verification run the matching profile of the accompanying conformance suite. Record edition, suite and implementation revisions, profile, command, limits, library mode, selected cases and failures. Identify omitted, inconclusive and manual checks separately. Exercise Core section rejection through a section-free entry point. Run the same Core cases with the distributed source and optimized operations where available. Compare actual values with their specified types, errors by code and host results by the fields above. Check collection order explicitly when traversal, Display or callbacks can observe it. A filtered run only covers the selected cases.
