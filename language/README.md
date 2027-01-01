# Implementing santa-lang 2.0

The [standalone specification](../language/specification.md) is the source of truth for santa-lang 2.0 (conformance suite `2.0.0`). It is Markdown in a UTF-8 text file. It includes the grammar, semantics, standard library, runner, CLI and error model.

## Source conventions

[Writing Santa](writing.md) explains the six idioms for authors through complete puzzle solutions and scripts. [Formatting Santa](formatting.md) specifies the fourteen mechanical decisions, safety checks and command interface for Tinsel. Both documents are included in the implementer ZIP. Formatting is independent of the Core, Runner and CLI profiles.

## Suggested implementation order

1. Implement the lexer and [grammar](grammar.ebnf), including the resolution rules in §§2–3. Start with `syntax.` and `reject.` tests.
2. Implement values, typed equality, display, errors and operators (§§4–5, 12). Test `num.`, `bool.`, `dict.` and `operator.`. Keep arbitrary-precision Integer and finite binary64 Decimal distinct, including during mixed comparisons.
3. Add bindings, closures, patterns, transfers and partial application (§§6–7). Test `scope.`, `match.`, `fn.` and `calls.`. Reserve locations for later functions in the same body. Initialize them in execution order. Test both early access and captured bindings after shadowing. Exercise exact tag patterns with `tags.` and bracket patterns with `positions.`.
4. Implement the cursor and demand rules (§8) before the standard library (§9). Test `predicates.`, `idx.`, `range.`, `lazy.`, `bounds.`, `sequence.`, `lengths.` and `demand.`. Independent traversals replay. Within one match, share observations across failed arms. Every standard function has a `library.NAME` success and an `invalid.NAME` rejection.
5. Link literal `import` expressions before evaluation (§3.3). Test `imports.` and `modules.` with a fresh cache per execution and snapshots for Runner branches. Connect the [suite](../conformance/README.md) through an adapter or CLI. Run Core, then add Runner and CLI (§§10–11) as needed.
6. Read [Why Santa works this way](decisions.md) for the reasons behind the rules. Each topic cites conformance cases that tell the plausible readings apart.

To revise the specification, change `language/specification.md` first. Keep the exact EBNF copy in sync. Update fixtures in the same change. Run `make check-spec`. The website includes the same source directly. The archive has no normative dependency on the website, an existing evaluator or an earlier audit.

## Portability checks

Three consequences matter particularly when porting to a host language.

* Reject lookaround and backreferences even when the host accepts them. A zero-length regex match advances by one Unicode scalar.
* End-dependent operations can run indefinitely. A lazy prefix limits outputs. A nonproductive upstream step can still run forever. Enforce execution budgets at the host boundary.
* Stable sorting preserves the specified comparison order when callbacks have observable effects. See §9.6 for the pairwise merge algorithm.

## Reference library and profiles

The [bootstrap guide](../stdlib/README.md) describes how to load the 72 [Santa definitions](../stdlib/standard.santa) and 11 public services. The [signature table](../stdlib/catalog.json) is generated from §9 with `python3 conformance/catalog.py`. It describes the accepted tags and variadic shapes. The shared library is ordinary source with no loader-only helpers. A native implementation must exhibit the same observable behaviour.

Core includes the entire library. A language or runtime test group can guide development, but a group alone cannot certify Core. The design principles are informative. The source of truth for every behaviour remains the numbered specification.

## Performance

Use the [performance regression suite](../benchmarks/README.md) to measure scaling and compare release builds. Its results are informative and do not change the conformance profiles.

## Distribution

With Python 3.10+ run `make check-spec` without installing packages. For optional publishing, install `markdown-it-py` and `playwright` and install Chromium with `python -m playwright install chromium` or supply an installed executable through `CHROMIUM`. Then run `make spec`. The generated directory `language/dist/` contains standalone text, Markdown, HTML, PDF and a portable ZIP with the suite. The HTML and PDF include a linked function index, examples derived from fixtures and the complete Santa source listing.

The specification uses operational rules and abstract algorithms. No machine-checked semantics or proof of coverage is claimed.

## Changing a rule

Start with a small program and identify the observable difference in its
result, demand, effects or error. Update the numbered specification and
its matching grammar, then add a fixture with a stable ID. Keep the
[design rationale](decisions.md) and examples in sync.

Change the library once in [standard.santa](../stdlib/standard.santa).
Regenerate signatures with `python3 conformance/catalog.py` after changes
to the headings. Run `make check-spec`. In the full repository, review the
library digest guard in Prancer's `santa_compile.erl` and run
`make compare-core IMPL=all`. Check results and errors with source
definitions as well as optimised calls before updating the site.
