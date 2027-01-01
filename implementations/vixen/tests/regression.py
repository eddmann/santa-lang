"""Host regression probes independent of the conformance fixture IDs."""
import json
import os
import resource
from pathlib import Path
import subprocess
import sys
import tempfile


binary = Path(sys.argv[1]).resolve()
env = os.environ.copy()
env.pop("SANTA_CONFORMANCE_LIBRARY", None)


def limit_space():
    # Leave enough space for the CLI and dynamic libraries while ensuring
    # that retained intermediate Lists cause the regression to fail.
    limit, hard = resource.getrlimit(resource.RLIMIT_AS)
    budget = 128 * 1024 * 1024
    if limit == resource.RLIM_INFINITY or limit > budget:
        resource.setrlimit(resource.RLIMIT_AS, (budget, hard))


def execute(source, *, status=0, library=None, args=(), bounded=False):
    process_env = env.copy()
    if library is not None:
        process_env["SANTA_CONFORMANCE_LIBRARY"] = str(library)
    result = subprocess.run(
        [binary, "-o", "json", *args, "-e", source],
        env=process_env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        timeout=45, text=True, preexec_fn=limit_space if bounded else None,
    )
    assert result.returncode == status, (result.stdout, result.stderr)
    return json.loads(result.stdout)


# Bundled shortcuts must be disabled for an explicit source library, even
# when a definition has the same name and calling convention.
probe = "[size([1,2]), uncons([10,20])]"
assert execute(probe)["value"] == "[2, [10, [20]]]"
with tempfile.TemporaryDirectory() as directory:
    library = Path(directory) / "custom.santa"
    library.write_text("let size = |_| 71\nlet uncons = |_| 72\n", encoding="utf-8")
    assert execute(probe, library=library)["value"] == "[71, 72]"
    library.write_text("let assoc = |_, _, _| 73\n", encoding="utf-8")
    assert execute("assoc(0, 42, [0])", library=library)["value"] == "73"
    library.write_text("let includes? = |_, _| 74\n", encoding="utf-8")
    assert execute("includes?(#[1], 1)", library=library)["value"] == "74"
    library.write_bytes(b"")
    assert execute("size([])", library=library, status=2)["code"] == "Name"

# Membership must preserve an old prefix and distinguish absent keys from nil.
membership = """
let s = set(0..64)
let t = s + #[[#[1, 2]]]
let d = #{nil: nil}
let present = includes?(t)
[includes?(s, [#[1, 2]]), present([#[2, 1]]), includes?(d, nil),
 includes?(d, false), size(push(-1, s)), size(t)]
"""
for lib in (None, Path(__file__).resolve().parents[3] / "stdlib/standard.santa"):
    assert execute(membership, library=lib)["value"] == "[false, true, true, false, 65, 65]"
    assert execute("includes?(#[], [#{}])", library=lib, status=2)["code"] == "Hash"

assert execute("let p=take(1); p(nil)", status=2)["message"] == (
    "`take` needs a sequence, but got nil."
)
assert execute("let f=|..xs| xs; (f(_,5) >> size)()(3)")["value"] == "2"
assert execute("let s=split(\"\", \"áb🇪🇸c\"); [s, join(\"\", s)[1..][1]]")["value"] == (
    '[["á", "b", "🇪🇸", "c"], "🇪🇸"]'
)
assert execute("let build=|| fold(#[],|v,_| #[v],0..3000); build()==build()")["value"] == "true"
assert execute("let a=[1]; let b=a+[2]; let c=a+[3]; [a,b,c]")["value"] == (
    "[[1], [1, 2], [1, 3]]"
)
# A literal and a variadic result can have different physical storage.
# Exercise both directions, slices, repetition, and surviving a collection.
assert execute(
    "let list=|..xs| xs; let p=[1,2]; let q=list(1,2);"
    "let a=[p,[nil]]; fold(nil, |_,i| [i], 0..3000);"
    "[p==q,q==p,p[1..],p*2,q+p,p+q,a]"
)["value"] == (
    "[true, true, [2], [1, 2, 1, 2], [1, 2, 1, 2], [1, 2, 1, 2], [[1, 2], [nil]]]"
)
assert execute(
    "let mut x=0; let get=(|_| || x)(nil); x=42; get()"
)["value"] == "42"
assert execute(
    "let loop=|n,f| if n==0 {f()} else {loop(n-1,|| n)}; loop(20000,|| 0)"
)["value"] == "1"
test = execute(
    "let mut n=0; let bump=memoize(|x| {n=n+x; n});"
    "part_one: bump(2); part_two: n;"
    "test: { part_one: bump(2); part_two: 0 }",
    args=("-t",),
)
assert test["success"], test

# Setup cells and memo caches are shared by aliases. A branch must restore
# their starting state after any number of writes or cache insertions.
snapshot = """
let mut n = 0
let add = memoize(|x| { n = n + x; n })
let alias = add
let seed = add(1)
let repeat = || {
  let mut local = 0
  let tick = memoize(|i| { local = local + i; local })
  [add(1), alias(2), add(3), alias(2), n, tick(2), tick(2), local]
}
part_one: repeat()
part_two: repeat()
test: {
  part_one: repeat()
  part_two: [1, 3, 6, 3, 6, 2, 2, 2]
}
"""
solution = execute(snapshot)
for part in ("part_one", "part_two"):
    assert solution[part]["value"] == "[1, 3, 6, 3, 6, 2, 2, 2]", solution
assert execute(snapshot, args=("-t",))["success"]
# The current row and cache are local to a callback. Only stack existed
# before the part began. Saving every version exceeds the Linux budget.
if sys.platform.startswith("linux"):
    journal = """
    let mut stack = [0] * 4096
    part_one: {
      let mut local = [0] * 4096
      0..4096 |> each |i| {
        stack = assoc(i, i + 1, stack)
        local = assoc(i, stack[i] + 2, local)
        let mut row = nil
        row = [i] * 4096
        let cache = memoize(|_| row)
        cache(i)
      }
      [stack[4095], local[4095]]
    }
    part_two: stack[4095]
    """
    result = execute(journal, bounded=True)
    assert result["part_one"]["value"] == "[4096, 4098]", result
    assert result["part_two"]["value"] == "0", result

# Growing the index past a resize may leave older prefixes and pulled
# tails alive. A replacement preserves the original key and its position.
table_versions = """
let d = dict(map(|i| [i, i], 0..100))
let a = d + #{31: "new", 100: "left"}
let b = d + #{31: "old", 100: "right"}
let [_, tail] = uncons(a)
let c = tail + #{0: "last"}
let more = a + dict(map(|i| [i, i], 101..300))
let s = set(0..100)
let t = (s - #[0]) + #[0]
let [head, rest] = uncons(t)
[size(d), d[31], d[100], a[100], b[100], tail[0], c[0], last(keys(c)),
 a[220], more[220], head, last(list(t)), rest[1], s == t, t == s]
"""
assert execute(table_versions)["value"] == (
    '[100, 31, nil, "left", "right", nil, "last", 0, nil, 220, 1, 0, nil, true, true]'
)

# Distinct physical representations and insertion orders have identical
# key semantics. Integer and Decimal remain different keys.
assert execute("""
let xs = list(0..140)
let ys = assoc(42, 42, xs)
let big = 9999999999999999999999999
let base = dict(map(|i| [i, i], 0..30))
let d = base + #{#[1,2]: 7, [#[1,2], "hat"]: 8, xs: 9, 1.0: 10, big: 11}
let e = base + #{big: 11, 1.0: 10, ys: 9, [#[2,1], "hat"]: 8, #[2,1]: 7}
[d == e, e == d, d[#[2,1]], d[[#[2,1],"what"[1..]]], d[ys], d[1], d[1.0], d[big + 0]]
""")["value"] == "[true, true, 7, 8, 9, 1, 10, 11]"

# Nested keys traverse the hash and comparison stacks iteratively.
assert execute("""
let build = || fold(nil, |v,_| [v], 0..3000)
let d = set(0..30) + #[build()]
d[build()] == build()
""")["value"] == "true"

# Cache entries settled in a part must disappear at rollback, including
# the offsets in the index. Entries made during setup survive.
indexed = execute("""
let mut n = 0
let f = memoize(|i| { n = n + 1; i })
0..32 |> each(f)
let run = || { 0..96 |> each(f); n }
part_one: run()
part_two: run()
""")
for part in ("part_one", "part_two"):
    assert indexed[part]["value"] == "96", indexed

# Editing and extending a shared page across two radix boundaries keeps
# old slices intact. A page may gain or lose references between versions.
assert execute("""
let xs = [0] * 1024
let ys = assoc(31, [1, "kept"], xs)
let zs = assoc(32, 42, ys) + ["tail"]
let sub = assoc(-1, "changed", zs[31..33])
let cleared = assoc(31, nil, ys)
fold(nil, |_,i| [i], 0..3000)
[xs[31], ys[32], zs[31..33], zs[1024], sub, cleared[31], size(zs)]
""")["value"] == (
    '[0, 0, [[1, "kept"], 42], "tail", [[1, "kept"], "changed"], nil, 1025]'
)

if sys.platform.startswith("linux"):
    sparse = execute("""
    let xs = [nil] * 30000000
    let ys = fold(xs, |v,i| assoc(i * 3000, i, v), 0..10000)
    let zs = assoc(-1, 99, ys)
    [size(zs), xs[3000], ys[3000], zs[29997000], ys[-1], zs[-1]]
    """, bounded=True)
    assert sparse["value"] == "[30000000, nil, 1, 9999, nil, 99]", sparse

print("Vixen regression probes passed")
