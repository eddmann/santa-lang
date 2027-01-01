# Comet

Comet is a Common Lisp compiler and command-line host for Santa 2.0.
It targets SBCL on Linux. Build with GNU Make, SBCL including the
`sb-md5` and `sb-posix` contribs, and a UTF-8 locale. The resulting image runs
without a separate Lisp installation. HTTP reads use curl on PATH. Python 3.10+
is needed for the tests.

Read [How Comet works](ARCHITECTURE.md) for the path from Santa source to
native code.

## Build and run

From the repository root, build the CLI and the shared [Tinsel](../../tooling/tinsel/)
helper. The launcher checks its own directory first and then PATH.

```sh
make build IMPL=comet
implementations/comet/santa --version
implementations/comet/santa check -e '1..=5 |> sum'
echo '1+2' | implementations/comet/santa fmt
make test IMPL=comet
make conformance IMPL=comet
make compare-core IMPL=comet
```

### Scaling

List slices, concatenation and indexed edits share storage. Sets,
Dictionaries and memo tables use a persistent hash trie for lookup.
From the repository root, run `make scaling IMPL=comet` and inspect
`build/scaling/comet.log`. Timing thresholds and timeouts are
advisory for Comet. Add `OPTIONS=--strict` to enforce them.
Program errors and conformance failures always fail their checks.

### Standalone build

From this directory, assuming `../../stdlib` and `../../conformance`
are present, run the following commands.

```sh
make
./santa -e '1..=5 |> map(|x| x * x)'
./santa -o json -e '1..=5 |> map(_ * 2) |> sum'
./santa -t -o jsonl puzzle.santa
make test
```

Alternatively, set `SANTA_ROOT` to the absolute path of an unpacked
Santa 2.0 kit before building or testing. Both shell launchers use
`build/comet`. `santa` accepts script and Runner sections.
`santa-core` rejects every section during validation and otherwise
uses the same CLI and host functions. Run `./santa -h` for options.
The standalone build leaves Tinsel installation to the host.

## Implementation

* `base.lisp`, `parse.lisp` and `link.lisp` scan Unicode source, parse by
  precedence, expand placeholder regions, check static restrictions and
  link file imports before evaluation.
* `compiler.lisp` lowers the parsed program to ordinary Common Lisp
  forms and calls SBCL's native compiler. Generated functions use Lisp
  lexical variables for Santa environments and return the resulting
  environment along with the value. Separate compilation units keep
  large data literals and long sequences of declarations practical.
* `bindings.lisp` uses immutable environment lists pointing to cells.
  Reserved locations stay separate from visible bindings. Pattern
  probes share a cursor per structural path within one match. Lazy
  tails snapshot the already observed prefix.
* `calls.lisp` checks partial and variadic calls. Tail calls return
  dispatch requests to a loop. Pending memo writes and break handlers
  live with that loop. `runner.lisp` journals cell changes and rolls
  them back when a part or assertion finishes, preserving shared
  references and identity. Console effects are outside that journal.
* `values.lisp` implements equality, arithmetic, Display, iteration and
  lookup. `pages.lisp` implements List slices and balanced concatenation.
  `tables.lisp` indexes keys and tracks insertion order separately.
* `services.lisp` installs the 11 primitive services and the operator
  values. `text.lisp` handles Unicode segmentation and case mapping.
  `regex.lisp` parses the portable pattern language and searches with
  an explicit backtracking stack.

The build compiles and evaluates the distributed `stdlib/standard.santa`
and saves the initialized environment. The normal image specializes
`size`, `uncons`, `assoc`, `includes?` and `into` on selected inputs.
These specializations retain the original functions and their arities.
`stdlib/arguments.txt` supplies diagnostic wording only.

When `SANTA_CONFORMANCE_LIBRARY` is set, Comet reads that file and
bootstraps a fresh standard environment without specializations. For
identical source, it reuses the precompiled Santa code. For different
source, it compiles the supplied definitions. Failure to read the
requested file terminates the invocation. The override test in
`test.py` supplies a changed `size` definition.

## Verification

```sh
root=${SANTA_ROOT:-../..}
python3 "$root/conformance/run.py" --timeout 60 --profile core --core-api --library-mode source -- ./santa-core
python3 "$root/conformance/run.py" --timeout 60 --profile core --core-api --library-mode optimized -- ./santa-core
python3 "$root/conformance/run.py" --timeout 60 --profile cli -- ./santa
```

Allow extra time for compilation on a busy host. The commands above
set a 60-second timeout per case. To inspect the presentation of text
cases, use the report's `additional_review` IDs with the fixtures from
`--dump`. Check help and version, labelled part results, pass, skip and
failure summaries, console order, source highlights and stack frames.
The automated harness validates the structured data and exact required
diagnostics separately.

The optional authenticated transport probes require the isolated
test arrangement described by the kit. Build a separate image and
run in an environment denying public egress.

```sh
make santa-transport
python3 "$root/conformance/run.py" --mock-aoc --match '^transport[.]' -- ./santa-transport
```

The test image routes requests for the Advent of Code origin to the
harness's IPv4 loopback endpoint and rejects other network targets.
Only this separate image reads `SANTA_CONFORMANCE_AOC_ORIGIN`.

## Limits and access

* The saved runtime reserves a 1 GiB dynamic space and a 192 MiB
  control stack. Comet reports Resource beyond 2,048 nested user calls
  and for a repetition result over 67,108,864 elements or scalars.
  Ordinary tail calls do not count towards the call depth. Extremely
  large inputs can still exhaust host memory, the compiler or other
  SBCL limits before a structured diagnostic can be emitted.
* Hashing a List key visits its elements, and entries with identical
  hashes use structural comparisons. A live slice can keep its backing
  vector alive. Pathological regex backtracking can be expensive.
* The CLI has the invoking user's filesystem access. Use a sandbox
  for untrusted programs. Local reads and imports use the entry
  directory. Imports are resolved lexically relative to their own
  source file. Inline code and stdin have no import resolver.
* HTTP(S) reads use curl with its normal TLS verification, disabled
  curl startup files, HTTP(S)-only URLs, up to five redirects and a
  15-second deadline per request. A puzzle session cookie is supplied
  on curl's standard input only to the canonical HTTPS puzzle origin.
  The token must contain printable non-space ASCII excluding semicolon.
  Authenticated requests never follow redirects. Cache writes link a
  temporary file into place after a successful write. The link operation
  preserves any existing cache entry. Missing curl or a transport failure yields nil.

## Unicode data

`unicode.dat` is generated from Unicode 15.1.0 UCD.zip. See
`UNICODE-LICENSE.txt` for the Unicode copyright and license.
To reproduce it, obtain the release archive from
<https://www.unicode.org/Public/zipped/15.1.0/UCD.zip> and run
`python3 unicode.py /path/to/UCD.zip`. The generator verifies the
archive checksum before extracting the required properties.
