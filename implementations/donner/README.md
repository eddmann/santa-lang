# Donner · Santa 2.0 on the JVM

Donner compiles Santa to Java 25 class files using the JDK Class-File API. Run a
source file, inspect the generated instructions, package a program as an executable
JAR or keep compiled code in a Java process. [How the compiler works](ARCHITECTURE.md).

## Build and run

Install JDK 25, Make, curl and sha256sum. Set `JAVA_HOME` to the JDK directory
or put its tools on PATH. The root build also needs Python 3 and the Rust toolchain
for [Tinsel](../../tooling/tinsel/). Run these commands from the repository root.

```sh
make build IMPL=donner
santa=implementations/donner/santa
"$santa" --version
"$santa" -e '1..=6 |> map(_ * 2) |> sum'
"$santa" -t examples/advent-of-code/floors.santa
"$santa" -o jsonl examples/advent-of-code/floors.santa
"$santa" fmt --check examples/
"$santa" check examples/
```

The launcher forwards `fmt` and `check` to the shared Tinsel binary before
starting Java. To build the Java implementation alone, use
`make -C implementations/donner`. The first build downloads ICU4J 75.1 from
Maven Central and verifies the pinned SHA-256. To build offline, set `ICU` to
an absolute path to the same dependency. Every build checks the pinned digest
of cached and locally supplied JARs. The build compiles the canonical
[standard library](../../stdlib/standard.santa) and bundles both source and
compiled definitions. The resulting `build/donner.jar` includes ICU4J.

## Inspect and distribute a program

```sh
implementations/donner/santa bytecode examples/fundamentals/double.santa
implementations/donner/santa compile examples/fundamentals/double.santa -o double.jar
java -jar double.jar
```

Look for `body0`, the script, and `body1`, the function that doubles its argument.
The packaged program prints 42. The disassembler only
prints instructions. The compiler refuses to overwrite a file. The resulting JAR
contains the compiled program and all its imports, their original source
for diagnostics and the runtime.
Distribute it only if sharing that source is appropriate. It requires Java 25,
accepts Runner flags such as `-t` and `-o json` and has a fixed program.
Relative reads use the working directory for a packaged program, stdin or
inline code. Source files use their own directory. Ship input files separately.
Java decodes file names with the character set of the locale. The `santa`
launcher selects UTF-8 itself. For a packaged JAR that reads files with
non-ASCII names, set a UTF-8 locale such as `LC_ALL=C.UTF-8`.

Programs run on a thread with a 64 MiB stack, including in a packaged JAR.
Runaway recursion and a full heap end in a `Resource` error with exit status 2.
Filling the heap can take minutes, and less with a smaller `-Xmx`.
A `read` of a URL yields nil after 20 seconds, including redirects and the
body. If standard output is closed or full, the program stops with one line on
standard error and status 1. On Linux, arguments that are not valid UTF-8 are
refused in the same way.
The HotSpot launcher uses a 16 MiB initial heap, a 1200 MiB
maximum heap, serial GC and first-tier compilation for short scripts. To use your JVM’s own compiler and
memory policy, run `java -jar implementations/donner/build/donner.jar FILE`.
Tinsel is available through the shell launcher.

### Optional HotSpot class sharing

For repeated launches on the same JDK, `make cds` builds and tests a local
dynamic class-data archive. From `implementations/donner`, run

```sh
make cds
java -XX:SharedArchiveFile=build/donner.jsa -XX:TieredStopAtLevel=1 \
  -XX:+UseSerialGC -Xms16m -Xmx1200m -jar build/donner.jar -e '6 * 7'
```

Rebuild the archive when the JDK or the runtime JAR changes. Keep it local.
The ordinary launcher does not depend on the archive. Class sharing can
reduce startup work for runtime classes. Each new Santa source still gets
its own generated class. Packaging requires the JDK ZIP filesystem module
(`jdk.zipfs`), included in a full JDK 25 installation.

## Run multiple files in one JVM

From the repository root, send UTF-8 file paths to the source runner.

```sh
printf '%s\n' examples/fundamentals/double.santa examples/fundamentals/double.santa |
  implementations/donner/santa --persistent
printf '%s\n' examples/advent-of-code/floors.santa |
  implementations/donner/santa --persistent -t
```

Keep stdin open for a long-running client. Use `-t` for tests and add `-s` to
include slow tests. These flags apply to every file in this process. All replies
are JSON Lines. Wait for the first record, `{"type":"ready","protocol":1}`.
Then send one line per request. There is no prompt or shell quoting.

| Request | Behaviour |
| --- | --- |
| `PATH` | Run the file and emit the standard JSON Lines result and progress patches. |
| `:prepare PATH` | Read, compile, link and validate sections without executing the file. |
| `:clear` | Release cached programs. |
| End of input | Exit after all preceding requests. |

Every request ends with a flushed record such as
`{"type":"done","id":2,"exit":0,"cache_hit":true}`. IDs start at 1.
Read `exit` as the per-request CLI status. A missing file gives exit 1 and
a `stderr` field. Language errors and failed tests use the standard JSON
diagnostics and statuses. The process continues after these failures. The
process exit status describes the pipe itself. Send paths beginning with a
reserved command as `./NAME`. Paths cannot contain a line break.

The runner reads the file on each request and looks up its decoded source.
Changing a file invalidates reuse even if its timestamp and size stay the same.
Identical programs in different directories can reuse compiled code. File
reads still resolve beside the requested script. Each invocation starts fresh
bindings, memo tables, host functions, output buffers and Runner snapshots.
Only 32 recent programs of at most 262,144 UTF-16 units each are retained.
Larger files and programs with imports execute without caching so edits to
dependencies always take effect. A hit reuses code, never answers.

For long-lived workloads, compare the default launcher with
`java -XX:+UseSerialGC -Xms16m -Xmx1200m -jar implementations/donner/build/donner.jar --persistent`.
This lets HotSpot choose higher compilation tiers. Measure the first request
separately from repeated requests because compiler warmup costs vary by
program.

Use one pipe per trusted client. The process inherits its working directory,
permissions and environment, including any AoC credentials, at launch.
There is no network listener. Requests run sequentially. For hard deadlines
supervise the process, terminate it on timeout and start a fresh one. Keep
a separate process for workloads that require independent resource limits.

## Reuse compiled code in Java

Use `implementations/donner/build/donner.jar` on the class path. A program can
be shared across independent sessions. Here is a complete Java 25 source file.

```java
import donner.Program;
import donner.Values;
import java.util.Map;

class Example {
    public static void main(String[] args) {
        var program = Program.compile("1..=6 |> map(_ * 2) |> sum");
        for (int i = 0; i < 3; i++) {
            var session = program.start(Map.of());
            System.out.println(Values.display(session.run()));
        }
    }
}
```

Use `Program.compile(source, path)` with the source file's path to enable
relative imports. The single-argument overload, stdin and `-e` have no file
origin and report `Import` for a module reference.

This API evaluates the top level with no host functions supplied. The CLI also
binds `read` and `puts` and runs puzzle sections. A session has mutable state
and is intended for one thread at a time. Only load trusted JARs and program
images. Source execution is not sandboxed. The CLI can read local files and
HTTP(S) resources. The optional AoC credential goes only to the designated
HTTPS puzzle origin. Credentialled requests refuse redirects. The test transport
is compiled separately and restricted to loopback.

## Verify

Both `make test` and the conformance suite need Python 3.10+, a C compiler and Unix sockets.

```sh
make test IMPL=donner
make conformance IMPL=donner
make compare-core IMPL=donner
make check-tools IMPL=donner
```

Each CLI or Core harness run starts one JVM for its cases. The client in
`tools/client.c` transports the current directory, arguments, stdin, both
output streams and exit status. Each request creates a fresh program and Runner.
The worker reads `SANTA_CONFORMANCE_LIBRARY` from the first request and
keeps that library for the run. A regression test changes a definition in a
temporary library and checks that the worker uses it in source mode.
The transport fixtures start individual test processes. To test one case without
the worker, invoke the standard driver directly.

```sh
python3 conformance/run.py --profile cli --match '^text[.]mixed$' -- implementations/donner/santa
java -Ddonner.library=stdlib/standard.santa -jar implementations/donner/build/donner.jar examples/fundamentals/double.santa
```

The second command compiles the reference Santa definitions without Java
specialisations. The [architecture guide](ARCHITECTURE.md) describes class size,
stack, integer and collection limits. Donner implements the portable CLI and
Runner. There is no interactive REPL.

## Profile the generated code

From `implementations/donner` after building, use the same HotSpot settings
for each revision. The diagnostic compiles four public Santa expressions
once and verifies every answer. It reports median thread CPU nanoseconds
and thread allocation bytes for nine sessions after four warmups. An optional
recording path enables JDK Flight Recorder and a summary of sampled sites.
Collect timings separately from JFR.

```sh
java -XX:TieredStopAtLevel=1 -XX:+UseSerialGC -Xmx640m -cp build/donner.jar tools/Profile.java
java -XX:TieredStopAtLevel=1 -XX:+UseSerialGC -Xmx640m -cp build/donner.jar tools/Profile.java profile.jfr
jfr view hot-methods profile.jfr
jfr view allocation-by-site profile.jfr
```
