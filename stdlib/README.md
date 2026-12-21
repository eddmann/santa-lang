# santa-lang 2.0 RC1 standard library

[Section 9](../docs/lang.txt) specifies all 79 named functions. [standard.santa](standard.santa) defines 65 in the language itself. Its only dependencies are ordinary evaluator facilities, the eleven operator values and 14 public functions. Every top-level name in the file is public.

## Bootstrap

1. Implement §§2–8 of the language, including tag patterns, dictionary and sequence binding, ordinary partial application, lexical captures and proper tail calls. Implement subscript lookup directly by §§5 and 8.2. The Santa function `get` uses this syntax.
2. Install the operators and the services below as immutable values. Use the arities and errors of §9. A service receives only its ordinary supplied arguments. Partial application precedes all parameter validation.
3. Evaluate the complete UTF-8 source in one standard environment, in declaration order. Keep its lexical locations alive. The file includes computed bindings such as `let list = into([])`, compositions and local recursive closures. One evaluation establishes the standard function identities. A compiler can perform this step ahead of time.
4. Evaluate each program in a fresh child frame. Shadowing a service or a Santa definition cannot retarget an earlier capture. Use the snapshot rules in §10 for puzzle execution.
5. Run the same [suite](../conformance/README.md) against this library and any native replacements. Validate the errors, demand and callback effects as well as the results. Report revision, profile and implementation mode.

[catalog.json](catalog.json) is a generated index of headings in §9. The `parameters` array gives the required positions. A `rest` object describes extra arguments. Only unfold has a finite maximum for its extra arguments. Single-argument collection overloads and dependent checks are specified in prose. The catalog supplies documentation and tooling data. Evaluating standard.santa requires no automatic signature checks or privileged helpers.

Every entry reports total `arity.min` and `arity.max` (null means unlimited). For example, unfold accepts two or three positions, including holes. The optional `break_handler` records its dynamic scope and result. A caught payload may change the result type of an eager scan or union. Deferred scan leaves the handler to the consumer. Each discards its caught payload.

Min and max check the ceiling, then compare on each pull using uncons. They install no handler. A comparison error stops the producer before another item is requested. Sum validates each item as it arrives and delays arithmetic until the numeric mode is known. Preserve those schedules when optimizing.

## Public services

| Services | Engine responsibility |
| --- | --- |
| `type`, `int` | Inspect exact tags and convert scalar values under §§4 and 9.1. Support arbitrary-precision Integer and finite binary64 Decimal. |
| `memoize` | Preserve the callable's shape, cache completed values by typed argument equality, and respect §6.1 recursion and §10 snapshots. |
| `bound`, `uncons`, `unfold` | Inspect the public ceiling, request one item and continuation, or construct a replayable sequence with an optional enforced cap. |
| `breakable`, `require` | Delimit dynamic Break transfers and issue terminal validation errors. See §9.4 for permitted error codes. |
| `split`, `upper`, `lower` | Literal search, grapheme segmentation and locale-independent full case mappings from Unicode 15.1.0. |
| `regex_match`, `regex_match_all` | Compile the portable §9.10 subset. Preserve missing capture slots, scalar progression and specified search order. |
| `md5` | Return the §9.9 digest spelling for UTF-8 puzzle data. |

## Building more Santa

```santa
let product = fold(1, *)
let frequencies = fold(#{}, |counts, key| {
  update(key, |old| (old ?? 0) + 1, counts)
})
let indexed = zip(0.., _)
let limit = |n, xs| unfold(xs, uncons, n)
```

These are examples a user can write. The first two wait for a collection. The last definition caps demand without materializing a List. A dictionary can be enumerated as entries with seq or transformed by value with map. Use `includes?(d,k)` to distinguish absence from a key containing nil.

## Observations to preserve

- An exhausted uncons returns nil. A yielded nil gives `[nil, tail]`. Transform skips nil and emits nil from `[nil]`. An unfold step emits nil from `[nil, next]`.
- A finite ceiling is an upper limit. Avoid allocating an array of that size just to store a short prefix. A zero cap performs no step. A lazy suffix pattern uses the actual end.
- Operators and callbacks obey ordinary application. In particular, a two-argument mapper receiving one argument produces a partial. Pass indexes explicitly with zip or keys with seq.
- Keep the original error and transfer when a user callback fails. Attribute library machinery failures to the responsible program call. Optimizations such as direct range arithmetic, transient collection builders and native bit operations must preserve the public behaviour.
