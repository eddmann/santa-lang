# How Vixen runs Santa

Try a small closure on the desktop.

```sh
build/santa -e 'let twice = |x| x * 2; twice(21)'
```

The same source fits on one line at the ESP32-S3 serial prompt. Both
hosts call [the same C++ engine](vixen.cpp) and produce `42`. Each
invocation owns its program, bindings, modules, execution stack and heap.

```text
desktop file, stdin or -e             UART line or framed request
           │                                      │
        cli.cpp                            console.cpp
           └───────────────────┬──────────────────┘
                          vixen::run
                               │
             lexer ──► instruction table + child indices
                               │
                   Runner, VM and collector
                               │
                         Santa result
```

## The instruction table

[The compiler](compiler.inc) scans UTF-8, interns names and records source
positions. A `Code` entry has an operation, a source location, an argument
and a range of child indices in `edges`. A program counter names an entry.
The example's expression structure looks like this.

```text
Block
├── Declare
│   ├── Lookup twice
│   └── Lambda
│       ├── Lookup x
│       └── Binary *
│           ├── Lookup x
│           └── Literal 2
└── Call
    ├── Lookup twice
    └── Literal 21
```

Here the left side of a declaration and a parameter describe bindings.
The two lookups inside the call and multiplication read those bindings.
The compiler also resolves placeholders and validates patterns.
[The Runner](runner.inc) checks sections and links reachable imports
before starting the program.

## Execution and suspension

A [frame](vm.inc) remembers which instruction is in progress, its phase,
operands, saved scope and any arguments already collected. The frame stack
grows in blocks of 32, keeping references stable as it grows.

1. [Declaration evaluation](execute.inc) reserves a cell for `twice` and
   constructs a function containing its entry point and captured environment.
2. The call evaluates its target, then `21`. [Application](call.inc)
   checks arity, fills partial slots and binds `x` in the function's scope.
3. Evaluating `x * 2` suspends the multiplication as its operands are
   computed. [The operator](operator.inc) computes the product and returns it
   through the VM's result slot.
4. Completion resumes the caller. A tail call can reuse the existing
   application frame, preserving outstanding memo writes and break handlers.

The same mechanism drives lazy producers. [Pull and pattern frames](pattern.inc)
request one item at a time. Alternatives can share observed values at the
same structural path. A remainder can replay the already observed prefix
before the next pull. This preserves the order of effects.

## Values and reclamation

[The value representation](values.inc) uses a machine word for immediate
integers, Booleans, nil, internal markers and tagged pointers. Integers
that outgrow the immediate representation use [wide arithmetic](integer.inc).
Strings can share a grapheme index with substrings.

Completed one- and two-element List literals and traversal pairs fit in
three words including collector metadata. A page holds 256 of these slots.
Larger Lists can share a fixed visible range of an append-only backing
store. Extending an older prefix copies it when sharing would expose
intervening values.

```santa
let original = [1, 2, 3]
let left = original + [4]
let right = original + [5]

[original, left, right]
```

The last List ends in `5` and contains no `4`.

[Collection edits](collections.inc) can promote a flat store to a tree of
32-way pages. Each level uses five bits of an index. A write copies one
leaf and the path to it, sharing the other pages with previous versions.
For a large repetition such as `[nil] * 1000000`, every child of a branch
starts out pointing to the same page. Only the edited paths need separate
storage. Leaves count their heap references so the collector can skip
pages containing only immediate values.

Sets and Dictionaries keep entries in insertion order. At twelve entries
they acquire a hash table of offsets. Linear probing resolves collisions
with structural equality. List key hashes follow element order and Set
key hashes combine members independently of order. A prefix or pulled
tail only accepts offsets in its visible range. Extending an older prefix
can fork the index, while replacing a Dictionary value keeps the key
in its original position. Memo caches use the same index for argument
Lists. Rollback truncates a setup cache and rebuilds its offsets.

The collector runs between VM instructions. It traces live frame values,
environments, constants, modules, pending writes and memo entries. An
explicit work list also visits the children of compact Lists. Unreachable
objects are deleted and short slots return to the free list. A closure
that simply reads one name can retain that cell alone. The cell preserves
later writes while unrelated bindings can be collected.

## Library and hosts

[The generator](generate.py) embeds the shared [Santa library](../../stdlib/standard.santa)
and argument descriptions. The VM installs the public services and evaluates
the definitions. Selecting an explicit source library disables direct
paths for `uncons`, some `size` calls and in-bounds List `assoc` calls.

The [desktop CLI](cli.cpp) supplies filesystem access and HTTP transport.
The [device host](firmware/main/console.cpp) can receive virtual files in
a request. It has no persistent filesystem, network service or GPIO API.
It runs the compiler and VM on the microcontroller. The host-side
[probe](firmware/probe.py) sends source and checks answers locally.

From the repository root use `make compare-core IMPL=vixen` and
`make conformance IMPL=vixen` for the desktop. See the [firmware
guide](firmware/) for the separate octal board and quad emulator images,
serial test commands and hardware acceptance procedure.
