# Reading the Santa 2.0 library

Start with [the source](standard.santa) and follow a value through a call. The
[contracts](../language/specification.md#9-standard-library) decide which
simplifications are safe. This review groups all 83 names by the job they do.
The first 11 are public services. The other 72 are written in Santa.

## The runtime boundary

| Services | Why they live here |
| --- | --- |
| `int` | Convert a scalar with the specified rounding and text rules. |
| `memoize` | A transparent wrapper needs the original callable's remaining argument slots, recursive binding and cache lifetime. |
| `unfold` | Supply the step that answers requests for one item at a time. It needs no predicted length. |
| `breakable`, `require` | Establish a dynamic exit or issue a terminal error attributed to the program call. Ordinary conditionals choose when. |
| `split`, `upper`, `lower` | These share the engine's Unicode data for graphemes and case mapping. |
| `regex_match`, `regex_match_all`, `md5` | Isolate the portable regex rules, capture positions and digest implementation. Puzzle-specific parsing stays in Santa. |

## Where each Santa definition earns its place

| Definitions | Design choice |
| --- | --- |
| `id`, `get` | Give pass-through and indexing ordinary function values. They plug straight into compositions. |
| `number?` | Recognise both numeric tags without parsing text or converting a Boolean. |
| `collection?`, `positional?`, `sequence?` | Distinguish destinations, destructuring subjects and non-dictionary inputs. No check starts a traversal. |
| `uncons` | Read one item with ordinary patterns and slices. Its remainder keeps the input's type, so the next step can treat it the same way. |
| `lazy?`, `iterable?`, `seq` | Separate the question of what can be visited from when to visit it. A lazy view can be built from `uncons` and `unfold`. |
| `push`, `into`, `list`, `set`, `dict` | Choose insertion semantics once, then specialise by supplying an empty destination. Validate even when there are no items. |
| `keys`, `values` | Dictionaries enumerate entries. Most callbacks want values. Keeping this distinction explicit preserves duplicate values and the order of keys. |
| `assoc`, `update` | Separate replacement from choosing the new value. Check a negative index before calling user code. A missing key passes nil. |
| `transform`, `map`, `filter`, `filter_map` | Match the callback result once. Skip nil and emit the single item in a List, even when that item is nil. Only the traversal decides the output shape. |
| `flat_map` | Track the outer and current inner sequence separately. An infinite first group may supply every requested item. |
| `fold`, `reduce`, `each`, `scan` | Keep the first pull of a reduction inside the break handler. An effect-only visit discards its result. A lazy scan offers the seed before requesting data. |
| `find_map`, `find`, `any?`, `all?`, `count` | The first four can stop early. Wrap a hit so a matching nil stops the search too. Counting visits the entire input without installing a fold's break handler. |
| `size`, `includes?`, `excludes?` | Use endpoints on ordinary ranges. A lazy producer may have effects on every pull. Dictionary membership tests key presence even for a stored nil. |
| `sum`, `min`, `max` | A late Decimal changes the initial zero for the whole sum. Extrema must compare before asking for another item. Those two schedules explain the different loops. |
| `limit`, `take`, `skip`, `by` | Separate lazily capping demand from collecting a prefix. Preserve string shape and perform effects on skipped elements when demanded. |
| `first`, `second`, `last`, `rest` | The first two use a bounded prefix and indexing. The end can require a complete traversal. A tail is a partial application. |
| `sort`, `reverse`, `rotate`, `chunk` | Stable merging fixes comparator order and keeps ties on the left. Reversal and rotation need the end. A lazy chunk needs only its next group. |
| `union`, `intersection` | Validate groups before traversing their items. Preserve first occurrence order. Keep validation local so no extra global name is required. |
| `zip`, `iterate`, `repeat`, `cycle` | Request columns left to right. Delay the next iteration until demand. Repetition just iterates identity. Cycling an empty collection ends immediately. |
| `combinations`, `range` | Advance a small state with each pull. The former advances positions even for duplicate values. The latter checks the direction once. |
| `abs`, `signum`, `vec_add` | Keep numeric checks visible. Validate vector lengths before pairing so a short input cannot silently truncate the answer. |
| `bit_and`, `bit_not`, `bit_or`, `bit_xor`, `bit_shift_left`, `bit_shift_right` | Floor division reaches zero or minus one. That gives signed operations a stopping condition without assuming a machine word size. |
| `lines`, `ints`, `replace`, `join` | Compose text services. Preserve interior blank lines, signs, empty separators and the distinction between a terminal newline and another record. |

## Choose a pattern or a predicate

`into` needs to reject an invalid target even when the input is empty.
`require(collection?(target), "Type")` checks the destination before
`uncons` touches the input. The loop still enumerates dictionary entries.
`fold` would visit their values and introduce a break handler.

When the next step needs a field, bind it once. The dictionary case below
receives concrete key-value pairs from `list`. The guard returns an
ordinary sequence unchanged, including a lazy stream.

```santa
let values = |xs| match xs {
  Dictionary(entries) { map(|[_, value]| value, list(entries)) }
  _ if sequence?(xs) { xs }
  _ { require(false, "Type") }
}
```

`push` uses an exact match on `List([k, v])` for a dictionary entry
supplied by the caller. A parameter binding would accept surplus elements
and fill missing positions with nil. Inside `sort` that flexibility is
useful. The final pair of runs may lack a right neighbour.

## Check the callback on a complete call

```santa
let map = |Function(f), xs| transform(|x| [f(x)], xs)
```

`map(42)` returns a partial. Completing that call with `[]` raises `Type`
before the first pull, even though no element would invoke the callback.
A closure, partial application, operator or composition satisfies the tag.
The callback's own parameters are checked only when it runs.

All 17 definitions taking a callback use `Function(f)`. A single concrete
tag belongs in the parameter. A shared predicate such as `sequence?`
expresses a reusable group. Both `join` and `chunk` use that predicate, so the library
needs no comparisons against tag names. A String contributes
one grapheme cluster per item to `join`. For `chunk`, a Set becomes a List in
first-insertion order before slicing. Lazy inputs still produce groups on
demand. Use `keys`, `values` or `seq` to choose a Dictionary traversal.

## Where to be careful

The reference sum buffers a traversal. Merging sorted runs builds intermediate
Lists. Both are opportunities for engine optimisations. Test the order of
effects and errors alongside the answer. In particular, replacing the extrema
loops with a convenient fold would change which scope catches a break.
Run `make compare-core IMPL=all` after changing a definition.
