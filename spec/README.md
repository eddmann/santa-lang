# Implementing santa-lang 2.0

The [standalone specification](../docs/lang.txt) is the source of truth for this draft. It is Markdown in a UTF-8 text file. It includes the grammar, semantics, standard library, runner, CLI, error model and Embedded profile. [1.0](1.0/lang.txt) is a frozen copy for migration. The older tutorials and existing executables describe released behaviour.

## Suggested implementation order

1. Implement the lexer and [grammar](grammar.ebnf), including the resolution rules in §§2–3. Start with `syntax.` and `reject.` tests.
2. Implement values, typed equality, display, errors and operators (§§4–5, 13). Test `num.`, `bool.`, `dict.` and `operator.`. Keep Integer and Decimal distinct in your host representation.
3. Add bindings, closures, patterns, transfers and partial application (§§6–7). Test `scope.`, `match.` and `fn.`. Model captured variables as locations before optimizing.
4. Implement the cursor and finite-bound rules (§8) before the standard library (§9). Test `idx.`, `range.`, `lazy.` and `bounds.`. Every standard function has a `library.NAME` success and an `invalid.NAME` rejection.
5. Connect the [suite](../conformance/README.md) through an adapter or CLI. Run Core, then add Runner and CLI (§§10–11) as needed. Use the separate Embedded claim for §12.
6. Check the [decision record](decisions.md) when porting a 1.x engine. The 76 disputed IDs remain stable. Each entry points to the operative section. For example, `--decision 2` selects both mixed division probes.

To revise the draft, change `docs/lang.txt` first. Keep the exact EBNF copy in sync. Update fixtures in the same change. Run `make check-spec`. The website includes the same source directly. The archive has no normative dependency on the website, an existing evaluator or an earlier audit.

## Review before ratification

The 43 decisions are settled. The following additional choices give implementers concrete answers where those decisions and the 1.0 reference left gaps. They are requirements **of this draft** and have yet to receive separate language-author approval.

| Area | Draft choice and consequence |
| --- | --- |
| Source and grammar (§§2–3) | Unicode 15.1, strict token separators, leading BOM handling, scalar columns, delimiter and brace disambiguation. A semicolon can force a one-item block. |
| Numbers (§§4–5) | Finite binary64, collapsed signed zero, exact cross-tag ordering, fixed-point shortest display and a decimal point on every Decimal. Modulo remains Integer-only. Reject invalid shift counts. Open range terms wrap. |
| Identity and traversal (§§4, 8) | Lazy values and functions compare by identity. Unordered traversal is stable per value. Pull order in zip is left to right. A negative position on a finite lazy input uses one traversal. |
| Binding and functions (§§6–7) | Named recursion includes direct memo wrappers. Missing nested Lists fail binding. Callback arguments use the longest accepted prefix. Break propagates dynamically to designated traversals. |
| Library (§9) | Core memo entries persist. Sort defines comparison order and stability. Negative counts fail. Empty cycle is exhausted. Single-argument union and intersection take a List of collections. Empty literal replacement uses unit boundaries. |
| Regular expressions (§9.10) | A portable subset defines classes, alternatives, captures, repeated groups and zero-length progress. Unsupported constructs fail explicitly. |
| Hosts (§§10–13) | Setup and input precede part snapshots. Test records contain only asserted parts. JSON errors add stable codes. Embedded cache capacity and deterministic eviction are documented per build. |

## Distribution

With Python 3.10+ run `make check-spec` without installing packages. For optional publishing, install `markdown-it-py` and `playwright` and install Chromium with `python -m playwright install chromium` or supply an installed executable through `CHROMIUM`. Then run `make spec`. The generated directory `spec/dist/` contains standalone text, Markdown, HTML, PDF and a portable ZIP with the suite. The HTML and PDF include an informative reference of executable examples derived from the fixtures.

The specification uses operational rules and abstract algorithms. No machine-checked semantics or proof of coverage is claimed.
