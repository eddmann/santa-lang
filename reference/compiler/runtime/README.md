# Compiled runtime

Run `python3 -B link.py` here to inspect the fixed WAT template. The script
reads runtime files only. The host replaces the single `;;PROGRAM;;` marker
with the output of [the Santa compiler](../compiler/compile.santa), then
assembles and validates the complete module.

## What is shared with Dasher

[link.py](link.py) links complete modules from the
[shared Wasm runtime](../../../shared/wasm/) with the compiled-function
backend in this directory. The compiler does not read Dasher's WAT sources.
Both implementations use the same value representation, lexical cells,
pattern matching, call trampoline, services, standard library accelerators
and host imports. The linker rejects an accidentally included tree evaluator,
parser or code emitter. Verify the two backends together when changing their
shared runtime.

## Following a call

1. [data.wat](data.wat) decodes strings from the compiler's data segments.
   On `start`, the generated `$init_program` initialises constants, file
   records and the Runner descriptor. The runtime installs the primitives
   and calls the compiled standard library.
2. Each compiled body takes an environment and returns a Santa value. Both
   use Wasm GC `eqref`. The compiler places bodies in the `$code` table.
   A closure holds the table index, parameter patterns and captured cells.
   The compiler emits reservations for forward references.
3. The call trampoline reaches `$lambda_body` in [compiled.wat](compiled.wat).
   It binds arguments in a child scope and calls the body through `$dispatch`.
   Source text and identifier spellings remain available for diagnostics.
4. Runner `setup` creates a fresh lexical scope and module cache. Imports
   use body indices as cache keys. The cache boxes each result so a module
   returning `nil` also runs just once. Puzzle parts and expectations each
   run with their own cache copy and roll back mutable writes on exit.

Both modes compile the same standard library. Pass `--source-library` to
`link.py` to initialise the exported `optimized` global to zero, disabling
library accelerators. A host can also set this global before `start`.
