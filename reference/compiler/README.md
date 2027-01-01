# Compiling Santa

A self-hosted Santa 2.0 compiler targeting WebAssembly. Read the
[architecture guide](ARCHITECTURE.md) to trace a closure through the compiler.

Start with a function that returns a function.

```santa
let scale = |k| |x| if x > 0 { k * x } else { 0 }
scale(2)(21)
```

The Santa compiler generates one Wasm function for each lambda. The first
call creates a closure that keeps the environment containing `k` alive. The
second binds `x`, branches and multiplies. You can save this program today
and run it tomorrow without the Santa compiler or the original source files.

## Try it

On Linux use Node.js 24, Python 3, Make and `wasm-tools` 1.227.1. Install
curl for HTTP reads. From the repository root, build Dancer once or pass
`SANTA=/absolute/path/to/santa` to select an existing seed engine.

```sh
make build IMPL=dancer
make check-compiler

reference/compiler/santa -e 'let scale = |k| |x| k * x; scale(2)(21)'
reference/compiler/santa --emit-wasm build/wasm/scale.wasm \
    -e 'let scale = |k| |x| k * x; scale(2)(21)'
node reference/compiler/run.cjs build/wasm/scale.wasm
```

Both runs print `42`. Choose a new output path for each invocation.
The compiler refuses to overwrite existing files and links. For a puzzle file, pass the file path and add `-t`
to run its tests. Use `-o json` for structured results. The saved module
contains the linked imports and source text for diagnostics. Treat the
module as a copy of the source when sharing it. Runtime `read` calls still
use the host, with local files relative to the artifact at execution time.

## Rebuild the compiler

`make bootstrap-compiler` runs [main.santa](main.santa) on the compiler's own
sources. The desktop engine executes it once to produce C1. C1 reads the
same files and emits C2. C2 produces C3. [The bootstrap](bootstrap.cjs)
validates each module, prints its SHA-256 and requires all three binaries
to match byte for byte. It also checks that compiling the standard library
once and reusing it gives the same compiler. Outputs live in `build/wasm/`.

Once you have a trusted compiler, you can remove the desktop dependency.

```sh
make check-compiler WASM_SEED=build/wasm/c3.wasm
```

This runs all three generations in WebAssembly. Use this route when the
saved compiler understands the syntax of the new compiler. The build
loads the seed before replacing the outputs. The compiler is a separate
reference project alongside [Interpreting Santa](../interpreter/) and [Dasher](../../implementations/dasher/).

## Follow the code

1. [main.santa](main.santa) reads a compilation job. The [shared Santa
   frontend](../../shared/santa/) parses the source, checks syntax and
   resolves the import graph. A filesystem host supplies requested files.
2. [compile.santa](compiler/compile.santa) compiles [standard.santa](../../stdlib/standard.santa),
   imported modules, user code and Runner sections. Library functions take
   the first slots in a single Wasm function table.
3. [emit.santa](compiler/emit.santa) turns expressions into instructions.
   Look for `closure`, `body` and `binary` to see captured bindings, forward
   references, short-circuiting and tail calls. [wat.santa](compiler/wat.santa)
   builds the instruction text. [patterns.santa](compiler/patterns.santa)
   encodes pattern data, literals and source locations.
4. [host.cjs](host.cjs) moves files and WAT between processes. Python
   assembles a fixed [runtime template](runtime/) from handwritten WAT.
   `wasm-tools parse` encodes the finished text as a binary. These tools
   never receive the Santa syntax tree.
5. WasmGC supplies storage for values and lexical environments. The
   [runtime](runtime/compiled.wat) dispatches closures by table index.
   It shares Dasher's value operations, primitives, call trampoline and
   Runner. The linked artifact excludes Dasher's parser, evaluator and
   compiler. Its three synchronous host imports are `io.read`, `io.puts`
   and `io.source`. Use a WasmGC host with exception handling and tail calls.

The compiler currently keeps whole lexical environments and uses dynamic
name lookup. Each program includes the full runtime and library. The
desktop runtime limits nested user calls to 4,096. Tail calls reuse the
trampoline. Actual limits also depend on V8 stack, memory and module size.
The host caps captured subprocess output at 128 MiB.

## Check behaviour

`make check-compiler` adds [focused tests](test.cjs) to the bootstrap. One
test erases the closure example's embedded source text before executing
the module. Another changes the body of `sum` in the source library and
checks that its new result reaches the program.

`make verify-compiler WASM_JOBS=2` also runs the following selections.

- The [source-only bootstrap](source-bootstrap.cjs) disables accelerators
  in a copy of the compiler itself and requires that copy to reproduce its
  own binary. This is slower than the three normal generations.
- Core uses the section-free compiler twice. Source mode compiles the
  supplied library with accelerators disabled. Optimised mode enables
  eligible shortcuts. Set `SANTA_CONFORMANCE_LIBRARY` to override the
  source file when running [verify.py](verify.py) in source mode.
- Runner compiles sections and checks test and solution results. Both
  profiles use the canonical fixture generator and protocol comparison.
  Workers reuse compiled code and the library fragment. Each job gets
  new compiler and program instances.
- CLI runs the CLI group through the real launcher, including files,
  standard input, exit status and structured output. Review text output
  separately. Reports are written to `build/wasm/`.

For a focused run use `python3 reference/compiler/verify.py core --match '^imports[.]'`.
For trusted builds only, `SANTA_WASM_COMPILER` selects a different compiled
compiler and `SANTA_WASM_LIBRARY` selects the matching `library.json` cache.

The [additional transport tests](../../conformance/host-coverage.md)
require network isolation. On Linux with user namespaces and iproute2,
start a private network with loopback only and use the test entry point.

```sh
unshare -Urn sh -ec '
  ip link set lo up
  unset SANTA_CLI_SESSION_TOKEN
  export SANTA_WASM_LIBRARY="$PWD/build/wasm/library.json"
  python3 conformance/run.py --profile cli --group cli --mock-aoc \
    --match "^transport[.]" --report build/wasm/transport.json -- \
    "$PWD/reference/compiler/transport-test"
'
```
