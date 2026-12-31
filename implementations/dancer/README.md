# Dancer · Santa register VM in Rust

Dancer implements santa-lang 2.0 in Rust and is tested against conformance suite `2.0.0`. The compiler emits a register instruction stream for each function and section. The same machine runs user code and the 72 Santa definitions in the embedded standard library.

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

The module has one import, `santa.print(address, length)`. It receives each line of output as it is produced, so a page can show it even if the run is stopped. Copy the bytes before returning, or pass a function that does nothing. Each Worker should instantiate the module once and enforce an elapsed time limit. A program that needs more than about 192 MiB ends in `Resource`. One large allocation can still exceed the 256 MiB that the module may use and trap, so catch that as well. Encode source as UTF-8 and write it to the address returned by `alloc(length)`. Call `evaluate(address, length, test)` with 0 for normal execution or 1 for tests. Tests skip `@slow`. For section-free source, `disassemble(address, length)` returns register instructions. Both calls return an address for `result_len()` bytes of UTF-8 JSON containing `ok` and `output`. A failure ends `output` with the same report as the CLI prints. Refresh memory views after calls, then read the result before executing again. The browser host captures `puts` and returns `nil` for all `read` calls.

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
A virtual host should reject paths outside its own root. Pass an absolute entry path if an import may leave its directory and return, since only then can both spellings name one module. `Error::file` gives the imported file of a location or stack frame, relative to the directory of the entry. `Error::message` is the text of a diagnostic, `Error::report` adds the source line and frames, and `Display` puts the position and message on one line.

An embedded program may use all the memory of its host. To end it in `Resource` instead, install the counting allocator and set a limit in bytes before each run. The count covers the whole process, so run one engine at a time.

~~~rust
use santa_dancer::memory;

#[global_allocator]
static MEMORY: memory::Counted = memory::Counted;

memory::limit(512 << 20);
~~~

The engine runs on the stack of the calling thread and assumes 2 MiB, the default of a Rust thread. If yours is larger or smaller, say so on that thread before a run. Allow several MiB to compile an expression with thousands of chained operators, and for any build without optimization.

~~~rust
santa_dancer::stack::size(64 << 20);
~~~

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

A program that needs too much memory ends in a `Resource` error. The limit is 4 GiB, or less where the machine has under 8 GiB or a container or `ulimit -v` allows less. Set `SANTA_DANCER_MEMORY` to a number of MiB to change it. The limit counts what the program holds between operations. A single native operation can pass it for a short time, so a limit close to what the machine has can still end in an abort. So can a `ulimit -v` below about 200 MiB, which leaves too little room for the allocator itself.

The VM permits 4,096 nested calls of user functions outside tail position. The CLI runs a program on a stack of 256 MiB (less if `ulimit -v` allows under 2 GiB), of which the operating system only provides what the program touches. A program that uses it up before the 4,096 calls ends in `Resource` too, for example if every call goes through a hundred lazy stages. The 1,024 nested calls that the [specification](../../language/specification.md#72-application) requires have 256 KiB each. The WebAssembly build counts library calls and lazy stages as well and stops at 320 in total, or 105 nested calls through a `sort` comparator. Chromium gives a worker room for about 500 applications, and running out of it would end the module without a Santa diagnostic. The parser limits nested operands and nested patterns to 512, and a chain of operators, suffixes, declarations or alternatives to 10,000 links, or 1,000 in WebAssembly. Lists, dictionaries, closures and lazy sequences may nest as deep as the memory limit allows. Sets may nest to 200 levels inside a set member or a key. A single list or string repetition is limited to 256 MiB of logical element storage, with an exception for a single-element List repeated up to 67,108,864 times using shared storage. The regex engine uses explicit backtracking, with at most one million outstanding choice points and 512 nested groups. Backtracking can require exponential time. Integer sizes, memo tables, reachable collections and the per-invocation store count towards the memory limit. A single padded list extension has the same 256 MiB bound as repetition. Optimized left shifts reject distances of 2³¹ bits or greater for nonzero operands. Live closures and memoized arguments or results intentionally retain their reachable storage. No language-level execution timeout is imposed.

## Source data

The shared [standard.santa](../../stdlib/standard.santa) by Edd Mann is embedded byte for byte. Unicode 15.1.0 default grapheme, case and character property tables can be regenerated from the Unicode Character Database using `python3 tools/unicode.py`. The generator caches raw inputs in `unicode/cache`. The Unicode data license is in `unicode/LICENSE.txt`. MD5 is provided as the specified puzzle compatibility function.
