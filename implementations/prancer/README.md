# Prancer · santa-lang 2.0 on BEAM

Prancer is the Erlang implementation of [santa-lang 2.0](../../language/specification.md). It compiles programs and the [shared standard library](../../stdlib/standard.santa) to BEAM instructions. It implements Core, Runner and CLI. Conformance reports use revision `2.0.0`.

Choose Prancer to embed Santa in an Erlang application or inspect the bytecode produced by the OTP compiler. Launching a VM and compiling source on every invocation adds overhead for short scripts. For repeated runs, compile the source once with `santac`. See [Architecture](ARCHITECTURE.md) for the runtime, optimizations and memory model.

## Build and run

Use GNU Make, a POSIX shell, and Erlang/OTP 27 or later with its compiler, standard library, Crypto, Inets, SSL and public-key applications. EUnit is needed for the tests. From the monorepo root, `make -C implementations/prancer` builds Prancer alone offline.

The root command `make build IMPL=prancer` also builds the C bridge and Tinsel. Install Python 3, a C11 compiler and Rust with Cargo. Cargo needs network access on the first build unless its dependencies are already cached. Run `make test IMPL=prancer` for Prancer’s tests and the shared examples.

Run the commands below from `implementations/prancer/`.

```sh
make
./santa --version
./santa -e '1..=10 |> map(_ * 2) |> sum'
printf 'let f = |x| x * x; f(9)\n' | ./santa -o json
./santa examples/puzzle.santa
./santa -t -s -o jsonl examples/puzzle.santa
make test
```

Use `./santa --help` for options. The CLI supports file, inline and stdin sources, test and slow-test modes, text, JSON and JSON Lines. A successful run exits 0. Invocation errors exit 1, language errors 2 and completed tests with mismatches 3. `./santa-core` uses the same protocol for scripts, omits CLI externals and rejects sections statically.

### Import a file

In a file, use `let double = import "./lib/double.santa"` to bind the final
value of a second file. The compiler resolves each relative path from the
file that contains it and checks all dependencies up front. Each dependency
runs on first use with the standard library and its own bindings. Runner
sections, `puts` and `read` are available only to the entry program. Inline
code, stdin and the source-only embedding API have no file resolver.
`santac` includes dependencies in the generated BEAM file.

### Format and check

Run `make tinsel IMPL=prancer` from the monorepo root to install [Tinsel](../../tooling/tinsel/) beside Prancer. The launcher looks for the optional `tinsel` executable beside `santa`, then on `PATH`. It passes both commands to Tinsel without starting the Erlang VM.

```sh
./santa fmt examples/puzzle.santa
./santa fmt --check examples/
./santa check --types examples/puzzle.santa
```

See `./santa fmt --help` and `./santa check --help` for options. To execute a file named `fmt` or `check`, use `./santa -- fmt` or `./santa -- check`.

### Compile ahead of time

```sh
mkdir -p _build
./santac examples/closures.santa _build/closures.beam
./santa-run _build/closures.beam -o json
./santa-disasm _build/closures.beam
```

`santac` creates a new output file and refuses to overwrite an existing path. Choose a fresh filename when recompiling. Run `make inspect` for the complete example. The example's exported `plan/0` constructs a setup function. Its instructions build the curried multiplier with `make_fun3`, enter a lexical capture with `santa_env:enter/3`, then call `santa_value:op/4` to multiply the arguments. The result is `12`. See the [annotated BEAM walkthrough](docs/BEAM.md) or inspect the actual instruction listing in `_build/closures.disasm`. Use `./santa-disasm ebin/santa_standard.beam` to inspect the compiled standard library.

Recompile existing artifacts with this version of `santac` after upgrading the runtime. The compiled file uses the fixed internal module name `santa_program` and depends on this runtime and compatible OTP bytecode support. `santa-run` takes the compiled file first and accepts the normal output and test switches after it. Relative reads use the compiled file's directory. Only run trusted BEAM files. Loading BEAM bytecode permits arbitrary code execution with the caller's privileges. The file contains the program's source text and that of its imports for error messages.

### Reuse a local VM

For a trusted, single-client benchmark, `tools/persistent` keeps one compiled program in memory. Run it after `make`. It reads Santa source paths from a pipe. No network listener or new CLI flag is required.

```sh
printf '%s\n' ':prepare examples/puzzle.santa' examples/puzzle.santa examples/puzzle.santa | tools/persistent
```

The first line of output is `{"type":"ready","protocol":1}`. Each input line receives a one-based request ID. A line starting with `:prepare ` compiles without executing. A plain path executes the file and streams the usual JSON Lines events. A final object such as `{"type":"done","id":2,"exit":0,"cache_hit":true}` closes each request. Compare object fields independently of key order. Exit 1 means the file could not be read. Exit 2 indicates a compilation or execution failure. Close stdin to stop.

Every request rereads the file. Identical bytes reuse the current module, even across different paths. For programs with imports the host resolves the dependencies again and compares the linked syntax trees before reusing code. Relative reads use the directory of the requested source. Each execution starts fresh with a new store, library bindings and console. Timings for prepared requests include the source read and cache check. The process still holds the VM and compiler in memory. This host does not forward session credentials. It permits ordinary local file and network access under your account. Supply trusted code only and enforce deadlines and memory limits outside the VM.

## Core embedding

After `make`, start `erl -pa ebin`. The section-free entry point accepts UTF-8 bytes and returns a value or a diagnostic.

```erlang
{ok, V} = santa:eval(<<"[1,2,3] |> map(_ * 2)">>).
santa:type(V).     % <<"List">>
santa:display(V).  % <<"[2, 4, 6]">>
{error, #{code := 'Section'}} = santa:eval(<<"part_one: 42">>).
{ok, Beam} = santa:compile(<<"part_one: 42">>, runner).
file:write_file("answer.beam", Beam).
```

Returned values are opaque for inspection and display. Mutable locations belong to a single execution. The evaluator serializes dynamic module replacement on the current node and uses a fresh worker for each script. A script that exceeds the memory limit below returns a `Resource` error, whatever else the node holds. So does one whose result would exceed the heap's half of the limit as a copy, which repeats shared data wherever it occurs. The host should impose a time budget when evaluating untrusted programs.

## Unicode data

The compressed `priv/ucd.dat` contains Unicode property bytes and full case mappings. See [the Unicode license](priv/UNICODE-LICENSE.txt). To regenerate it, download [Unicode 15.1 UCD.zip](https://www.unicode.org/Public/zipped/15.1.0/UCD.zip) and run `python3 tools/ucd.py PATH/TO/UCD.zip` from this implementation directory. The generator checks the archive digest before reading it.

## Conformance

Use Python 3.10+ and a C11 compiler on a POSIX system supporting Unix-domain sockets. Pass the repository root as the first argument to `tools/check`. A standalone specification distribution containing `conformance` and `stdlib` works too.

```sh
make bridge
tools/check ../.. --profile cli --mock-aoc --report _build/full.json
tools/check ../.. --profile core --core-api --match '^coreapi[.]' --report _build/core-api.json
```

The first command runs the full CLI profile, including the isolated transport scenarios. The second adds the three Core-only rejection cases. Omit the match filter to run all Core cases independently. For direct fresh-VM checks, run `python3 ../../conformance/run.py` with `-- ./santa` or `-- ./santa-core` and omit `--mock-aoc`.

To compare both paths against the same Core cases, run `make compare-core IMPL=prancer` at the monorepo root. To check one mode from this directory, use the bridge with an explicit mode.

```sh
tools/check ../.. --profile core --core-api --library-mode source --report _build/source.json
tools/check ../.. --profile core --core-api --library-mode optimized --report _build/optimized.json
```

Optimized mode is the default. It runs the compiled, bundled library with eligible native replacements. In source mode the harness supplies the path to `standard.santa` through `SANTA_CONFORMANCE_LIBRARY`. The bridge and `./santa-core` compile that file as ordinary Santa, even when the bytes match the bundled library. Both library replacements and indexed numeric loops are disabled. The production CLI ignores this test setting.

The test helper uses a 512 MiB budget by default so that runaway recursion
reaches a Resource diagnostic on shared hosts. Set `SANTA_PRANCER_MEMORY` to
override this. The bridge allows 120 seconds per request and the external
harness allows 130 seconds to include relay overhead. The report records
both the memory budget and the timeout.

The test helper starts one local VM and a private socket. A small C relay forwards the arguments, working directory, raw stdin and selected environment variables. It acknowledges every output chunk after writing it. The server creates one monitored Erlang process per request, compiles each program, reinitializes all bindings, and uses the CLI path for parsing, execution and output. In source mode it rereads the designated library and reuses compiled code only for byte-identical library contents. The test transport accepts loopback HTTP and translates the exact Advent of Code HTTPS origin to the supplied loopback endpoint after constructing the request. Public egress is refused by the adapter. The production CLI has no test transport flag.

## Access, limits and review

* Production `read` permits files reachable through the OS permissions of the CLI user. It supports HTTP(S), rejects URL credentials, validates TLS peers with the host certificate authorities, disables automatic redirects and checks the destination on each manual redirect. HTTP requests have an 8-second timeout and a 4-second connection timeout.
* Puzzle requests use the documented cache alongside the source and only send a session cookie to the canonical HTTPS origin. A token must consist of valid cookie octets. Authenticated requests reject every redirect. Caching uses exclusive creation. The CLI runs arbitrary Santa programs with these file and network privileges. Limit access outside the VM if needed.
* Default scripts use one normal scheduler. A program that needs too much memory ends in a `Resource` error. The limit is 4 GiB, or less where the machine has under 8 GiB or a container or `ulimit -v` allows less. Set `SANTA_PRANCER_MEMORY` to a number of MiB to change it. Half is for the heap, because collecting garbage copies it. At 4 GiB a function can nest more than a million calls. A repetition count or a List index is at most 2,147,483,647. OTP limits an Integer to 4,194,303 bits, about 1.26 million digits. These too raise `Resource`, as does a program that one BEAM module cannot hold. End-dependent operations on infinite inputs and nonproductive producers can run indefinitely. The test wrapper defaults to 60 seconds per case and stops a worker after 120 seconds.
* Lists start as native cons cells and get an index when edits, appends or pops reach past 128 values (see [Architecture](ARCHITECTURE.md#storage-and-traversal)). `size` of a List without an index walks it, so a loop that measures a long one on every step takes quadratic time. Display, hashing and some operations materialize the full List. The store conservatively retains older locations until an enclosing collection boundary. A large live graph can make scanning expensive. Snapshots retain their own versions of the reachable store. Regex backtracking can be exponential. Tail recursion avoids growth of the Santa control stack while reachable closures, cache entries and captured state still consume memory.
* No optional REPL or additional section handlers are provided. Check text presentation, denied-file behavior, TLS trust and timing on the deployment host. Automated fixtures are evidence for the covered executions only.
