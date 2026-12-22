# Implementing santa-lang 2.0

The [standalone specification](../docs/lang.txt) is the source of truth for release candidate 1 (`rc1-revised.6`). It is Markdown in a UTF-8 text file. It includes the grammar, semantics, standard library, runner, CLI and error model. The [1.0 specification](https://github.com/eddmann/santa-lang/blob/ab1fe9a29120fc726a64ed8473fd828008052a01/spec/1.0/lang.txt) is archived for migration. The older tutorials and existing executables describe released behaviour.

## Changes since revised.5

Read the [sequence decision](decisions.md#sequence-model) and §§7–9 before updating an implementation. Remove the bound service, the third unfold argument and the Unbounded error. Change `unfold(seed, step, n)` to `limit(n, unfold(seed, step))` for an integer n. If n was nil, omit the argument. If argument expressions have effects, bind seed, step and n in their original order before using this rewrite. `size` asks for an actual count and can execute callbacks. It cannot replace a non-consuming query for an estimate.

Use the new `demand.` examples to check effects during zip, skip, by, nested flat_map and suffix matching. Retain direct access to stored List lengths when optimizing size. Repeatedly recounting a growing List can turn a linear number of size requests into quadratic work.

## Changes since revised.4

Read the [nine decisions](decisions.md#implementation-review) for the migration rules and executable examples. Update the parser and resolver, callable shapes, collection rules, aggregation and snapshot semantics together. Rebuild the standard environment from the new library and catalog. In particular, a later error in a producer can no longer mask an earlier failed comparison in min or max.

For host implementations, §§10–12 specify the order of tests, invocation syntax, file and credential handling, text output, JSONL transitions and source locations. The [coverage map](../conformance/host-coverage.md) separates automated checks from presentation and host review.

## Suggested implementation order

1. Implement the lexer and [grammar](grammar.ebnf), including the resolution rules in §§2–3. Start with `syntax.` and `reject.` tests.
2. Implement values, typed equality, display, errors and operators (§§4–5, 12). Test `num.`, `bool.`, `dict.` and `operator.`. Keep arbitrary-precision Integer and finite binary64 Decimal distinct, including during mixed comparisons.
3. Add bindings, closures, patterns, transfers and partial application (§§6–7). Test `scope.`, `match.`, `fn.` and `calls.`. Reserve locations for later functions in the same body. Initialize them in execution order. Test both early access and captured bindings after shadowing. Exercise exact tag patterns with `tags.` and bracket patterns with `positions.`.
4. Implement the cursor and demand rules (§8) before the standard library (§9). Test `idx.`, `range.`, `lazy.`, `bounds.`, `sequence.`, `lengths.` and `demand.`. Independent traversals replay. Within one match, share observations across failed arms. Every standard function has a `library.NAME` success and an `invalid.NAME` rejection.
5. Connect the [suite](../conformance/README.md) through an adapter or CLI. Run Core, then add Runner and CLI (§§10–11) as needed.
6. Check the [decision record](decisions.md) when porting a 1.x engine. The 76 disputed IDs remain stable. Each entry points to the operative section. For example, `--decision 2` selects both mixed division probes.

To revise the specification, change `docs/lang.txt` first. Keep the exact EBNF copy in sync. Update fixtures in the same change. Run `make check-spec`. The website includes the same source directly. The archive has no normative dependency on the website, an existing evaluator or an earlier audit.

## Release candidate 1

See the [revised decisions](decisions.md#revised-rc1-design-record) for migration from the previous candidate. The historical decision and probe identifiers are preserved. RC1 identifies the specification and suite revision. Implementation conformance is assessed separately for each reindeer.

Three consequences matter particularly when porting to a host language.

* Reject lookaround and backreferences even when the host accepts them. A zero-length regex match advances by one Unicode scalar.
* End-dependent operations can run indefinitely. A lazy prefix limits outputs. A nonproductive upstream step can still run forever. Enforce execution budgets at the host boundary.
* Stable sorting preserves the specified comparison order when callbacks have observable effects. See §9.6 for the pairwise merge algorithm.

## Reference library and profiles

The [bootstrap guide](../stdlib/README.md) describes how to load the 67 [Santa definitions](../stdlib/standard.santa) and 13 public services. The [signature table](../stdlib/catalog.json) is generated from §9 with `python3 conformance/catalog.py`. It describes the accepted tags and variadic shapes. The shared library is ordinary source with no loader-only helpers. A native implementation must exhibit the same observable behaviour.

Core includes the entire library. A language or runtime test group can guide development, but a group alone cannot certify Core. The design principles are informative. The source of truth for every behaviour remains the numbered specification.

## Performance

Use the [performance regression suite](../performance/README.md) to measure scaling and compare release builds. Its results are informative and do not change the conformance profiles.

## Distribution

With Python 3.10+ run `make check-spec` without installing packages. For optional publishing, install `markdown-it-py` and `playwright` and install Chromium with `python -m playwright install chromium` or supply an installed executable through `CHROMIUM`. Then run `make spec`. The generated directory `spec/dist/` contains standalone text, Markdown, HTML, PDF and a portable ZIP with the suite. The HTML and PDF include a linked function index, examples derived from fixtures and the complete Santa source listing.

The specification uses operational rules and abstract algorithms. No machine-checked semantics or proof of coverage is claimed.
