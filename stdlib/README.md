# santa-lang 2.0 standard library

[Section 9](../language/specification.md) specifies all 83 named functions. [standard.santa](standard.santa) defines 72 in the language itself. Its only dependencies are ordinary evaluator facilities, the eleven operator values and 11 public functions. Every top-level name in the file is public.

[Read the design review of all 83 functions](design.md) for the reasoning behind validation, traversal and composition.

## Bootstrap

1. Implement §§2–8 of the language, including tag patterns, dictionary and sequence binding, ordinary partial application, lexical captures and proper tail calls. Implement subscript lookup directly by §§5 and 8.2. The Santa function `get` uses this syntax.
2. Install the operators and the services below as immutable values. Use the arities and errors of §9. A service receives only its ordinary supplied arguments. Partial application precedes all parameter validation.
3. Evaluate the complete UTF-8 source in one standard environment, in declaration order. Keep its lexical locations alive. The file includes computed bindings such as `let list = into([])`, compositions and local recursive closures. One evaluation establishes the standard function identities. A compiler can perform this step ahead of time.
4. Evaluate each program in a fresh child frame. Shadowing a service or a Santa definition cannot retarget an earlier capture. Use the snapshot rules in §10 for puzzle execution.
5. Run the same [suite](../conformance/README.md) against this library and any native replacements. Validate the errors, demand and callback effects as well as the results. Report revision, profile and implementation mode.

[catalog.json](catalog.json) is a generated index of headings in §9. The `parameters` array gives the required positions. A `rest` object describes extra arguments. A Rest parameter permits any number of extra arguments. Single-argument collection overloads and dependent checks are specified in prose. The catalog supplies documentation and tooling data. Evaluating standard.santa requires no automatic signature checks or privileged helpers. [arguments.txt](arguments.txt) holds the accepted argument types alone, one function per line, for the messages in §11.5.

A single concrete parameter tag in an ordinary library lambda is checked
by Santa's normal binding rules. For example, `Function(f)` rejects an
invalid callback with `Type` when the call is complete. Category names such
as `Sequence` describe a set of tags and use ordinary Santa predicates.

Every entry reports total `arity.min` and `arity.max` (null means unlimited). For example, unfold accepts exactly two positions, including holes. The optional `break_handler` records its dynamic scope and result. A caught payload may change the result type of an eager scan or union. Deferred scan leaves the handler to the consumer. Each discards its caught payload.

Min and max compare on each pull using uncons. They install no handler. A comparison error stops the producer before another item is requested. Sum validates each item as it arrives and delays arithmetic until the numeric mode is known. Preserve those schedules when optimizing.

## Public services

| Services | Engine responsibility |
| --- | --- |
| `int` | Convert scalar values under §§4 and 9.1. Support arbitrary-precision Integer and finite binary64 Decimal. |
| `memoize` | Preserve the callable's shape, cache completed values by typed argument equality, and respect §6.1 recursion and §10 snapshots. |
| `unfold` | Construct a replayable sequence from a seed and step. |
| `breakable`, `require` | Delimit dynamic Break transfers and issue terminal validation errors. See §9.4 for permitted error codes. |
| `split`, `upper`, `lower` | Literal search, grapheme segmentation and locale-independent full case mappings from Unicode 15.1.0. |
| `regex_match`, `regex_match_all` | Compile the portable §9.10 subset. Preserve missing capture slots, scalar progression and specified search order. |
| `md5` | Return the §9.9 digest spelling for UTF-8 puzzle data. |

The Santa definition of `uncons` copies the rest of a Set or Dictionary on every
step. An engine should replace it with a direct step early, because the rest of
the library reads sequences through it.

## Which values can I use?

All six predicates examine the outer tag without pulling an item. `number?`
accepts Integer and Decimal. The other five classify iterable values.

| Value | `collection?` | `positional?` | `sequence?` | `iterable?` | `lazy?` |
| --- | --- | --- | --- | --- | --- |
| List | yes | yes | yes | yes | no |
| Set, String | yes | no | yes | yes | no |
| Dictionary | yes | no | no | yes | no |
| Range, LazySequence | no | yes | yes | yes | yes |

Use `collection?` for an `into` destination, `positional?` for a direct
`[head, ..tail]` binding and `sequence?` for a `take` source. Use `seq`
to enumerate a dictionary as entries, a set in insertion order or a string
as graphemes.

## Building more Santa

```santa
let product = fold(1, *)
let frequencies = fold(#{}, |counts, key| {
  update(key, |old| (old ?? 0) + 1, counts)
})
let indexed = zip(0.., _)
let first_ten = limit(10)
```

These are examples a user can write. The first two wait for a collection. The last definition produces a lazy prefix of at most ten items. A dictionary can be enumerated as entries with seq or transformed by value with map. Use `includes?(d,k)` to distinguish absence from a key containing nil.

## Observations to preserve

- An exhausted uncons returns nil. A yielded nil gives `[nil, tail]`. Transform skips nil and emits nil from `[nil]`. An unfold step emits nil from `[nil, next]`.
- A zero limit performs no step. A lazy suffix pattern uses the actual end. For `zip`, preserve effects from incomplete rows. Skipped items still perform their callbacks.
- Whole traversals run to End and may never terminate. For example `list(unfold(0, |i| if i < 3 { [i,i+1] }))` returns `[0, 1, 2]`. To flatten an infinite inner group lazily, select a lazy outer input first, as in `seq([3]) |> flat_map(repeat) |> take(3)`.
- `size` on a concrete List may use its stored length. A LazySequence must account for every callback each time it is traversed, even if an implementation could predict the count.
- Operators and callbacks obey ordinary application. In particular, a two-argument mapper receiving one argument produces a partial. Pass indexes explicitly with zip or keys with seq.
- Keep the original error and transfer when a user callback fails. Attribute library machinery failures to the responsible program call. Optimizations such as direct range arithmetic, transient collection builders and native bit operations must preserve the public behaviour.
