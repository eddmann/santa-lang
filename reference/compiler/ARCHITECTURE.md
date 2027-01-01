# Inside Compiling Santa

The compiler translates Santa source to WebAssembly text. A fixed WAT runtime
supplies values, lexical cells, pattern matching, operators and the call
trampoline. Every compiler generation uses the same [entry point](main.santa)
and [Santa source modules](compiler/).

## Follow a closure

```santa
let scale = |k| |x| if x > 0 { k * x } else { 0 }
scale(2)(21)
```

1. [main.santa](main.santa) reads the virtual input files. The [shared Santa
   parser](../../shared/santa/frontend/parser.santa) recognises two nested
   lambdas. [compile.santa](compiler/compile.santa) resolves imports, compiles
   the library and gives the program its own constants and function slots.
2. In [emit.santa](compiler/emit.santa), `closure` recursively compiles each
   lambda body. `compile_function` writes a Wasm function accepting an
   environment and returning a value, both represented by WasmGC `eqref`.
   Each function occupies a slot in the `$code` table.
3. The first invocation binds `k` to `2`. The inner closure retains this
   lexical environment and its own parameter pattern and table index.
   Mutable bindings remain cells, so several closures can observe the same
   writes. Forward declarations reserve cells before evaluating a body.
4. The second invocation binds `x` to `21`. The [compiled backend](runtime/compiled.wat)
   dispatches the function with `call_indirect`. Its conditional uses a Wasm
   `if` instruction and its multiplication uses Santa's numeric operations.
   The result is `42`. A call in tail position returns to the shared trampoline.

## From WAT to an executable module

[patterns.santa](compiler/patterns.santa) creates constant pools for literals,
pattern data and diagnostic sites. [wat.santa](compiler/wat.santa) builds
instructions in operand evaluation order. [host.cjs](host.cjs) combines the
output with a [runtime template](runtime/), invokes `wasm-tools parse` and
loads the binary. The fixed runtime is assembled from whole files under
[shared/wasm](../../shared/wasm/). Dasher's JavaScript host provides its
[three I/O capabilities](../../implementations/dasher/ARCHITECTURE.md#host-contract)
and structured diagnostic rendering. The compiler can run without a built
Dasher binary.

Each invocation receives a fresh Wasm instance. Modules are evaluated on
demand, with results cached for the current execution. Runner setup, input,
parts and expectations have separate compiled bodies. The runtime restores
mutable bindings and module caches across puzzle branches.

## Self-hosting and independent checks

The seed host runs the compiler on its own source. C1 and C2 each produce
the following generation. [bootstrap.cjs](bootstrap.cjs) checks equality
of all three binaries and verifies that using a cached standard library
fragment produces identical output. [source-bootstrap.cjs](source-bootstrap.cjs)
disables library shortcuts and repeats self-compilation.

Reproducibility alone cannot detect a compiler bug reproduced in every stage.
The [focused tests](test.cjs) execute closures, imports, tail calls and
ordered effects in both library modes. One test erases the closure's source
from the binary before running it. [verify.py](verify.py) compares programs
against the independent [language fixtures](../../conformance/).

See the [build guide](README.md) for commands and resource limits.
