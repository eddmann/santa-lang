# Shared WebAssembly runtime

[Dasher](../../implementations/dasher/) and [Compiling Santa](../../reference/compiler/)
link the same WAT modules into two different backends. This directory owns
the common value representation, execution primitives and host ABI.

| Modules | Responsibility |
| --- | --- |
| `io.wat`, `runner.wat` | Three synchronous imports, exported host operations, program state and part selection |
| `common.wat`, `values.wat`, `numbers.wat` | WasmGC arrays, collections, operators, integers and decimals |
| `buffers.wat`, `strings.wat`, `unicode.wat` | Scalar access, text buffers, Unicode 15.1 and grapheme processing |
| `functions.wat` | Environments, reservations, patterns, partial application, call trampoline, rollback and library bootstrap |
| `services.wat`, `regex.wat`, `md5.wat` | Public service implementations |
| `fast.wat`, `bits.wat`, `fast-sequences.wat` | Optional library accelerators |
| `literals.wat`, `assemble.py`, `tables.py` | Fixed strings and packed Unicode data |

## Link a backend

[assemble.py](assemble.py) lists the complete shared declarations. A backend
adds its own WAT files and a final fragment. The assembler interns quoted
literals, packs the [Unicode data](ucd.json) and defines the initial
`$optimized` flag. The [Unicode generator](generate_unicode.py) and
[licence](UNICODE-LICENSE.txt) live alongside the generated data.

The backend supplies operations that depend on how it represents programs.
For example, `$lambda_body` either evaluates a linked expression or dispatches
a compiled function through a Wasm table. Dasher's final fragment is its
[emitter](../../implementations/dasher/src/emit.wat). The Santa compiler
supplies the generated WAT at the end of its [template](../../reference/compiler/runtime/).

## Test a runtime change

Build Dancer and install both projects' prerequisites first. From the root,
run the focused tests before comparing the two library modes.

```sh
make -C implementations/dasher test
make check-compiler
make conformance IMPL=dasher
make compare-core IMPL=dasher
make verify-compiler
```

The CLI tests exercise both backends with the same
[output safety checks](test-output.cjs). Run transport checks only in an
isolated loopback environment as described in the
[host coverage guide](../../conformance/host-coverage.md).
