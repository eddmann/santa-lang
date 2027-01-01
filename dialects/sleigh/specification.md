# Sleigh for Santa 2.0

Sleigh is a second source syntax for Santa 2.0. A program denotes the same
computation whether a host constructs the Santa syntax tree directly or
emits equivalent Santa source first. This document and [the grammar](grammar.ebnf)
define the reader. The [Santa specification](../../language/specification.md)
defines the resulting values, environments, control flow, standard library,
effects, Runner and error classes. A difference in value, effect order or
termination caused by the choice of reader is a defect.

## 1. Text and forms

Read UTF-8, ignoring a single initial BOM. Use Santa's rules for strings,
escapes, integer precision, decimal conversion and source locations. Columns
count Unicode scalars from one. Treat CRLF as one line break. A semicolon
outside a string starts a comment through end of line. Space, tab, CR, LF
and comments separate forms. Newlines never invoke a function.

Read a string, opening delimiter, closing delimiter, `..=` or `..` before
an ordinary atom. An atom consumes the remaining consecutive characters
up to whitespace, a delimiter, quote, backtick, comma or semicolon.
Read `,@` before `,`. Commas never separate arguments. In the expanded
program, parentheses contain a nonempty form. Brackets contain a List,
`#[...]` a Set and `#{...}` a Dictionary. Delimiters must balance and
nest. There is no implicit application by juxtaposition. An empty file or
empty block yields nil. A sequence of items evaluates in order and yields
the last result unless control transfers.

A name begins with an ASCII letter. Subsequent characters are ASCII
letters, digits, underscore or question mark, excluding adjacent question
marks. Santa keywords cannot bind names. A label is a name with an
adjacent colon, an attribute an adjacent at sign and name. `fn`, `do`,
`infix`, `macro`, `import_macros` and `call` have special meaning only in head position. A negative
numeric atom has an adjacent minus sign. In expressions it lowers to
negation of the positive literal. In patterns it denotes the signed value.
A decimal requires digits on both sides of the point. A single underscore
may separate neighbouring digits.

When `..` immediately precedes a form it prefixes a spread or rest target.
When separated from its first operand it is a range head. A bare hole is
never a spread argument. Parentheses introduce neither grouping nor data
quotation. The head selects exactly one interpretation, in the following
order where the context permits it.

1. A section label, optionally preceded by an attribute, or a control transfer.
2. A special form from the grammar, including explicit application with `call`.
3. An operator form.
4. An ordinary invocation with the first item as its callee.

A malformed special form is an error even if a binding of the same name
exists. A nested expression in callee position is evaluated as a value.
Apply these rules to the result of macro expansion.

## 2. Syntax and expansion

Read each file into balanced forms. Load its leading macro imports and
expand calls in source order before operator lowering, placeholder lifting,
runtime module resolution and Runner validation. Lower the result using
§§3–6. A transformer cannot perform an import. A quoted import emitted as
guest code follows §5.

### Macro libraries

A file may begin with zero or more `(import_macros "./controls.sleigh")`
declarations. Each takes exactly one literal string. Use the resolution
rules of §5 with only the `.sleigh` suffix. Macro imports require a source
resolver. They cannot appear after another kind of item, inside a form or
as the output of expansion.

A macro library consists of such a prefix followed by zero or more `macro`
declarations. Reject any other top-level forms with Syntax, even when the
importer never invokes a macro. Reading a library never runs its transformers.
Load dependencies depth first in written order. The library exports all
imported and locally defined macro names. Reach the same normalized file
twice, including through a diamond, and its declarations contribute once.
Two different declarations with one name raise Syntax. A missing, invalid
or cyclic path raises Import at the importing declaration. Report malformed
source in its own file.

A library template can name macros from that library's imports, itself and
its earlier declarations. A sibling's private expansion context never
becomes visible just because a consumer also imports it. Free runtime
references in library templates see the initial standard environment.
Substitutions retain the caller's bindings. Local declarations in the
consumer keep their ordinary position-dependent visibility. Each runtime
module starts a fresh macro environment and expansion budget.

### Definitions and calls

A file-level `(macro name [parameters] body ...)` defines a transformer.
The body must contain at least one item. The declaration produces no
runtime binding or result. Reject repeated macro names and the contextual
heads `fn`, `do`, `infix`, `call`, `macro` and `import_macros` as macro names. Declarations
cannot be nested or emitted by expansion. A macro is visible in the
remainder of its file. It has its own namespace in call-head position.
`(call name args ...)` always invokes the runtime binding.

An invocation receives its **unexpanded reader forms**. They must be
lexically valid and balanced. A discarded operand need never be a valid
runtime expression. Match the argument sequence exactly against the
parameter vector. A name binds one syntax object and `_` discards one.
A nested vector matches a bracketed form recursively. A final `..xs` in
any vector binds a List of zero or more syntax objects. A final `.._`
discards them. Names throughout the vector must be distinct. There is no
partial application or implicit argument evaluation at this phase.

Check each transformer body as ordinary Sleigh with the quotation forms
below, without running it. Evaluate it once per invocation in a fresh
Santa environment containing standard bindings, the syntax operations below
and the parameter bindings. The body has no guest variables, Runner
sections, input, file reader, output function or module resolver. Ordinary
local functions, mutation and the standard library work during expansion.
To use another macro, emit a call in the result. Require one syntax object
as the result. Expand that object recursively in the original position.
Traverse expression and statement positions in source order. Pattern
positions, labels, type tags and match-arm containers are structural.
A macro may emit an entire form containing them.

### Quotation

| Short form | Long form | Result in a transformer |
|---|---|---|
| `'x` | `(quote x)` | The literal form, with all substitutions disabled |
| <code>`x</code> | `(quasiquote x)` | A syntax template with substitutions |
| `,x` | `(unquote x)` | Insert one syntax object computed by expression `x` |
| `,@xs` | `(unquote_splicing xs)` | Insert a List of syntax objects as sibling forms |

Each prefix consumes exactly one following form. The long heads are
contextual inside transformer expressions. The prefixes are illegal as
runtime expressions. Long names in ordinary guest code can be functions.
In a template, count quasiquotes from one. Each nested quasiquote raises
the depth and each unquote or splice lowers it. Evaluate a substitution
only at depth one, once, from left to right. A plain quote protects its
entire operand. Splicing is legal only among children of parentheses,
brackets, Set or Dictionary delimiters. An empty List inserts nothing.
A spread such as `..xs` still operates on runtime values.

### Syntax operations

A syntax object is an opaque reference to one reader form, valid during
one transformer invocation. Objects preserve source position and lexical
context. No syntax value or operation is installed in the runtime library.
A transformer cannot call an object, parse text as code or forge a handle
by constructing an ordinary value.

| Operation | Result |
|---|---|
| `(syntax_word x)` | Raw token spelling, opening delimiter or prefix. |
| `(syntax_items x)` | List of immediate child syntax objects of a compound form, in order. |
| `(syntax_form shape items)` | A new group with the opening delimiter, context and location of `shape` and the given List of syntax objects as its children. Each child retains its own identity. The shape must be parentheses, brackets, Set or Dictionary syntax. |
| `(syntax_literal value)` | One literal for nil, Boolean, Integer, Decimal or String. Use Santa Display including String quoting. Any other value is invalid. |
| `(syntax_identifier text)` | One name matching §1. Use the current invocation's mark, shared with its template identifiers. Identical spellings in one invocation have the same identity. |
| `(syntax_site)` | The complete invocation, including its head, before argument expansion. |
| `(syntax_location x)` | `[file line column]` at the start of the form. The file is its resolver identity, or nil for anonymous input. |
| `(syntax_error x message)` | Stop expansion with Syntax and the supplied String at the form's location. |

New literal and identifier atoms use the invocation site. A String passed
to `syntax_literal` remains one quoted String even if it contains delimiters.
A computed identifier follows the same hygiene rules as a literal template
name. No operation grants access to a caller's bindings by spelling.
Check the expanded forms as usual. For example, constructing an empty
parenthesized group is valid, but using it as a runtime call is Syntax.

### Hygiene

Each invocation gives all literal template identifiers a fresh identity.
All quoted pieces constructed during that invocation share the identity.
Substitution and splicing preserve each inserted object's identity. Resolve
identifiers by spelling and identity using the usual lexical scopes.

* A literal binding can bind literal references from its own invocation.
  It cannot capture an argument with the same spelling. The reverse also
  holds. Substituting a caller identifier in a binding position deliberately
  binds references supplied by that caller.
* A free literal reference resolves to the runtime bindings visible at the
  declaration, including the standard environment. Capture the location,
  so a later write to that location remains visible. A later binding at the
  call site cannot supply a missing definition. A literal macro head can
  invoke its own transformer or a previously declared one. A substituted
  head retains the caller's macro visibility.
* Apply the same rules to mutable assignment, rest bindings, function
  parameters, guards, destructuring and named infix calls. Compare duplicate
  bindings by identifier identity. Dictionary shorthand and pattern field
  keys always retain the original spelling. Generated names in exported
  Santa must avoid every source name and are implementation details.
  Rewriting bindings must preserve ordinary shadowing on the executed
  path, including the absence of a binding in a skipped operand.

```lisp
(macro between? [expr lo hi]
  `(do
     (let value ,expr)
     (&& (<= ,lo value) (<= value ,hi))))

(let value 10)
(between? 12 1 value)
```

The result is `false`. The inserted upper bound still means 10. The
temporary holds 12. Binding `,expr` once is the author's choice. Using it
twice directly would emit two evaluations. Expansion also preserves ordinary
short-circuiting, return and break at the destination.

### Failures and limits

Report malformed declarations, unmatched arguments, invalid quotation,
invalid syntax operations, malformed output and non-syntax results as
Syntax. Use the offending token for malformed forms and the invocation
for parameter mismatch or an invalid return value. Preserve locations
from the template and the caller in the expanded forms. Ordinary failures
in transformer code keep their Santa error class. Never execute guest code
after expansion fails.

In files with local or imported macro declarations, reject more than 64 active expansions,
1,024 total invocations or 100,000 visits by the expansion walk with
Syntax. Count one visit for each form walked in an expression or item
position, including a replaced call and the form replacing it. Do not
count the raw arguments of a replaced call until traversed as output.
These limits bound recursive expansion. A transformer is a computation
and remains subject to host resource limits.

### Standard syntax library

The distribution includes [syntax.sleigh](stdlib/syntax.sleigh). Like
other macro libraries it contributes names only when imported explicitly.
The six operator chains and Dictionary shorthand in §§3–4 are always
available. Their meaning is independent of any local or imported binding
named `chain` or `field`. Implementing these spellings by internal syntax
expansion does not consume the user's macro invocation, depth or visit
budget. Explicit calls to imported macros follow the usual limits.

| Explicit call | Expansion |
|---|---|
| `(chain op a b more ...)` | A left-associated tree with the same operator head. Accept only `+`, `*`, `&&`, `\|\|`, `\|>` and `>>`. |
| `(field x)` | A two-element vector containing the literal spelling of `x` as a String and the unchanged form `x`. |
| `(choose test yes no)` | A match on `test` with a truth guard on a fresh binding and a wildcard fallback. |
| `(return_unless test result)` | Return `result` from the enclosing function if `test` is falsey. |
| `(at xs keys ...)` | Nested indexing from left to right. With no keys return the supplied form unchanged. |

## 3. Lowering expressions

The following equations use `a`, `b`, `x` and `f` as metavariables.
Preserve tree grouping, scope and the Santa order of evaluation. Parentheses
on the Santa side may be necessary when substituting an expression.

| Sleigh | Santa meaning |
|---|---|
| `f`, `(f)`, `(f a b)` | Read the binding, invoke it with zero arguments, or apply it to two arguments |
| `(call f a b)` | Ordinary application even for an operator or contextual head |
| `(let p x)`, `(let mut p x)` | `let p = x`, `let mut p = x` |
| `(set! name x)` | `name = x` with Santa's writable-cell check |
| `(do a b)` | `{ a; b }` with its own scope |
| `(fn [p q ..xs] body)` | A closure with two binding patterns and a final rest parameter |
| `(if a b c)` | `if a { b } else { c }` |
| `(if-let [p a] b c)` | `if let p = a { b } else { c }` |
| `(match a (p :when g b) (_ c))` | `match a { p if g { b }, _ { c } }` |
| `(@ a b)` | `a[b]` |
| `(infix a f b)` | Santa's named infix application, including its evaluation order |
| `(import "./x.santa")`, `(import "./x.sleigh")` | A literal runtime module import using the indicated reader |
| `(return x)`, `(break x)` | Santa's function return and dynamic break |

A function with a single ordinary expression uses that expression directly.
Zero or several items, a lone transfer or a single section form constitute
a block. An explicit `do` supplies a block even for one expression. Each
branch is a block unless it is an alternative beginning with `if` or
`if-let`, which continues the conditional. An explicit `do` in a branch
supplies that branch's block. A missing alternative yields nil. Every
match arm has its own block. Only the selected arm body runs.

List and Set elements and call arguments may include spreads. Evaluate
in source order. A dictionary entry is a two-element bracketed form
`[key value]` with both expressions evaluated. A bare name abbreviates
the string key of that name and the value of its binding. Preserve Santa's
key equivalence, duplicate handling and iteration order.

### Operators and partial application

Arithmetic and comparison names from the grammar are first-class binary
values. In operator position use prefix notation. `(- x)` negates,
`(! x)` tests falsity and `(.. x)` constructs an open range.
`(.. a b)` excludes its end and `(..= a b)` includes it.
`+`, `*`, `&&`, `||`, `|>` and `>>` accept two or more operands.
Fold them to the left without pre-evaluating the operands. The other
binary operators require exactly two operands. Keep short-circuit
evaluation for logical operators and nil coalescing.

Apply Santa's placeholder expansion **after** reading the forms. Traverse
operators left to right, entering the callee of an invocation and the
receiver of an index. Each hole in the same lifted expression creates a
distinct parameter. An argument, collection element, dictionary key or
value, spread operand, index key, condition, binding value, assignment
value, transfer value or statement begins a new expression region.
A bare argument hole keeps its application slot open. Expand the right
side of a pipeline and both operands of composition independently.

For example, `(+ _ (tick))` calls tick when the resulting function is
invoked. `(call + _ (tick))` calls tick while building the partial
application. `(* _ _)` takes two arguments. Use `(fn [x] (* x x))` to
use one argument twice. An implementation must preserve these differences
when printing an intermediate form.

## 4. Patterns

Binding contexts include let, parameters and if-let. Accept a name,
wildcard, typed pattern, list pattern or dictionary pattern recursively.
A type tag is case-sensitive, has exactly one child and tests the Santa
value tag. Outside patterns the same call syntax has ordinary expression
meaning. Match additionally accepts literals and integer range patterns.
Only a match arm may add `:when` followed by one expression. Evaluate
that guard after a successful match with the bindings in scope.

A list may contain one rest position anywhere. A parameter list and a
dictionary may each have one final rest. A rest binds a name or discards
with `.._`. A dictionary field is a shorthand name or a pair whose first
element is a literal string or bare field name. Reject duplicate decoded
keys in a pattern and duplicate names in a binding group, including across
function parameters. Wildcards do not bind.

Use Santa's missing-element, lazy destructuring and mismatch rules.
In particular, false is present for if-let. A failed match or guard
advances to the next arm. A failure while forcing a lazy producer
propagates. There is no predicate-pattern extension.

## 5. Modules, Runner and standard library

`(import "./math.sleigh")` and `(import "./math.santa")` each require
one literal string. Apply Santa §3.3 with the following reader selection.
A Sleigh file can import either suffix. Expand every `.sleigh` dependency
independently. A `.santa` file uses Santa 2.0 throughout and can import only
`.santa` files. There is no suffix search or implicit macro sharing.

Resolve paths against the directory of the file containing the **expanded**
runtime import. A macro that emits an import therefore uses the consuming
file's directory. Macro library paths resolve in their declaring files.
Finish checking the current expanded file, including its sections, before
linking its runtime dependencies. Visit even untaken branches, checking
each reachable module once by normalized path. An import discarded during
expansion creates no edge. Cycles are Import. Only the entry may contain
Runner sections.

The value of an import is the result of evaluating the module body in its
own scope. Evaluate on first demand and cache even nil. Mixed paths to one
module share one instance within a program. Preserve Santa's fresh test
environments and isolated puzzle snapshots. Runner reads use the original
entry directory. Hosts may restrict access according to their profile.

A section is an item. A label other than `test:` takes exactly one
expression. Use `do` for multiple statements. A test label encloses its
items as a block. An attribute precedes the label inside the parentheses.
Pass unknown names, attributes, invalid placements and repeated sections
to Santa's section validator. Preserve deferred evaluation, snapshots,
test selection, slow-test inclusion, expected results and failure status.

The standard bindings are always in scope. The [Sleigh source library](stdlib/standard.sleigh)
defines the same 72 bindings as the [Santa library](../../stdlib/standard.santa).
A bootstrap installs the eleven public services, executes the library once
per fresh library environment and enters the guest scope. A host may use
its own equivalent implementation. There are no additional Sleigh services.

## 6. Errors and conformance

Reject invalid UTF-8, illegal characters, unclosed delimiters, bad escapes,
malformed forms, invalid binding groups and operator arity with Syntax.
An out-of-range numeric literal produces Numeric after checking syntax.
Section, import, control and dynamic errors use the corresponding Santa
codes. Ordinary call arity errors remain dynamic. Resolve imports before
executing any guest code. A failed translation must never execute a prefix.

A **reader** reports locations against the Sleigh text. The direct
Interpreting Santa profile also uses those locations at runtime. The **portable**
profile reports translation errors against Sleigh and subsequent runtime
locations against generated Santa. Its observable contract covers values,
effects, error codes, Runner results and exit status. A source map is
outside this profile. Reader and expansion diagnostics use the original
file identities. After export, runtime locations may refer to staged
modules. The [conformance guide](conformance/) defines the checks and
the few Santa grammar probes without a Sleigh analogue.
