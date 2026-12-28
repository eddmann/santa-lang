# Dancer · Santa register VM in Rust

Dancer implements santa-lang 2.0 in Rust and is tested against conformance suite `2.0.0`. The compiler emits a register instruction stream for each function and section. The same machine runs user code and the 71 Santa definitions in the embedded standard library.

## Build and run

From the monorepo root, run `make build IMPL=dancer` to build the `santa-dancer` package or `make test IMPL=dancer` to include its native tests and the shared examples. The commands below run from `implementations/dancer/`.

Use Rust 1.85.1 or later, Cargo, a C toolchain, pkg-config, and the development packages for libcurl (with HTTP and TLS), OpenSSL and zlib. The lockfile fixes Rust dependency versions. The generated Unicode data and standard library ship in the repository.

~~~sh
cargo build --release --locked
cargo test --release --locked
target/release/santa --version
target/release/santa -e '1.. |> filter(_ % 3 == 0) |> take(4) |> sum'
target/release/santa -o jsonl -e 'input: [6,7]; part_one: fold(1,*,input)'
target/release/santa -t -e 'part_one: input+1; test: {input: 4; part_one: 5}'
target/release/santa-disasm -e 'let twice = |n| n * 2; twice(21)'
~~~

The CLI accepts a final path, an inline expression or stdin. See `santa --help` for switches. It adds `puts` and `read` to the standard environment. There is no persistent REPL. The primary binary does not read conformance configuration variables.

The root `make build IMPL=dancer` also installs [Tinsel](../../tooling/tinsel/).
After a standalone Cargo build, run `make tinsel IMPL=dancer` from the root.
Dancer forwards `santa fmt --check file.santa` and `santa check --types file.santa`
to the sibling `tinsel` or a copy on PATH. Use `santa -- fmt` or `santa -- check`
for files named after commands.

See [the architecture guide](ARCHITECTURE.md) for the compiler, register machine, persistent collections, tracing and diagnostic flags.

## Browser build

Use a Rust toolchain with the standalone WebAssembly target. With rustup and Node.js 18 or newer, run these commands from `implementations/dancer/`.

~~~sh
rustup target add wasm32-unknown-unknown
bash tools/web.sh target/dancer.wasm
python3 ../../conformance/run.py --profile core --dump >target/core.jsonl
node tests/web.mjs target/dancer.wasm target/core.jsonl
~~~

The module has one import, `santa.print(address, length)`. It receives each line of output as it is produced, so a page can show it even if the run is stopped. Copy the bytes before returning, or pass a function that does nothing. Each Worker should instantiate the module once and enforce an elapsed time limit. Encode source as UTF-8 and write it to the address returned by `alloc(length)`. Call `evaluate(address, length, test)` with 0 for normal execution or 1 for tests. Tests skip `@slow`. For section-free source, `disassemble(address, length)` returns register instructions. Both calls return an address for `result_len()` bytes of UTF-8 JSON containing `ok` and `output`. Refresh memory views after calls, then read the result before executing again. The browser host captures `puts` and returns `nil` for all `read` calls.

To run a virtual project, pass UTF-8 JSON to `evaluate_files(address, length, test)` or
`disassemble_files(address, length)` using the same buffer and result protocol.

~~~json
{"entry":"main.santa","files":{"main.santa":"import \"./answer.santa\"","answer.santa":"42"}}
~~~

Use slash-separated paths relative to the virtual root. The import resolver sees only the supplied files.
The single-source functions have no resolver.

## Embedding

~~~rust
use santa_dancer::Core;

let program = Core::compile(b"let square = |x| x*x; square(9)")?;
assert_eq!(program.eval()?.to_string(), "81");
# Ok::<(), santa_dancer::Error>(())
~~~

`Core::compile` rejects all sections. Calls to `eval` create independent stores. To run a puzzle, use `Program::compile(source, false)` and `Program::run` with a host, configuration and library bytes. Program execution returns whether the tests passed. The host receives typed results. The Core adapter accepts a standard library override from `SANTA_CONFORMANCE_LIBRARY` and runs that source without library shortcuts, even when the bytes match the embedded library. The optimized mode runs the embedded source with the guarded paths described in [the architecture guide](ARCHITECTURE.md).

The file CLI, Core adapter and disassembler resolve literal imports relative to each importing file.
Inline and stdin programs have no resolver. Embedders can provide a source map or a file reader.
For example, after obtaining the entry bytes and path, use
`Core::compile_with_resolver(source, Some(path), |p| std::fs::read(p).ok())` or
`Program::compile_with_resolver(source, false, Some(path), reader)`.
The reader receives normalized paths at compile time. A missing file returns `None`.
A virtual host should reject paths outside its own root. Pass an absolute entry path if an import may leave its directory and return, since only then can both spellings name one module. `Error::file` gives the imported file of a location or stack frame, relative to the directory of the entry.

## Verification

Run these commands from `implementations/dancer/`. The shared suites are two directories up in the monorepo. Use Python 3.10+ and a host that allows loopback. Run the synthetic transport checks with public egress disabled.

~~~sh
python3 "../../conformance/run.py" --profile cli --report target/cli.json -- "$PWD/target/release/santa"
python3 "../../conformance/run.py" --profile core --core-api --library-mode source --report target/source.json -- "$PWD/target/release/santa-core"
python3 "../../conformance/run.py" --profile core --core-api --library-mode optimized --report target/optimized.json -- "$PWD/target/release/santa-core"
python3 "../../conformance/run.py" --mock-aoc --match '^transport[.]' --report target/transport.json -- "$PWD/target/release/santa-transport"
python3 "../../benchmarks/run.py" --label dancer --report target/performance.json -- "$PWD/target/release/santa"
~~~

The test-only `santa-transport` binary maps the exact HTTPS Advent of Code origin onto the synthetic IPv4 loopback endpoint supplied by the harness. It refuses all other external destinations. Run it only with synthetic credentials.

## Host behavior and limits

Local reads use the source file's directory or the current directory for stdin and inline source. Network reads use libcurl with its TLS certificate checks, disabled proxies, a fresh handle and a 20 second timeout per hop. HTTP and HTTPS URLs containing userinfo, spaces, control characters or backslashes are rejected. At most five redirects are followed for ordinary GETs. The authenticated puzzle GET is restricted to the fixed HTTPS origin and does not follow redirects. Tokens containing nonprinting bytes, spaces or semicolons are refused. Successful puzzle data is cached using exclusive creation, with mode 0600 on Unix. When its output is closed or cannot be written, the CLI stops with status 1. CLI scripts have file and network access under the invoking account. Use an OS sandbox and resource limits for untrusted programs.

The CLI reserves a 64 MiB worker stack. The VM permits 4,096 nested non-tail applications, counting library callbacks, and so at least the 1,024 nested user calls that the [specification](../../language/specification.md#12-failures-and-conformance-evidence) requires. The WebAssembly build stops at 320, or 105 nested calls through a `sort` comparator. Chromium gives a worker room for about 500 applications, and running out of it would end the module without a Santa diagnostic. The parser limits nested operands and nested patterns to 512, and a chain of operators, suffixes, declarations or alternatives to 10,000 links, or 1,000 in WebAssembly. Lists, dictionaries, closures and lazy sequences may nest as deep as memory allows. Sets may nest to 200 levels inside a set member or a key. A single list or string repetition is limited to 256 MiB of logical element storage, with an exception for a single-element List repeated up to 67,108,864 times using shared storage. The regex engine uses explicit backtracking, with at most one million outstanding choice points and 512 nested groups. Backtracking can require exponential time. Integer sizes, memo tables, reachable collections and the per-invocation store are subject to available memory and platform-sized allocation limits. A single padded list extension has the same 256 MiB bound as repetition. Optimized left shifts reject distances of 2³¹ bits or greater for nonzero operands. Live closures and memoized arguments or results intentionally retain their reachable storage. Programs may exhaust host memory, including when consuming infinite inputs. No language-level execution timeout is imposed. Embedded users should provide suitable thread stack space and host resource budgets.

## Source data

The shared [standard.santa](../../stdlib/standard.santa) by Edd Mann is embedded byte for byte. Unicode 15.1.0 default grapheme, case and character property tables can be regenerated from the Unicode Character Database using `python3 tools/unicode.py`. The generator caches raw inputs in `unicode/cache`. The Unicode data license is in `unicode/LICENSE.txt`. MD5 is provided as the specified puzzle compatibility function.
