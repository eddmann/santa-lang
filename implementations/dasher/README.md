# Dasher

Dasher is a preview implementation of Santa 2.0. The compiler and runtime are handwritten WebAssembly text (WAT). The same Wasm module can compile Santa source, evaluate a linked program, or emit another Wasm module that contains the program and its dependencies.

Build from a checkout containing the [shared runtime](../../shared/wasm/) and
[standard library](../../stdlib/). The desktop uses Node 24 for WebAssembly, files, network access and CLI presentation. JavaScript never implements a Santa operator, collection, function call or pattern match. There is no Rust compiler in the build. See [Architecture](ARCHITECTURE.md) for the compiler, execution model and host interface.

## Run a program

Install Make, Python 3.10+, [wasm-tools](https://github.com/bytecodealliance/wasm-tools) 1.227.1 and Node 24. HTTP reads also use curl. Run these commands from the repository root.

```sh
make -C implementations/dasher
./santa --impl dasher -e '1..=6 |> map(_ * 2) |> sum'
cd implementations/dasher
build/santa examples/puzzle.santa
build/santa -t examples/puzzle.santa
```

The expression returns `42`. The example puzzle returns `126` and `89`. The build directory contains three launchers, the engine and the library inputs. Leave it next to `host/`. The `fmt` and `check` subcommands delegate to Tinsel beside the launcher or on PATH.

## Compile once

```sh
build/santa --emit-wasm build/puzzle.wasm examples/puzzle.santa
node host/cli.cjs build/puzzle.wasm
node host/cli.cjs build/puzzle.wasm json --test
```

Use a fresh output path. The CLI opens the destination exclusively and
refuses to overwrite files or links, including the source itself.

The artifact contains the engine, linked imports, the library and source text for diagnostics. Treat it as source when deciding what to share. Compiling an entry does not run its setup or puzzle parts. Runtime file reads are relative to the artifact in this host. To move the artifact to another machine, also copy `host/` and its sibling `build/arguments.txt` for CLI diagnostics.

For local browser use, open `host/index.html` and select a trusted emitted file. A browser with WasmGC, exception handling and tail calls is required. Browser file and network reads return nil. For embedding, load `host/bridge.js` as a classic script or require it from Node.

```js
const runner = Dasher(bytes, { puts: console.log }).start();
const setup = runner.setup();
console.log(runner.display(setup.part("part_one")));
```

Use a fresh instance per independent execution. Values returned by a Wasm instance belong to it. For a script, display `setup.result`. To compile raw source in the same host, use `Dasher(engineBytes, io).compile(source, standardLibrary, false, true)` in place of `.start()`.

## Verify

Run from this directory. Reports go into `build/`.

```sh
make test
make artifacts
make source optimized
make cli
make transport
```

- `make test` checks desktop behavior, generated modules without the original source files, the exact set of imports, browser script loading, source-library overrides and direct versus emitted execution.
- `make artifacts` compares direct execution with a fresh emitted module for every compilable static Core, library and Runner fixture. It checks rejection diagnostics for the others. Source and optimized modes alternate. This extra compiler check runs separately from conformance.
- The Core harness uses `santa-core`. Setting `SANTA_CONFORMANCE_LIBRARY` selects the supplied file and disables every optional library accelerator, even when the bytes match. Desktop `santa` ignores that variable.
- `make warm` runs both Core modes and the CLI with a test-only Node worker. Only absolute-file batch JSON cases can reuse the compiled engine. Each case gets its own Wasm instance, parser, library, module cache and Runner. Other invocations use the normal process. Use the ordinary launchers for cold benchmarks.
- `make transport` uses the separate `santa-transport` launcher and an isolated loopback network. It requires Linux with user and network namespaces, `ip`, `setpriv` and curl. The public CLI ignores the mock origin.

The desktop bounds nested user calls at 4,096. Tail calls use a trampoline. Actual stack, memory, module size and execution limits depend on the Wasm host. This build does not target WASI. It needs three synchronous imports, described in [Architecture](ARCHITECTURE.md).
