# santa-lang 2.0 conformance suite

Run with Python 3.10+ from the repository root or the unpacked distribution. The harness and data have no runtime dependencies outside the Python standard library. No public network access or real credentials are needed. HTTP cases and harness self-tests use IPv4 loopback. See the [Runner and CLI coverage map](host-coverage.md) for the clause index, counts, test-only HTTPS adapter and implementation review.

```sh
python3 conformance/run.py --check
python3 -m unittest discover -s conformance
python3 conformance/run.py --profile cli --jobs 4 --report results.json -- ./santa
python3 conformance/run.py --profile core --match '^library\.' -- ./my-adapter
python3 conformance/run.py --decision 42 -- ./santa
```

Use `--dump` to export all selected cases including the generated Unicode cases. This lets other test harnesses consume the same fixtures. The command after `--` is an argument vector. Each case gets a new process and a temporary source file. File resolution cases use a separate working directory. Use absolute paths for adapter resources. Timeout defaults to ten seconds per case. Adjust `--timeout` for slow targets. The harness removes the inherited `SANTA_CLI_SESSION_TOKEN`. Individual probes can set it to an empty or synthetic value. Use a sandbox with memory limits when testing experimental implementations. The `bounds.` fixtures consume explicitly limited prefixes or construct lazy values. Never treat a timeout as a passing test of divergence. Use terminating producer errors to observe whether a consumer reaches a particular step. A useful initial filter is `--match '^(syntax|library|operator)\.'`.

## Profiles and transport

| Selection | Included cases |
| --- | --- |
| `core` | Scripts, library, errors and Unicode |
| `runner` | Core plus puzzle and fixture execution |
| `cli` (default) | Runner plus command options, files, console and JSON Lines |

Implementations without a native CLI can use a thin adapter. For Core the harness appends `-o json /absolute/path/case.santa`. Evaluate the file in a fresh environment. On success exit 0 and print a §11.3 script object, e.g. `{"type":"script","status":"complete","value":"3","duration_ms":0,"console":[]}`. For language errors exit 2 and return the actual error code, diagnostic, position and stack. A harness adapter can supply timing and serialize observations. It must preserve execution, types and errors. Runner adds `-t` and `-s`. CLI also exercises `-e`, stdin, version, invalid usage and JSONL.

`--check` checks fixture structure, IDs, grammar consistency, the example program, the function inventory and all agreed disputed IDs. It does not run an engine. A run exits 0 for all selected cases passing and 1 for observed failures, including crashes, timeouts and malformed replies. Empty selections fail. The report records the command and maps case IDs to null on automated success or diagnostic text on failure. Supply `--implementation-revision REV` and `--limits TEXT`. The report lists timeouts as `inconclusive`, unselected adapter-only IDs as `unavailable`, and successful text cases as `additional_review`. Record completed manual checks with repeatable `--reviewed TEXT`. A timeout makes the run unsuccessful. A filtered run cannot certify the full profile. An implementation that reports the expected rejection without a 2.0 error code fails as unclassified. The suite never infers an error type from localized prose.

## Bootstrapping and profile boundaries

The `imports.` and `modules.` groups cover file resolution, static rejection, demand, identity and Runner isolation. The optional `files` map supplies sibling and nested sources relative to `case.santa`. Its fixture paths are normalized names within the temporary directory. Imports in the source can use other spellings. The `expansion.` group covers expression boundaries and the ownership of returns after placeholder expansion.

The `tags.` fixtures cover required and conditional tag checks, structural mismatches, argument order and lazy producer errors. The `predicates.` fixtures cover the tag matrix, lazy demand, shadowing and library validation order. The default CLI run has 4,662 cases. Add 11 authenticated transport cases with the isolated adapter described in [host coverage](host-coverage.md). A separate group of three cases has `core_only: true`. Use `--profile core --core-api` only with an entry point that rejects sections before execution. This selects 4,894 cases. A full Runner or CLI must accept valid puzzle sections, so it never receives those three cases. There are 4,676 distinct IDs across all selections.

```sh
python3 conformance/run.py --profile core --core-api --match '^coreapi[.]' -- ./core-adapter
make compare-core SANTA=./core-adapter
```

### Comparing library execution

From the monorepo, run `make compare-core IMPL=all` or pick one engine with a selector such as `IMPL=dancer`. Each adapter runs the same 4,894 Core cases twice, including the three section rejections. Both modes must meet the same expectations for results, failures, callback effects and demand. Reports go to `build/compare-core/<engine>/core-source.json` and `core-optimized.json`.

- **Source.** The harness sets `SANTA_CONFORMANCE_LIBRARY` to the absolute path of [standard.santa](../stdlib/standard.santa). Start with the 13 public services and 11 operator values and run the definitions under the [bootstrap rules](../stdlib/README.md). Disable replacements for library functions even if the source equals the bundled bytes. Compiling ordinary Santa definitions ahead of time is fine. Fail if the requested file cannot be loaded.
- **Optimized.** The harness removes the override and the adapter uses the engine’s normal library, including eligible shortcuts. Both runs still use the engine’s normal implementation of syntax, values and operators.

With an external adapter, use `make compare-core SANTA=./core-adapter` as above. This writes both reports in the current directory and works from the standalone kit. If only one mode exists, run the harness directly with `--library-mode source` or `--library-mode optimized`. The report records the requested mode. Each engine needs its own regression check to verify which execution path it actually took.

The repository's engine-independent check recognizes the entire library and every fixture without an expected Syntax error against the EBNF. It uses a scanner for the distributed programs and checks for a complete parse. Disambiguation, static rejection rules and execution still need an engine.

## Focused checks

Use `--group language`, `--group runtime`, `--group library`, `--group runner` or `--group cli`. The selection intersects with the profile and any ID or decision filters. Groups organize examples by primary subject. Several historical files cover more than one subject. Use an unfiltered profile for a complete run.

The revised cases cover presence and fallback (`presence`), arbitrary-precision arithmetic (`numbers`), dictionary destructuring (`patterns`), function shape, forward references and mutual recursion (`calls`), insertion order (`order`), prefix demand and generation (`streams`), and profile text units (`strings`). Every public function has a `library.NAME` and `invalid.NAME` case. Run both the [reference](../stdlib/README.md) and optimized implementations against this same suite. `--check` also verifies the signature table, source definitions and the split between public services and ordinary definitions.

### Sequence and pattern coverage

`tags.` checks tag recognition, binding and errors. `sequence.` and `traversal.` cover conditional demand, shared observations, end-dependent operations, ordered dictionary entries, emitted nil and partial application. Two generated groups use independent finite examples in [sequences.py](sequences.py). The 840 `positions.` cases cross binding and matching with prefix and suffix widths, ascending and descending ranges, and streams built with two-argument unfold. The 608 `lengths.` cases compare observed lazy and materialized lengths with a finite Python oracle after filtering and a second operation. The `demand.` cases exercise the new API, nested traversal, replay, short-circuiting and discarded pulls. All are included in Core and in `--dump`.

```sh
python3 conformance/run.py --profile core --match '^(tags|sequence|positions|lengths|demand|traversal)\.' -- ./my-adapter
```

## Fixture contract

One JSON object per line in `core/GROUP.jsonl`, `stdlib/GROUP.jsonl`, `runner/GROUP.jsonl` or `cli/GROUP.jsonl`. IDs have the form `GROUP.name`. Preserve existing IDs even when a historical group such as `more` or `check` spans several clauses. Cases are independent and order-free.

* `id`, `source` and `expect` are mandatory. The optional `profile` is the minimum host level, default Core.
* `expect` selects one of `value` (Display String), `parts` (map from part names to Display Strings), `tests` (array), `error` (code), `version`, `help` or `usage` (true). `console` lists exact messages in order and defaults to empty. Display distinguishes `1`, `1.0` and `"1"`. Test insertion order via Display or traversal and structural equality via language equality.
* Each tests element has Boolean `slow` and each expected part as `[expectedDisplay, actualDisplay, passed]`. A slow record without parts is skipped. Counts, run success and process status follow from these assertions. This exercises the runner's own comparisons.
* `mode` selects file, inline, stdin or version. `format` selects text, json or jsonl. `flags` provides additional options. `files` supplies text or binary sibling fixtures. See [additional host fields](host-coverage.md#additional-fixture-fields) for exact argument vectors, traces and local servers. No real AoC input or token is used.
* `types.` cases come from the [catalog](../stdlib/catalog.json). Each passes one argument of a type that the parameter's heading leaves out and expects `Type`. The `contracts.` cases cover validation order, result kinds, demand and Break handling, one rule of §9 at a time.
* `unicode.0001` through `unicode.1187` are synthesized from the unmodified [Unicode 15.1 GraphemeBreakTest](https://www.unicode.org/Public/15.1.0/ucd/auxiliary/GraphemeBreakTest.txt) under the [Unicode license](unicode/LICENSE.txt). Each checks the full segmentation via empty-separator split. The puzzle fixtures exercise the public examples for Advent of Code 2022 [Day 1](https://adventofcode.com/2022/day/1) and [Day 10](https://adventofcode.com/2022/day/10).

The historical `rc.` IDs cover seven groups of language decisions, including the comparator call sequence, open ranges beyond machine limits and rejection of lookaround. Select them with `--match '^rc\.'`. The suite version for edition 2.0 is `2.0.0`. Select the 105 implementation review cases with `--match '^audit[.]'`. The [review record](../language/decisions.md#implementation-review) maps decisions P1–P9 to clauses and example IDs.

The [decision record](../language/decisions.md) is the index for `--decision 1` through `--decision 43`. The 317 historical probes retain their IDs. Script probes now observe the result directly. CLI cases exercise console output separately. The [specification](../language/specification.md) governs any disagreement.

## Limits of a pass

The suite checks representative executions and structured responses. It cannot prove all programs correct. Review resource behaviour and optimization soundness independently. Follow the [host review checklist](host-coverage.md#implementation-review) for deployment-specific behaviour and optional interfaces.

### Diagnostic fixtures

An error fixture can require an exact one-based `location`, ordered `frames`
and corresponding `sites` from the origin to the top level. A position in an
imported file has a third element, its path relative to the entry. The two
`allow_tail_elision` fixtures accept the specified two frames or a single
`<top-level>` frame at the same failing location. The flag never relaxes
the error code or the origin. Runner validation points at the nested
declaration or first unmatched expectation even when the test is skipped.
