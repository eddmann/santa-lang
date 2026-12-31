# santa check

Check Santa source without executing the program. The same optional Rust
tool works with Cupid, Dancer, Donner, Rudolph and Olive. It never runs a Santa
function, reads the file named by a Santa `read` call, fetches puzzle inputs
or starts a reindeer to evaluate an expression.

## Run it

From the monorepo root, build an engine with Tinsel.

```sh
make build IMPL=dancer
export PATH="$PWD/implementations/dancer/target/release:$PATH"
santa check examples/
santa check --types -e 'let double = |Integer(x)| x * 2'
santa check --json examples/fundamentals/groups.santa
echo 'chunk(0, #[])' | santa check
```

You can use `tinsel check` directly with exactly the same options.
See [Tinsel](README.md) for installation. Use `santa -- check` to execute
a file named check.

Pass any number of paths. Directories are searched recursively for
`.santa` files, skipping symlink entries. With no paths the checker reads
stdin. Use `-e SOURCE` for an inline program, and `--` before paths that
start with a dash. The checker never writes to the files it checks.

* Exit 0 means no diagnostics were found. Exit 1 means there are findings.
  Exit 2 means the invocation, tool lookup, input or output failed. A file
  that is not UTF-8 is a `Syntax` finding. A file or directory that cannot be
  read is named on stderr and left out of the report, while the others are
  still checked.
* Text output sends diagnostics to stderr and types and totals to stdout.
  Locations are one-based lines and Unicode scalar columns.
* `--json` or `-o json` writes one object with counts `checked` and
  `diagnostics`, plus a `files` array. Each entry has `path`, `diagnostics`
  and `types`. A finding contains `code`, `line`, `column` and `message`.
* `--types` adds inferences for bindings and pipeline stages. A union
  such as `Nil | Integer` lists possible successful results. A function's
  open argument count includes explicit holes. An arrow shows an inferred
  result when available. These labels introduce no source syntax.

## Checking imports

Give `check` a file path to resolve relative imports. Tinsel follows the
dependencies of that file, including imports inside skipped branches.
It parses each dependency in isolation. A diagnostic inside a dependency
points to the import and includes the dependency's path and location.
An inline or stdin source has no origin, so imports produce an `Import`
diagnostic. The entry's own sections are validated before its imports.

For example, if `math.santa` ends with `#{double}`, checking
`let #{double: twice} = import "./math.santa"` can infer the type of
`twice`. A missing binding such as `triple` has type `Nil`, just like a missing
local field. A fallback such as `triple ?? double` is valid. A misuse such
as `triple + 1` is reported at the operation. A missing module still raises
`Import`. Tinsel limits dependency nesting to 64 levels.
Computed keys can leave the dictionary shape unknown.

## What the checker can explain

```santa
[10, 5, 7]
  |> chunk(2)
  |> map(|[start, len]| start + len)
```

The final group is `[7]`. Destructuring assigns nil to the missing length.
The diagnostic points to `+`.

```text
Cannot use `+` on an Integer and nil. `len` is missing from a group of 1 item.
```

The first sentence is what an engine says when the program fails there. The
engines and the checker share these [messages](../../language/specification.md#115-messages).
The checker adds a sentence if it knows where a missing value comes from. A
value that could have several types reads "either nil or an Integer". Findings
without a counterpart in a run, such as `sum` on an open range, have their own
words.

Any test of the missing value settles it.

```santa
[10, 5, 7]
  |> chunk(2)
  |> map(|[start, len]| if len == nil { start } else { start + len })
```

So do `len ?? 0`, `if let n = len`, a match arm for `nil`, a guard and an
early `return`.

```santa
let parse = lines >> map(ints >> join("") >> int)
```

On success, this function returns `List<Nil | Integer>`. An empty line
can reach `int` as an empty string. The checker reports this possibility
in the inferred type.

```santa
seq([1, false]) |> map(|Integer(x)| x) |> first
```

The mapping is lazy. Changing `first` to `second` makes the Boolean reach
the typed parameter. Similarly, `chunk(0)` creates a valid partial, while
`chunk(0, [])` fails with `Domain`.

## How it works

The checker borrows Tinsel's tokens, syntax tree and source offsets. It
validates Runner sections and walks lexical scopes, including the separate
frames for inputs, solutions and tests. It resolves local names before
consulting [the generated library catalog](../../stdlib/catalog.json).
Patterns narrow possible tags, and a known short list carries a type for
each position. A match arm is checked only against values it can accept, after
earlier arms have removed the types they always handle.

A condition narrows the immutable variables it tests, differently for each
[side](crates/analysis/src/flow.rs). It can compare with a literal, call a
library predicate such as `number?`, or test plain truth, and combine these
with `!`, `&&` and `||`. The facts apply to later operands, to the branch or
arm that is taken and, if the other branch returns, to the code that follows.
A side that cannot happen is not checked. After a declaration that may have
been skipped, as in `ready || (let x = 1)`, a name can have the value from
before or the new one. Calls fill holes before checking types or domains.
[Call rules](crates/analysis/src/calls.rs) specialize closures and propagate facts through
composition. [Collection rules](crates/analysis/src/collections.rs) handle key restrictions,
shapes and literal dictionary fields.

The checker is advisory. It can flag an invalid operation on a branch
that a particular run never takes, when the condition involves something it
does not track, such as whether a Set is empty. A part is checked even if no
test asserts it. `input` has an unknown type if only a test supplies one.
The checker deliberately leaves many results
unknown, including mutable values, dynamic spreads, arbitrary producer
behaviour, deep recursion and some early exits. Exact list shapes are
tracked up to 64 items. Function specialization stops at depth 10 and
after 2,000 lambda specializations or 100,000 calls per file. Integer literals outside
the signed 64-bit range retain their Integer tag without a constant value.
Santa itself still uses arbitrary-precision integers. The checker does
not attempt to prove termination, simulate effects or validate puzzle
answers. Execution and the [language specification](../../language/specification.md)
remain authoritative.

## Verification

Run `make check-tools IMPL=dancer` or omit the selector to exercise all
five CLI adapters. This builds the selected engines and the helper, tests
positive and negative examples, checks the shared library and examples,
and compares its findings with the expected results of all conformance
fixtures. A program that succeeds, on its own or in the Runner, must have none.
One that cannot start must have the expected code. To test a separate
puzzle checkout, pass its source directories directly.

```sh
santa check --json /path/to/advent-of-code/*/santa-lang/ > check.json
```
