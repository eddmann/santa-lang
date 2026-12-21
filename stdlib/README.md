# santa-lang 2.0 RC1 reference standard library

[Section 9](../docs/lang.txt) defines all 73 public functions. [standard.santa](standard.santa) contains 64 Santa definitions. The nine services below complete the library. The source is a reference implementation for an engine bootstrap environment. Its private bindings are deliberately absent from ordinary programs.

## Loader

1. Read [catalog.json](catalog.json). Each entry specifies the parameter names and required tags, optional variadic tail, ordinary result and implementation. Each item in a variadic tail is checked separately. The tag aliases come from §9. For single-argument overloads of min, max, union and intersection, the body checks the narrower shape.
2. Build a private frame containing the eleven operators, the runtime operations below and the nine services. Evaluate standard.santa in order. Its helper declarations use ordinary lexical binding. At each top-level declaration listed in the catalog, give the function the public signature checks **before** binding the resulting function in the private frame. Recursive self references retain their normal meaning. The guard preserves the argument shape. Check types from left to right once saturated. Holes delay invocation. Domain and finite-input checks in the body follow validation.
3. Install only catalog names in the immutable public standard environment. Reuse each function identity. Public lookup of an unavailable Embedded service fails with Unsupported. Capturing the private frame must not look up an excluded binding early. A user may declare a name such as rtOpen, with no effect on this frame.
4. Attribute errors in library machinery to the calling program. Preserve locations and dynamic transfers from user code. A library frame never absorbs a Break except through the explicit handler. User callbacks see their ordinary lexical scope. Preserve the user-visible behaviour when optimizing. Private counters, pull closures and the helper calls implementing a traversal never become public results.
5. Run the same conformance suite in reference and optimized modes. Report the revision and mode separately. Native replacements must preserve order, arity, validation, callback counts, pulls, identity, profile substitutions and transfers, even when a faster algorithm produces the same final value.

A bootstrap loader can compile and link these definitions ahead of time. This requires no public imports, new syntax or source concatenation with the user's program.

## Public services

- `int` uses checked conversion (§9.1). Invalid numeric text yields nil. `type` exposes the §4 tag without enumeration.
- `memoize` preserves the wrapped shape and manages the §9.1 cache. The recursive binding rule refers to this standard identity. Embedded follows §12.
- `split` uses literal scalar search or profile units for an empty delimiter. `upper` and `lower` implement Unicode 15.1 default full mappings.
- `md5` delegates to a digest library using the §9.9 encoding and spelling.
- `regex_match` and `regex_match_all` share the §9.10 pattern compiler and search semantics. Both names are excluded on Embedded. Its `ints` implementation walks scalar units.

## Private runtime interface

Only the behaviour is required. The following spellings let an implementer run the shared source unchanged. The names have the fixed arities shown. Internal bounds use exact mathematical counts. A host may use integers for small bounds and private handles for large ones, with zero represented by 0 and unknown by nil. This representation cannot appear in a user's collection, result, or callback arguments.

### Execution and storage

- `rtEmbedded` is a Boolean profile constant.
- `rtRequire(ok, code)` returns nil on true or terminates with the specified language error on false.
- `rtCall(f, args, extra)` invokes §7.3 using primary List args and optional metadata extra. The latter is [] or a singleton, even for a nil key.
- `rtBreak(body, handler)` invokes body() once under a fresh Break handler. Return its normal result. On Break remove this handler and invoke handler(payload). Propagate errors. Do not intercept ordinary returns from the user's own function.
- `rtHas(xs, k)` tests Set membership or Dictionary key presence with Hash validation.
- `rtLength(xs)` counts stored List elements or String units. It never traverses a lazy sequence. `rtRangeParts(xs)` returns [start, end or nil, inclusive] for syntax ranges. All syntax ranges have a unit step.
- `rtCounter()` returns [increment, read], two nullary functions sharing a fresh exact count initially zero. Increment returns nil. Read checks representability and raises Numeric on overflow. A count overflow is detected when returning it, after all required callbacks.

### Traversal

- `rtOpen(xs)` returns a fresh nullary pull function. It returns nil on End or a List [value] with the optional index or key appended as a second item, following §8. It stays exhausted after End.
- `rtLazy(bound, factory)` returns a fresh LazySequence. On each opening call factory() once to obtain an independent pull function with the protocol above. Call it only on demand, latch End, and expose only the first field of an item as the yielded value. Private metadata never passes through the lazy boundary. A bound describes finiteness. It does not by itself suppress an upstream pull, for example the first demand through skip.
- `rtCapped(bound, factory)` follows rtLazy and additionally ends before calling the pull function once it has emitted bound items. For bound zero the factory need never run. This implements the explicit stopping rules of by, zip, combinations and range. Unknown imposes no cap.
- `rtBound(xs)` returns the §8.1 upper bound without pulling. `rtMinBound(sources)` takes the smallest known bound or nil if there is none.
- `rtDropBound(b, n)` returns max(0, b − n). `rtStrideBound(b, n)` returns ceil(b / n). Both propagate an unknown b.
- `rtChoose(m, n)` returns the exact binomial coefficient or zero for n > m. `rtDistance(a, b, step)` returns floor(abs(b − a) / abs(step)) + 1 after direction validation. Use exact intermediates even across both signed limits.

## Implementation notes

Each pull communicates End independently of the value nil. In particular, unfold emits a nil from [nil, nextState]. Applying by to an effectful stream consumes the skipped items only when a later output is requested. A known bound on zip makes a whole-input operation possible without causing a pull during construction.

The reference favours small definitions and observable order. Builders, direct access to persistent storage, compact cursors, elimination of temporary instruction frames and native bit operations are reasonable optimizations. A drop-in engine should avoid quadratic copying for large inputs. The language contract takes priority over a defect in the reference source.
