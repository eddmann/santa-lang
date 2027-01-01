# Blitzen

Blitzen compiles Santa 2.0 to Racket. The command line and the `#lang santa`
reader use the same compiler and runtime for Core, Runner and CLI behaviour.
The desktop build targets Linux with a POSIX shell, GNU `date`, the `C.UTF-8`
locale and the full Racket 8.16 CS distribution. Run these commands from this directory in the checkout.

```sh
make build
./santa -e '1..=6 |> map(_ * 2) |> sum'
./santa -t -o json ../../examples/fundamentals/squares.santa
./santa --help
make test
```

The pipeline prints `42`. The first build compiles the reader, runtime and
standard library locally. No package link, network access or system-wide
installation is needed once Racket is on PATH. Keep this directory beside the
checkout's [standard library](../../stdlib/) in its original layout.

## Racket modules

Add the local collection directory to the search path and retain Racket's
default collections. Only Racket modules use a `#lang` line. Pass plain Santa
files to `./santa`.

```sh
export PLTCOLLECTS="$PWD/collects:$PLTCOLLECTS"
raco make tests/language.rkt
racket tests/language.rkt
racket -e '(require "tests/language.rkt") (exit (run #:test? #t #:output (quote json)))'
```

```racket
#lang santa
let double = _ * 2
1..=6 |> map(double) |> sum
```

Each module exports `run` with optional `#:test?`, `#:slow?` and `#:output`
keywords. Output is one of `'text`, `'json` and `'jsonl`. Running the file
starts its main submodule. Requiring it only loads the compiled code. Each call
starts a fresh execution and returns a CLI status integer.

The optional `#lang sleigh` reader in the full repository uses Blitzen to run
the [official single-file exporter](../../dialects/sleigh/src/export.santa)
during expansion. Try `racket tests/sleigh.rkt` with the same `PLTCOLLECTS`.
Use the repository launcher for multi-file Sleigh projects. The optional
reader is independent of the normal Santa build and needs the full checkout.

## Host interface and limits

- A file entry resolves imports relative to the importing file. Inline and
  stdin entries have no import resolver. The CLI supplies `puts` and `read`
  to the entry. Local reads use the entry directory or the working directory.
  This is a native process with the user's file and network privileges.
- HTTP and HTTPS reads use Racket's HTTP client. HTTPS uses its secure client
  context and system trust roots. Ordinary reads follow up to five HTTP(S)
  redirects. The AoC path uses the specified cache and only sends a session
  cookie for a direct request to the puzzle origin. That request refuses
  redirects. The production CLI has no test endpoint override.
- Blitzen permits 2,048 nested non-tail user calls. A single `*` repetition
  can produce up to 2,147,483,647 List items or 16,777,216 Unicode scalars.
  Repeated Lists share storage, so `[nil] * 30000000` can be indexed and
  updated with `assoc` without allocating 30 million individual slots.
  Traversing or printing the full List still visits every item. Racket's
  memory and object sizes also bound programs. The CLI imposes no time
  budget. Isolate untrusted input and enforce external limits on computation,
  memory and I/O. A nonproductive producer can run indefinitely.
- Initial `fmt` and `check` arguments forward to sibling `tinsel` or PATH.
  Use `--` to run a file with either name. No additional host functions,
  section handlers or interactive prompt are installed.

## Verification

`make test` runs Racket unit tests and real launcher checks from a temporary
directory. The [official harness](../../conformance/README.md) requires
Python 3.10+. These full runs reuse a Racket runtime between fresh invocations
and require a C compiler, Unix sockets and an executable temporary directory.

```sh
tests/suite core --core-api --library-mode source --report source.json
tests/suite core --core-api --library-mode optimized --report optimized.json
tests/suite runner --report runner.json
tests/suite cli --report cli.json
```

The relay has no language logic. It forwards argv, cwd, stdin, the two
relevant environment settings, stdout, stderr and exit status. Keep `--jobs`
at its default of one. The server starts one invocation at a time with a
60-second harness timeout per case. The timeout is overridable. For a fresh
OS process per case omit the relay and run the launcher directly.

```sh
python3 -B ../../conformance/run.py --profile cli -- "$PWD/santa"
python3 -B ../../conformance/run.py --profile core --core-api --library-mode source -- "$PWD/santa-core"
```

Run `make transport` separately in a network namespace with only IPv4
loopback enabled. The harness supplies synthetic credentials to the isolated
`santa-transport` adapter. It maps the exact puzzle origin to the harness
server and refuses any other external origin.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the compilation pipeline, bootstrap
paths, demand model and branch isolation.
