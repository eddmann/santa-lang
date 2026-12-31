# Runner and CLI coverage

These fixtures target [santa-lang 2.0](../language/specification.md), conformance suite `2.0.0`. Use the [harness instructions](README.md) for prerequisites and report format.

| Profile | Added by this layer | Cumulative |
| --- | ---: | ---: |
| Core | 5,081 | 5,081 |
| Runner | 480 | 5,561 |
| CLI | 446 | 6,007 |
| CLI with an instrumented HTTPS transport | 11 | 6,018 |

A separate section-free adapter adds three `coreapi.` checks to Core only. The combined inventory is 6,021 cases.

For a focused run or to inspect the generated Santa programs, use the group selector. For a conformance claim run the complete relevant profile and record any limitations.

```sh
python3 conformance/run.py --group runner --dump > runner.jsonl
python3 conformance/run.py --group cli --dump > cli.jsonl
python3 conformance/run.py --group runner --report runner.json -- ./santa
python3 conformance/run.py --group cli --report cli.json -- ./santa
python3 conformance/run.py --profile cli --jobs 4 --report full.json -- ./santa
```

## Runner · §10

[runner_cases.py](runner_cases.py) generates 403 cases. The other 77 are written by hand. The 38 cases of `runner.` and `fixture.` include two complete puzzle examples, the 17 of `audit.` exercise scope, validation, effect order and identity across snapshots, the 4 of `modules.` import files, and the 18 of `messages.` show the wording and the order of `Section` errors. Runner adapters only need file input, JSON reporting and the test and slow switches. Console observations belong to CLI.

| Clause | Cases | Observable requirement |
| --- | --- | --- |
| 10.1 | `sections.` (74) | Each of 37 invalid programs starts with a dynamic failure. In both modes, reject the section structure first. Cover nesting, unknown names, attributes, duplicate sections, malformed or missing expectations and skipped tests. |
| 10.2–3 | `registration.` (240) | All 120 permutations of setup, input, both parts and a test in both modes. The real input gives 14 and 10. The test input gives 8 and 7. |
| 10.2 | `lifecycle.` (25) | Last ordinary value, empty scripts, deferred input, lexical lookup, input immutability, local scope, failure order and independent snapshots. Test aliases, input closures, identity, lazy captures, warmed memo tables and later cache fills. |
| 10.3 | `assertions.` (32) | Cross all eight legal pairs of absent, passing and failing expectations with both slow flags and both inclusion policies. An unasserted part raises if touched. Count failures once per test. |
| 10.3 | `isolation.` (23) | No setup for zero or skipped tests. Ignore real input. Reset setup between tests, retain fixture mutations, isolate helper names, export closures through input, and separate expectation and solution snapshots. Continue on mismatches and stop at the first error. |
| 10.3, 4.3–4 | `equality.` (9) | Compare values before formatting. Sets and dictionaries can pass with different display order. Fresh closures and lazy sequences can fail with identical displays. Include numeric tags, booleans, nil, lists and ranges. |
| 10.2–3, 11.2 | `protocol.*_solution`, `protocol.*_testEvents`, `host.inputonce` | CLI witnesses the exact execution order, number of evaluations, fixture setup, expectations, results and skipped work through external console effects. |

## CLI · §11

[cli_cases.py](cli_cases.py) adds 421 default cases to the 25 written by hand. [protocol.py](protocol.py) checks the observations from every run and [messages.py](messages.py) the wording of every structured error. [test_host.py](test_host.py) supplies independent examples and deliberately malformed replies to test the checker.

| Clause | Cases | Observable requirement |
| --- | --- | --- |
| 11.1 | `options.` (201) | File, stdin and inline source, empty programs, short and long spellings, permutations of test, slow, output and eval options, help and version. |
| 11.1 | `usage.` (28), `invocation.` (2) | Exercise dash-leading values and the end of options. Require exit 1, empty stdout and a stderr diagnostic for missing arguments, unsupported formats or switches, duplicate flags across aliases, incompatible modes and unreadable paths. |
| 7.2, 12 | `recursion.` (23) | Nest 1,024 calls of user functions directly and through library callbacks, lazy stages, patterns, spreads, compositions and memo tables. End runaway recursion with `Resource`. |
| 12 | `large.` (7) | Run long pasted Lists and tables, a match with 2,000 arms, 3,000 bindings, and thousands of items that share one grid. |
| 11.1–2 | `text.` in the CLI group (9) | Default and explicit text output, ordered newline-terminated events, script and labelled part values, passing, mixed and failing tests, and diagnostics. Check Display lines, whole numeric tokens, ordered test indices and summary counts. See the presentation review below. |
| 2, 11.1–2 | `files.` (32) | Distinguish source directory and working directory. Check missing, empty, malformed and Unicode data, exact CR/LF preservation, directory reads, wrong types and arity, BOM and invalid source bytes. Invalid data yields nil. Invalid source raises Syntax. |
| 11.2 | `cache.` (18), `files.*_cached`, `host.cache` | Valid boundaries and invalid years, days and suffixes with decoy files. Canonical unpadded cache names for padded days. Missing or empty credentials on a miss. |
| 11.2, 11.4 | `http.` (11) | Require an observed GET without a session credential. Exercise 200, 201, 204, malformed UTF-8, 404, 503, disconnects, relative redirects, the five-hop limit and two live stream checkpoints. |
| 11.2 | `transport.` (11, opt-in) | Check puzzle requests, path, session cookie, cache creation, reuse, failure to write, failed responses, corrupt cache handling, refusal of all authenticated redirects and ordinary HTTPS requests. |
| 11.1, 11.3–4, 12 | `protocol.` (90) | Run 45 scenarios in both JSON and JSONL. Check nested tag and structure locations, public library call sites, Display, nil, console order, test metadata, summaries, typed assertions, exit 0/2/3, error precedence, locations, stack order, static versus dynamic errors, pending templates, progress, preserved results and finality. |
| 11.5 | `messages.` in the CLI group (7) | Compare whole text diagnostics for a file, inline source, stdin, an imported file, a tab, the end of the program and a stack. |
| 10.2, 11.3–4 | `host.`, CLI cases under `runner.`, `more.missing`, `audit.partCache` | Cover scripts, solutions, version, usage, local input, console, tests, streams and the isolation of memo tables between parts. |

### Streaming observations

JSONL records must end in LF. The checker replays each patch against the current object. It checks pending nulls, one-based indices, slow flags, direct skips, child order, running and complete transitions, exact values and counts when published, and a single terminal state. The same result checks apply to batch and replayed success. Static errors and version use one object. An execution error must keep earlier results, counts and console output and identify the failing phase. A language error after a mismatch exits 2.

For `http.flush` the second part emits an event and calls `read`. For `http.testFlush` the first test is skipped and the second reaches the read. Before the local server sends its response, it inspects the bytes already flushed to stdout. The first child must be finished, the next active and the event present. This avoids a machine-dependent deadline. The ordinary timeout still applies.

### Local and authenticated reads

The [loopback server](loopback.py) binds an ephemeral IPv4 port on 127.0.0.1. The process receives a fresh synthetic session value for these requests. The checker looks for disclosure in process output and inappropriate forwarding. It never uses an account token. An implementation with documented network restrictions should report the affected IDs.

The eleven additional cases require a **test-only transport adapter**. Run in an environment denying public egress. Use this flag only with an adapter prepared for the following contract.

1. Let the implementation build its ordinary HTTPS request for `https://adventofcode.com`, including all authorization and cache decisions.
2. At the transport boundary, route only that exact origin to the HTTP endpoint in `SANTA_CONFORMANCE_AOC_ORIGIN`. Preserve method, path, query and headers. Reject unexpected external origins. Allow the loopback redirect destination. Keep the production CLI independent of this harness variable.
3. Let the implementation handle responses, redirects, UTF-8 decoding and caching. The server checks the path `/2020/day/3/input`. Authenticated reads must decline both same-origin and cross-origin redirects. Any second request fails, even without a cookie. A second port detects a cross-origin follow.
4. For `writeFailure` a directory occupies the cache filename. For `cached` a pre-existing file must prevent the request. For `corruptCache` leave the existing bytes unchanged and return nil without a request. For `reuse` a padded and unpadded read must share one fetch. The ordinary HTTPS URL targets the same host and must carry no session cookie.

```sh
python3 conformance/run.py --mock-aoc --match '^transport\.' --dump
python3 conformance/run.py --mock-aoc --match '^transport\.' --report transport.json -- ./test-adapter
```

### Additional fixture fields

* `argv` replaces the default argument list. Substitute the whole tokens `{source}`, `{file}`, `{missing}` and `{directory}`. Keep argument boundaries. For `{dashfile}` put the program in the isolated working directory as `-case.santa` and pass its relative name after `--`. `mode` controls stdin. `isolated` creates a separate working directory. Place sibling files there for inline and stdin, beside the source for file mode.
* A file body may be a UTF-8 string or an object with a `hex` string. `invalid_utf8` appends byte FF to the program. `empty_token` sets the session variable to the empty string.
* `http` selects a local response and replaces `@origin@` in the program with the server origin. `mock_aoc` selects an opt-in transport scenario.
* `message` is the exact text of a structured error. Without it the message must still follow the row of §11.5 for its code. `diagnostic` is the exact stderr of a text case.
* `location` is an exact one-based line and scalar column. `frames` lists required function names innermost first. `sites` supplies one exact line and scalar column per frame. `static` distinguishes literal Numeric errors from evaluation failures.
* `trace` gives the template and retained results for an interrupted solution or test. A null value marks unfinished work. `finished` counts completed or skipped children and `active` indicates a running child. `events` gives the expected phase for each console event, with zero for setup and positive one-based child positions thereafter.

### Implementation review

Record the executable revision, extensions, host restrictions and resource limits with the report. Some observations require a host-specific review.

* **Presentation.** Inspect `options.h`, `options.version_v_text`, `text.explicit` and `text.mixed`. Verify usable help, implementation name and version, part labels, individual outcomes and a summary with one pass, one skip and one failure. The harness checks structure and numbers. Review the meaning of localized labels and diagnostic quality by hand.
* **Access and timing.** Deny file access to the user running the implementation. A denied source gives a stderr diagnostic and exit 1. A denied `read` yields nil. Check TLS validation and origin restrictions in the production transport. Verify timestamps originate at CLI start and that transitions flush on the supported output devices. The automated checks observe ordering, types and two live checkpoints.
* **Optional REPL.** In one session submit `let mut present = 40`, then `present = present + 2`, then `present`. Expect 42. Submit `env() == nil`. Verify it prints the visible user binding and returns true for the comparison. A new session starts fresh. Santa 2.0 defines no portable command to start this session.
* **Extensions.** Check the documentation for any added handlers, tooling flags or host bindings. Repeat the standard cases in standard mode. Verify additional handlers cannot change the result of a standard program.
