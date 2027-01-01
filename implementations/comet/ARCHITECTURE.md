# How Comet runs Santa

Start with an expression that creates and calls a function.

```sh
./santa -e 'let twice = |x| x * 2; twice(21)'
```

The result is `42`. Comet reads the expression as Santa, generates Common
Lisp forms and calls SBCL's native compiler in the current process.
The generated code calls the Santa runtime for operations such as looking
up a binding, multiplying values or applying a partial function.

```text
UTF-8 source ──► Santa syntax tree ──► linked modules
                                            │
                                       Lisp forms
                                            │  SBCL compile
                                            ▼
saved library ──► lexical environment ──► native function ──► 42
```

## Reading and compiling a program

1. [The parser](parse.lisp) recognises the binding and its lambda. Tokens
   retain source positions, so a failure in the multiplication can point
   back to the Santa expression. The [linker](link.lisp) locates imported
   files and validates the program before user code runs.
2. In [the compiler](compiler.lisp), `emit-body` prepares a scope.
   `emit-let` and `emit-lambda` generate code for binding and capturing
   `twice`. The generated closure stores its parameter pattern, arity
   and the environment visible when the function is created.
3. `compile-piece` asks SBCL to compile a Lisp lambda. A piece returns
   three values, the expression result, current environment and remaining
   reservations. Large top-level blocks and large List literals can be
   split into smaller compilation units without losing declarations.
   Comet counts generated Lisp forms as well as source statements. A
   single binding in a generated program can hold an entire module.
   Quoted data contributes no work to SBCL's constraint analysis.
   A function body stays together so that returns keep their target.
4. [The call dispatcher](calls.lisp) supplies the argument. The parameter
   matcher binds `x` to `21` and the Santa multiplication operation computes
   the result. The [CLI](cli.lisp) handles presentation and exit status.

A fresh process pays for compiling the user's program. The [build
script](build.lisp) has already compiled the shared Santa library and
saved it in an executable SBCL image.

## Captures and recursion

The environment is a chain of name and cell pairs. Extending the chain
keeps older environments usable. A closure keeps its particular chain
and shares the cells it names. This is why the following program returns
`[1, 2]`.

```santa
let mut n = 0
let next = || {
  n = n + 1
  n
}

[next(), next()]
```

[Bindings](bindings.lisp) distinguish visible names from reserved cells
for later function declarations. A closure can refer to the other member
of a mutually recursive pair. Reading a reserved cell before the function
is initialised still raises a name error.

## Calls, patterns and demand

* `supply` fills open slots and checks arity. If any required slots remain,
  it returns a function containing the target and the arguments supplied
  so far. Applying `twice(_)` uses this same path.
* A call in tail position can return a `jump` with its target, arguments
  and source site. `invoke` handles it in a loop, preserving pending memo
  writes and the nearest active break handler. Ordinary nested calls
  enter new dispatch loops.
* `unfold-value` makes a suspended producer. Demanding a step distinguishes
  end-of-stream from a pair whose first element happens to be `nil`.
  The first lazy pattern probe allocates an index of observations. Later
  arms can reuse a prefix without repeating an effect. A rest binding can
  replay that prefix and resume the original tail.

## Collections and memory

[Values](values.lisp) implements the Santa rules for ordered collections,
comparison, arithmetic and display. SBCL supplies garbage collection,
arbitrary-precision integers and double-precision floating point.

### Lists

[Lists](pages.lisp) start as vectors. A slice of a vector can store just
the base, an offset and a length. Taking another slice adjusts the offset
directly. This keeps the cost of repeatedly destructuring `[x, ..tail]`
independent of how many earlier tails the program still holds. A slice
of at most 32 elements can copy the values to release the larger vector.

Concatenation joins Lists in an AVL tree. Each branch records its length
and height so an index can descend to the right leaf and a join can
rebalance just the affected branches. Adjacent small vectors may merge.
A slice that spans branches reuses whole subtrees between its endpoints.

```santa
let before = [0] * 4096
let after = assoc(2048, 7, before)

[before[2048], after[2048]]
```

The optimised `assoc` copies a page of up to 32 elements around the edit
and joins it with the unchanged prefix and suffix. This example returns
`[0, 7]`. The two Lists still share most of their storage.

### Sets, Dictionaries and memo keys

[Tables](tables.lisp) keep a List of entries in insertion order and a
hash trie for lookup. Each branch selects four bits of the key hash.
A collision bucket uses Santa equality to distinguish keys, including
different types. List hashes combine elements in order. A Set combines
member hashes with XOR so its hash is independent of insertion order.

A Dictionary replacement keeps the original key and its slot, copying
the affected paths in the trie and the List. A removal clears a slot.
When more than half the slots are empty, a pass over the survivors
rebuilds the table in order. Reinsertion appends a fresh entry. The
entry itself distinguishes a stored `nil` from absence, including for
memoised functions that return `nil`.

## Shared library and Runner

[Services](services.lisp) provides the public primitives. The standard
environment comes from [standard.santa](../../stdlib/standard.santa).
[Accelerators](accelerate.lisp) specialise selected calls to `size`,
`uncons`, `assoc`, `includes?` and `into`, with the original function as fallback.
The source-library check installs a fresh environment without those
specialisations. A changed library is compiled from the supplied file.

[The Runner](runner.lisp) isolates puzzle parts and assertions by
journalling the first write to each cell that existed before the branch.
A token identifies cells created inside the branch. These need no rollback,
so temporary values can be collected as soon as they are unreachable.
An `unwind-protect` restores earlier cells even when evaluation fails.
Captured variables and memo tables participate in the same journal.
Printed output remains observable.

See [the build guide](README.md) for dependencies, host permissions and
limits. From the repository root run `make compare-core IMPL=comet` to
check both library paths and `make conformance IMPL=comet` for the CLI,
Runner and transport checks.
