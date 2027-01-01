# How small can Sleigh be?

Sleigh adds **zero runtime operations** to Santa 2.0. A host that already
runs Santa can run a Sleigh project once its source has been expanded and
lowered. The smallest useful *Sleigh* kernel is the part needed to do that
work before a Sleigh library can run.

This audit covers the [grammar](grammar.ebnf), [expander](compiler/sleighmacros.sleigh),
[lowering](compiler/sleigh.sleigh), [exporter](compiler/sleighback.sleigh) and
[source library](stdlib/standard.sleigh). The [specification](specification.md)
defines behaviour. The audit describes a factoring, with executable examples
for the first reductions. A derived spelling can still have a fast path in
the reader. Minimal here means preserving Santa's observable semantics,
including errors and effects, with its existing execution model. This is
not a proof about the fewest possible instructions in an arbitrary machine.

## The bootstrap boundary

1. **Read** a file as positioned atoms, balanced groups and unary prefixes.
   Keep the spelling, file, line and column. Check lexical validity even in
   discarded operands. Leave the meaning of a group open until expansion.
2. **Expand** in a lexical environment. Register declarations, match raw
   arguments, evaluate a transformer with Santa values, mark introduced
   identifiers, insert syntax and repeat. Keep definition and caller scopes
   distinct. A macro must be able to return a form without executing it.
3. **Lower** binding groups, expression regions and sections to Santa. Keep
   the distinction between syntax and values until this point. Link literal
   dependencies using the appropriate reader. The [Sleigh interpreter](compiler/sleigheval.sleigh)
   walks this tree directly. The portable path emits ordinary Santa files
   for the selected engine. Both paths use the same evaluator for macro bodies.

Only the first two stages require a syntax representation. The third needs
the existing Santa semantics below. There is no second numeric tower,
collection model, evaluator contract or module value type.

## Construct audit

**Read** means a lexical or structural operation. **Expand** means a
compile-time capability. **Lower** means a derived form, with its required
timing indicated. **Santa** means preserve an existing Santa operation or
contract. **Host** means a file or Runner boundary.

### Reader and transformer forms

| Construct | Boundary | What must survive |
|---|---|---|
| UTF-8, BOM, whitespace, CRLF, semicolon comments, escapes, digit separators, adjacent signs | Read | Exact token boundaries and one-based scalar positions. Validate numeric range during lowering of surviving expressions. |
| Atom, string, `()`, `[]`, `#[]`, `#{}`, adjacent `..x`, quotation prefixes | Read | One group representation with a delimiter and ordered children, plus single-child prefixes. Empty parentheses can be data for a transformer. |
| `macro`, raw call head, parameter vector, nested vectors, `_`, `..name`, `.._` | Expand | One source-ordered binding and invocation mechanism. Match syntax exactly. Santa value destructuring would pad missing arguments or evaluate them. |
| `import_macros` | Expand + Host | Before ordinary forms, read a declaration graph. Link each normalized library once per expanding file. Never enter the runtime environment. |
| `quote` and apostrophe | Expand | Introduce syntax in the definition context. This supplies literal forms without a parser callable by macros. |
| `quasiquote`, `unquote`, `unquote_splicing` and their prefixes | Lower during expansion | Walk the template at a depth, preserving plain quotes. Evaluate active holes once, left to right. Splice only in groups. This currently uses a template compiler. Rebuilding groups alone cannot manufacture arbitrary prefix nodes. |
| `syntax_word`, `syntax_items` | Expand | Observe spelling or immediate children without authority to modify identity. |
| `syntax_form` | Expand | Change a group's children while retaining its delimiter and site. Each child keeps its own context. Fixed delimiters can also use quasiquotation. |
| `syntax_literal`, `syntax_identifier` | Expand | Inject one scalar or one checked name using the invocation's mark. Never parse a computed source string. A quoted temporary suffices for most macros. |
| `syntax_site`, `syntax_location`, `syntax_error` | Expand | Access the complete invocation, observe a location or stop at the chosen form. Ordinary `require` cannot select a source token. |

The eight operations are a small authoring interface. Internally they need
only an opaque handle, inspection, checked construction, the current site
and a diagnostic channel. A new mark is allocated per invocation. Repeatedly
constructing the same identifier in one invocation deliberately makes the
same name. There is no global gensym counter exposed to user code.

### Expressions, calls and control

| Construct | Boundary | Reduction or reason to retain |
|---|---|---|
| `nil`, booleans, Integer, Decimal, String | Santa | Scalar constants. A signed expression lowers to unary negation. Signed patterns denote values. |
| Name, statement sequence, `do` | Santa | Lookup and a scoped, sequential body. An empty body yields nil. A zero-argument closure would intercept `return` and introduce a call boundary. |
| `let`, `let mut`, `set!` | Santa | Bind a group or write a cell. Preserve reservation for recursive functions including the recognized `memoize` form, lexical shadowing and writable checks before the right-hand side. |
| `fn`, ordinary invocation and explicit `call` | Santa + Lower | One closure and application mechanism. `call` bypasses head dispatch. Keep arity, rest, partial saturation, tail calls and timing of errors. |
| `_` in an argument vs an expression | Santa + Lower | An argument slot is open until supplied. Other holes become distinct parameters at their enclosing expression boundary. Perform lifting after macro expansion. Wildcards in patterns are separate. |
| `infix` and binary `\|>` | Lower to ordered application | Evaluate left, resolve callee, then evaluate right for infix. A pipe evaluates its input before its stage. A naive prefix call reverses effects. Preserve region boundaries before sequencing. |
| Binary `>>` | Santa | Check both functions immediately and preserve the remaining shape of the first. A variadic wrapper changes partial application and error timing. |
| N-ary `+`, `*`, `&&`, `\|\|`, `\|>`, `>>` | Lower before lifting | Left-fold the syntax with the same binary head. Folding evaluated operands loses short-circuiting. Each composition operand and each pipeline stage retains its own lifting region. |
| Unary `-`, binary `+ - * / %` | Santa | Preserve numeric promotion, division rules, overloads and failures. Negation has its own domain. |
| `== != < <= > >=` | Santa + Lower | Equal and Order suffice. Negate equality for `!=` and test the sign of Order for inequalities, without swapping operand evaluation. Numeric order can tie where Equal is false. All eleven binary operator values retain their Santa callable identities and arities. |
| `!`, `&&`, `\|\|`, `??` | Santa | Truth and a conditional evaluation step in the current environment suffice. Logical results are Boolean. Coalescing tests only nil and returns the original value. A scoped branch can hide bindings that should survive. |
| `if` and omitted alternative | Lower | Guarded selection on one evaluated subject with a final fallback, default nil. Preserve branch scopes, transfers and tail positions. Do this after recognizing branch syntax. |
| `if-let`, `match`, `:when` | Santa | One pattern walker with binding and matching modes, different mismatch continuations and a guard after successful binding. Never replay the subject or suppress producer failures. |
| `return`, `break` | Santa | Distinct non-local transfers. A macro can introduce a transfer at the caller. A helper function cannot return from its caller. |

### Data and patterns

| Construct | Boundary | Reduction or reason to retain |
|---|---|---|
| List, Set and Dictionary literals | Santa | Ordered construction with Santa key equality, duplicate rules and evaluation order. A bare Dictionary name lowers to a string key and a lexical reference. |
| `..expr` in calls, Lists and Sets | Santa | Expand in place in source order. Do not precollect or delay errors past later operands. |
| `@` | Santa | Evaluate receiver then key with Santa indexing. A local `get` binding cannot change indexing. |
| `(.. start)`, `(.. start end)`, `(..= start end)` | Santa | One range constructor with an optional end and inclusivity. Preserve direction, boundedness and exact tags. An unfold has a different tag. |
| Name, wildcard and typed patterns | Santa | Bind, discard or require an exact tag then recurse on the same subject. All twelve tags in the grammar use this one rule, independent of name lookup. |
| List pattern, prefix, middle or final rest, suffix | Santa | Demand only the required positions from Lists, ranges or lazy sequences. Respect mode, end checks and suffix buffering. Never convert the entire subject to a List as a general rewrite. |
| Dictionary pattern, shorthand, explicit name or string key, final rest | Santa + Lower | Decode literal keys once. Shorthand binds the same spelling. Reject duplicate keys and duplicate bindings. Retain the residual Dictionary when requested. |
| Function parameters and final rest | Santa | Apply binding mode only at saturation. Check the whole binding group. Keep typed failures distinct from structural failures. |
| Match-only literals and signed range patterns | Santa | Test Equal or Integer membership with the indicated endpoints. No expression evaluation or sequence construction is necessary. |

### Programs and libraries

| Construct | Boundary | Reduction or reason to retain |
|---|---|---|
| `(import "./x.sleigh")`, `(import "./x.santa")` | Host + Santa | Select the reader by suffix. Validate the graph eagerly, evaluate a module on first demand, share by normalized path and preserve Runner snapshots. A runtime function would miss unreachable imports. |
| `input:`, `part_one:`, `part_two:`, `test:`, `@slow`, other labels and attributes | Host | Register section bodies before execution. Preserve placement checks, isolated test fixtures, deferred parts and selection. A macro may emit these items. |
| `int`, `memoize`, `unfold`, `breakable`, `require`, `split`, `upper`, `lower`, `md5`, `regex_match`, `regex_match_all` | Santa | The eleven public bootstrap services in Santa §8.3. Available unchanged. |
| Remaining 72 named library operations | Library | Already defined in [ordinary Sleigh](stdlib/standard.sleigh). Use functions for value transformations. No syntax operations are needed to bootstrap them. |

## What now runs in Sleigh

Two rules in [the syntax library](stdlib/syntax.sleigh) implement eight
surface spellings. The reference compiler uses the same transformer
evaluator and syntax operations as an imported macro.

| Input | After the rule | What the kernel still does |
|---|---|---|
| `(+ a b c d)` | `(+ (+ (+ a b) c) d)` | Lower binary applications and lift holes at the appropriate boundary. |
| `(\|> _ stage1 stage2)` | `(\|> (\|> _ stage1) stage2)` | Keep stages independent of the input's placeholder region. |
| `#{x}` in an expression | `#{["x" x]}` | Evaluate the lexical reference and insert the value. |
| `#{x}` in a pattern | `#{["x" x]}` | Decode the key, check for duplicates and bind or match the original identifier. |

The same `chain` rule handles `*`, `&&`, `||` and `>>`. It folds **syntax**
left to right, so `(&& false (tick) (tick))` does not call `tick`. In
`field`, the key comes from `syntax_word` and the value is the original
syntax object. Renaming a temporary to avoid capture must never rename
a data key.

### Bootstrapping the reductions

1. The kernel accepts unary and binary operations and explicit Dictionary
   pairs. It has no implicit grammar reductions. Compile the bodies of
   `chain` and `field` in this mode. Neither requires the operation it
   implements.
2. The normal reader expands user macros, retaining lexical identities.
   When lowering a chain or a shorthand field, it invokes the required
   rule on those forms before lifting placeholders. The same reductions
   are available in ordinary transformer bodies. Only the two bootstrap
   rules are restricted to the kernel.
3. Neither rule introduces a binding. They build delimiters and scalar
   literals and substitute already resolved identifiers. They run outside
   the user's macro namespace and expansion budget. A program can still
   declare its own `chain` or `field`.
4. Direct evaluation and export consume the same lowered forms. There
   is no syntax evaluator in the generated program.

A long chain uses a syntax handle for each intermediate result. Handles
answer an invocation-specific query using Sleigh's [call protocol](compiler/sleighcalls.sleigh). Opening one takes constant time. An ordinary guest
function answers only with its arity, without running its body.

### What stays explicit

The library also exports `choose`, `return_unless` and `at` for use by
ordinary macro imports. `choose` demonstrates guarded selection. Replacing
all `if` expressions with it would also require preserving branch scopes,
tail positions, and the syntax tree used for round trips. `return_unless`
still emits a real transfer. `at` nests real index operations. These
examples introduce no reserved names.

## Check the boundary

[Run the executable audit](conformance/kernel.sleigh) with either path.

```sh
./santa --impl interpreter --stdlib dialects/sleigh/conformance/kernel.sleigh
./santa --impl dancer dialects/sleigh/conformance/kernel.sleigh
```

The fixture imports the same macro library and tests both implicit and
explicit uses. It exercises effects, shadowing, holes, arity and skipped
operands. Two of its results deliberately differ.

```lisp
(if-let [[x] []] [true x] [false])    ; [true, nil]
(match [] ([x] [true x]) (_ [false])) ; [false]
```

For another counterexample, compare `(+ _ (tick))` with
`(call + _ (tick))`. The former calls `tick` on invocation. The latter
calls it while building the partial. Both can look like the same application
after careless lowering. These are the tests to keep when moving further
syntax into a library.
