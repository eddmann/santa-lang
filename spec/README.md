# Implementing santa-lang 2.0

The [standalone specification](../docs/lang.txt) is the source of truth for revised release candidate 1 (RC1). It is Markdown in a UTF-8 text file. It includes the grammar, semantics, standard library, runner, CLI and error model. The [1.0 specification](https://github.com/eddmann/santa-lang/blob/ab1fe9a29120fc726a64ed8473fd828008052a01/spec/1.0/lang.txt) is archived for migration. The older tutorials and existing executables describe released behaviour.

## Suggested implementation order

1. Implement the lexer and [grammar](grammar.ebnf), including the resolution rules in §§2–3. Start with `syntax.` and `reject.` tests.
2. Implement values, typed equality, display, errors and operators (§§4–5, 12). Test `num.`, `bool.`, `dict.` and `operator.`. Keep Integer and Decimal distinct in your host representation.
3. Add bindings, closures, patterns, transfers and partial application (§§6–7). Test `scope.`, `match.`, `fn.` and `calls.`. Reserve locations for later functions in the same body. Initialize them in execution order. Test both early access and captured bindings after shadowing.
4. Implement the cursor and finite-bound rules (§8) before the standard library (§9). Test `idx.`, `range.`, `lazy.` and `bounds.`. Every standard function has a `library.NAME` success and an `invalid.NAME` rejection.
5. Connect the [suite](../conformance/README.md) through an adapter or CLI. Run Core, then add Runner and CLI (§§10–11) as needed.
6. Check the [decision record](decisions.md) when porting a 1.x engine. The 76 disputed IDs remain stable. Each entry points to the operative section. For example, `--decision 2` selects both mixed division probes.

To revise the specification, change `docs/lang.txt` first. Keep the exact EBNF copy in sync. Update fixtures in the same change. Run `make check-spec`. The website includes the same source directly. The archive has no normative dependency on the website, an existing evaluator or an earlier audit.

## Release candidate 1

See the [revised decisions](decisions.md#revised-rc1-design-record) for migration from the previous candidate. The historical decision and probe identifiers are preserved. RC1 identifies the specification and suite revision. Implementation conformance is assessed separately for each reindeer.

Three consequences matter particularly when porting to a host language.

* Reject lookaround and backreferences even when the host accepts them. A zero-length regex match advances by one Unicode scalar.
* Enumerating an open range raises Numeric on demand past the maximum Integer. Open range membership and patterns test the same lower bound.
* Stable sorting preserves the specified comparison order when callbacks have observable effects. See §9.6 for the pairwise merge algorithm.

## Reference library and profiles

The [bootstrap guide](../stdlib/README.md) describes how to load the 64 [Santa definitions](../stdlib/standard.santa) and nine public services. The [signature table](../stdlib/catalog.json) is generated from §9 with `python3 conformance/catalog.py`. It also describes the variadic shapes and tag checks. A native implementation must exhibit the same observable behaviour.

Core includes the entire library. A language or runtime test group can guide development, but a group alone cannot certify Core. The design principles are informative. The source of truth for every behaviour remains the numbered specification.

## Distribution

With Python 3.10+ run `make check-spec` without installing packages. For optional publishing, install `markdown-it-py` and `playwright` and install Chromium with `python -m playwright install chromium` or supply an installed executable through `CHROMIUM`. Then run `make spec`. The generated directory `spec/dist/` contains standalone text, Markdown, HTML, PDF and a portable ZIP with the suite. The HTML and PDF include an informative reference of executable examples derived from the fixtures.

The specification uses operational rules and abstract algorithms. No machine-checked semantics or proof of coverage is claimed.
