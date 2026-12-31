"""Compare native loops and library specializations with ordinary execution.

Run after cargo build --release with Python 3.10+ and the shared standard library.
"""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/release/santa"


def compiler_env(general=False):
    env = os.environ.copy()
    env.pop("SANTA_RUDOLPH_GENERAL", None)
    env.pop("SANTA_RUDOLPH_CACHE", None)
    if general:
        env["SANTA_RUDOLPH_GENERAL"] = "1"
    return env


def evaluate(cmd, general=False):
    env = compiler_env(general)
    p = subprocess.run(cmd, text=True, capture_output=True, timeout=60, env=env)
    assert p.returncode in (0, 2), p
    doc = json.loads(p.stdout)
    doc.pop("duration_ms", None)
    for event in doc.get("console", []):
        event.pop("timestamp_ms")
    return p.returncode, doc


def check(name, source, loops=0, pipelines=0, collections=None, *, error=None, value=None):
    with TemporaryDirectory() as tmp:
        out = Path(tmp) / "a.out"
        ir = Path(tmp) / "a.ll"
        subprocess.run([CLI, "--compile", out, "--emit-llvm", ir, "-e", source],
                       check=True, timeout=60, env=compiler_env())
        text = ir.read_text()
        assert text.count("; integer tail loop") == loops, name
        assert text.count("; fused range") == pipelines, name
        if collections is not None:
            assert text.count("; fused collection") == collections, name
        expected = evaluate([CLI, "-o", "json", "-e", source], general=True)
        # Agreement on an unintended failure is not a passing result.
        status, doc = expected
        if error is None:
            assert status == 0 and doc["type"] == "script", (name, expected)
        else:
            assert status == 2 and doc["type"] == "error" and doc["code"] == error, (name, expected)
        if value is not None:
            assert doc["value"] == value, (name, value, doc)
        jit = evaluate([CLI, "-o", "json", "-e", source])
        assert expected == jit, (name, expected, jit)
        actual = evaluate([out, "-o", "json"])
        assert expected == actual, (name, expected, actual)
        print(name, "ok")


def check_library():
    # Install the same definitions as ordinary user closures. Their function
    # names and bodies are identical, but these closures are ineligible for
    # runtime specialization. Compare all visible output including order.
    standard = (Path(__file__).resolve().parents[3] / "stdlib/standard.santa").read_text()
    shapes = ["[1,2,3]", "#[3,1,2]", "#{nil:3,0:2,2:1}", "5..=0", "seq([0,1,2])", "[]"]
    calls = [
        "list(map(_+1,%s))", "list(filter(_>1,%s))",
        "list(filter_map(|x| if x>1 {x},%s))",
        "list(transform(|x| if x<3 {[nil]},%s))",
        "list(flat_map(|x| [x,x],%s))", "size(%s)", "list(values(%s))",
        "any?(_>3,%s)", "all?(_>0,%s)", "count(id,%s)", "list(limit(3,%s))",
        "sum(%s)", "max(%s)", "min(%s)", "includes?(%s,2)", "find(_>0,%s)",
        "find_map(id,%s)", "fold(2,+,%s)",
    ]
    cases = [call % xs for xs in shapes for call in calls]
    cases += [
        'list(zip([0,1],#[1,3],"abc"))', "list(zip([1],3..))",
        "list(map(id,seq(#{1:3,2:nil})))", "list(filter_map(id,seq([0,false,nil,1])))",
        "list(take(7,cycle(2..=0)))", "list(zip(limit(4,repeat(nil)),iterate(_+2,0)))",
        "size(1..=1)", "list(limit(3,zip(1..)))", "list(zip([1..],[[]]))",
        "list(flat_map(|x| [x,x],seq([1,2,3])))", "take(4,map(id,2..=0))",
        "list(limit(3,cycle([])))",
        'join("·","é🇬🇧!")', "chunk(2,#[3,1,3,2])",
        "number?(0.5)", "sequence?(2..)", "collection?(#{})", "positional?(#[])",
        "abs(-9223372036854775808)", "signum(-0.5)", "signum(0.0)",
        "vec_add([3,7.5],[1.2,4])", 'min("c","b","z")', "max(1,1.0,0)",
        "last(#[2,3,1])", "last(3..0)", "last(3..3)", 'last("é🚲")',
        "chunk(2,[1,2,3])", 'chunk(1,"a\\r\\nb")', "chunk(9223372036854775808,[1])",
        "includes?(7..2,2)", "includes?(7..=2,2)", "includes?(3..3,3)",
        "includes?(4..,4.0)", "excludes?(-2..,-1)", "includes?(1..=1,1)",
        "update(-1,_+1,[1,2,3])", "update(4,|_| 7,[1,2])",
        # Cross a persistent vector chunk boundary, then retain or replace keys.
        "keys(assoc(12,3,dict(zip(0..=70,1..))))",
        "includes?(skip(17,set(1..=70)),16)",
        "size(push(1,skip(10,set(0..=67))))",
        "keys(assoc(0,999,uncons(dict(zip(0..=65,0..)))[1]))",
    ]
    # Compare the Range objects as well as their elements. An empty
    # remainder still has observable endpoints and inclusivity.
    cases += [f"skip({n},{xs})" for xs in ("1..4", "4..=1", "3..3", "0..=0")
              for n in (0, 1, 3, 4, 20)]
    cases += [
        "take(4,skip(12,2..))", "take(3,skip(3,map(id,8..=2)))",
        "list(skip(6,set(1..9)))", "list(skip(2,seq([0,nil,false,nil])))",
        "list(62..=-65)", "list(2147483520..=2147483647)", "take(130,-5..)",
        "map((|a,b,c| a*b+c)(_,2,1),[1,2,4611686018427387903])",
        "fold(0,(|k,a,b| k+a+b)(2,_,_),[1,2,3])",
        "list(set([[1,2,3],[1,2,3,0],[1,2,3,nil],[1,2,3]]))",
    ]
    source = "[" + ",\n".join(cases) + "]"
    actual = evaluate([CLI, "-o", "json", "-e", source])
    expected = evaluate([CLI, "-o", "json", "-e", standard + "\n" + source])
    assert expected[0] == 0 and actual == expected, (expected, actual)
    print(f"{len(cases)} library expressions ok")


def main():
    check_library()
    check("whole loop scalar carry, snapshots and widening", """
        let mut xs = [nil] * 512
        let blank = xs
        let mut pos = 0
        0..512 |> each |i| {
          let before = xs[pos]
          xs = assoc(pos, i, xs)
          xs = assoc(i, if i == 244 { 2147483648 } else { xs[pos] }, xs)
          pos = (i - (before ?? i)) % 512
        }
        let mut acc = 4611686018427387900
        5..=0 |> each |i| { acc = acc + i }
        [blank[0], xs[244], pos, acc]
    """)
    check("whole loop late miss preserves earlier effects", """
        let mut xs = [0] * 256
        255..=0 |> each |i| {
          xs = assoc(0, xs[0] + 1, xs)
          xs = assoc(i, 64 / (i - 1), xs)
        }
    """, error="ZeroDivision")
    check("single-use local transfer and aliases", """
        let grow = |xs| {
          let first = push(7, xs)
          let second = push(9, first)
          let third = if true { second } else { xs }
          [size(push(11, third)), size(xs), size(second)]
        }
        let xs = list(0..512)
        [grow(xs), size(xs)]
    """)
    check("staged aliases, conditional guards and partial effects", """
        let mut xs = list(0..256)
        let original = xs
        let mut k = 1
        0..32 |> each |i| {
          let j = if i == 0 { 1 } else { 8 % i }
          xs = assoc(j, xs[k] + 1, xs)
          xs = assoc(k, xs[j] + i, xs)
          k = (k + j) % 32
        }
        [k, xs[0..33], original[0..33]]
    """)
    check("staged error after successful store", """
        let mut xs = [0]*256
        1..4 |> each |i| {
          xs = assoc(0, xs[0]+1, xs)
          xs = assoc(1, xs[0]/(2-i), xs)
        }
    """, error="ZeroDivision")
    check("staged binding cannot use a later local", """
        let mut xs = [0]*256
        1..4 |> each |i| {
          xs = assoc(0, x, xs)
          let x = 3
        }
    """, error="Name")
    check("fixed callback exits and local snapshots", """
        let f=|v| {
          let mut y=v
          if y==2 {return [y]}
          [y, y=y+1, y]
        }
        [map(f, [1,2,3]), fold(0, |a,n| if n==4 {break a} else {a+n}, 1..)]
    """)
    check("captured cell carried by callbacks", """
        let make=|x| {let mut n=x; || {n=n+1; n}}
        let f=make(41)
        let step=|_| f()+1
        let out=map(step,[1,2,3])
        [out,f()]
    """)
    check("partial holes and receiver order", """
        let log=|x| {puts(x); x}
        let items=[log(1)] |> push(log(2))
        let partial=3 |> push(_)
        [items, partial([0])]
    """)
    check("native recursion, promotion and mixed calls", """
        let fact=|n| if n<2 {1} else {n*fact(n-1)}
        let up=|n| fact(n)+1
        [fact(0),fact(10),fact(30),up(5),up(3.5)]
    """)
    check("native nested error restores stack", """
        let divide=|x| 100/x
        let plus=|x| divide(x)+1
        plus(0)
    """, error="ZeroDivision")
    check("linear parameters, captures and snapshots", """
        let add=|xs| push(7,xs)
        let keep=|xs| {let read=|| xs; [add(xs),read()]}
        let original=list(0..140)
        [size(add(original)),size(original),keep([2,3])]
    """)
    check("discarded fields retain effects and exceptions", """
        let mut calls=0
        let visit=|| {calls=calls+1; puts(calls); calls}
        let result=[visit(),visit(),visit()][1]
        [result,calls,[1,2][5],[1,1/0][0]]
    """, error="ZeroDivision")
    check("coordinate pages, key widening and independent tails", """
        let points=map(|n| [n,n+1],list(0..300))
        let table=dict(zip(points,0..))
        let tail=uncons(table)[1]
        let edited=assoc("other",7,tail)
        let mixed=assoc(128,[nil, -2147483648],points)
        let changed=assoc(255,999999999999999999999999,mixed)
        [points[128],mixed[128],changed[255],mixed[255],changed[129],
         size(set(points)),table[[0,1]],edited[[0,1]],edited[[256,257]],
         edited["other"],first(keys(edited)),size(edited)]
    """)
    check("captured scalar entry and tuple guards", """
        let mut factor=2
        let f=|[x,y]| {let d=x-y; if d<0 {-d*factor} else {d*factor}}
        let rows=[[4,5],[2,1],[1,9]]
        let before=map(f,rows)
        factor=3
        [before,map(f,rows),map(f,[[2.5,0.5]]),map(f,[[4611686018427387904,1]])]
    """)
    check("boolean entry, holes and fallback", """
        let f=|x| x==0 || 10/x>0
        let scale=|x,y| x*y
        let times=scale(_,3)
        [map(f,[0,1,-1]),map(times,[2,3]),map(times,[1.5,2.5])]
    """)
    check("destructuring fallback retains error", "let f=|[x,y]| x+y; map(f,[[1,2],[3]])", error="Type")
    check("nullary source runs once on fallback", """
        let mut calls=0
        let load=|| {calls=calls+1;puts(calls);[1,2,3.5,4]}
        let answer=load() |> map(_*2) |> filter(_>2) |> fold(0,+)
        [calls,answer]
    """)
    check("empty after filtering", "[1,2] |> filter(_>10) |> map(_*2) |> reduce(+)", error="Empty")
    check("eager map error before find", "[1,2,3] |> map(|i| 3/(3-i)) |> find(id)", error="ZeroDivision")
    check("conditional unboxed locals", """
        let xs=[-1,0,3]
        [xs |> map(|x| {let y=x+2; if y>2 {y*2} else {y}}) |> sum,
         xs |> filter(_!=0) |> fold(2,|acc,x| if x>0 {acc+x}else{acc-x})]
    """)
    check("range and List reduction order", """
        [7..=1 |> filter(_%2==1) |> map(_+2) |> reduce(-),
         1..=1 |> reduce(/), 1..=5 |> filter(_<5) |> reduce(-),
         [1,2,3] |> filter(_>2) |> reduce(-),
         [1,2,3] |> filter(_>10) |> fold(9,+),
         list(1..=5) |> map(_*2) >> filter(_>2) >> reduce(+),
         [4611686018427387903,2] |> map(_*4) |> reduce(*)]
    """,pipelines=3)
    check("fused eager callbacks", """
        let mut seen=[]
        let f=|n| {seen=seen+[n]; n*2}
        [map(f,[1,2,3]) |> sum, [4,5,6] |> filter(f) |> size,
         sum(filter_map(|n| if n>2 {n},[1,3,4])),
         [1,2] |> flat_map(|x| [x,x+1]) |> max,
         min(transform(|x| [x],[9,3])),
         "abc" |> map(id) |> min, seen]
    """, collections=6)
    check("fused late decimal and empty inputs", """
        [sum(map(id,[9007199254740993,1,-9007199254740993,0.5])),
         [] |> map(id) |> sum, max(filter(id,[])), min(map(id,[]))]
    """, collections=4)
    check("producer error outranks sink", """
        let f=|x| {puts(x); if x==3 {1/0} else {"bad"}}
        [1,2,3] |> map(f) |> sum
    """, collections=1, error="ZeroDivision")
    check("defer consumer errors", """
        let f=|xs| xs |> map(|x| {puts(x);if x==1 {"bad"} else {x}}) |> sum
        f([1,2,3])
    """, collections=1, error="Type")
    check("guards preserve traversal", """
        [sum(map(id,#[1,2])), sum(map(id,#{1:2,2:3})),
         seq([1,2,3]) |> map(|x| {puts(x);x}) |> sum,
         [1,2] |> flat_map(|x| 1..=x) |> sum]
    """, collections=4)
    check("word load, sentinel, aliased pages and widening", """
        let mut xs=[nil]*8192
        xs=assoc(127,-2147483647,xs)
        xs=assoc(128,2147483647,xs)
        let saved=xs
        let slice=xs[120..5000]
        xs=assoc(127,-2147483648,xs)
        xs=assoc(128,9223372036854775808,xs)
        xs=assoc(400,nil,xs)
        [saved[127], saved[128], slice[7],slice[8],xs[127],xs[128],xs[400],
         xs[-8192], xs[-8193], xs[8192], xs[999999999999999999999],
         [1,nil,-2][-1],[1,nil,-2][-2],[1,nil,-2][-4]]
    """)
    check("additional range consumers", """
        [1..=10 |> count(_ % 3 == 0), 5..=0 |> filter(_ > 1) |> find(_ < 5),
         find(_ > 10,1..3), 0..0 |> find(id), 1..=4 |> fold(2,|a,b| a*b),
         1..=6 |> map(_+1) |> fold(2,+), 1..=10 |> each(_*3)]
    """, pipelines=7)
    check("find stops before error", "1..=8 |> find(|x| 100 / (4-x) > 2)", pipelines=1)
    check("each fallback does not repeat effects", """
        let mut seen=[]
        1..=6 |> each |x| {
          let saved = x+1
          seen=seen+[saved]
          if x == 3 {break x}
        }
        seen
    """)
    check("overflow and integer guards", """
        let f=|a,b,c| a*b+c
        [f(3,4,5), f(9223372036854775808,2,3), f(1.5,2,3),
         -4611686018427387904 / -1, -3%2, 3 % -2, 9 / -2]
    """)
    check("shadowed range consumers", """
        let count=|_,xs| size(xs)
        1..=6 |> count(_ < 2)
    """)
    check("direct list bindings and lazy children", """
        let mut visits=[]
        let xs=unfold(0,|i| {visits=visits+[i];[i,i+1]})
        let consume=|_,[x,[y,z]],[w,u]| [id(x),x,y,z,w,u]
        let [a,..middle,b,c]=[1,2]
        [consume(0,[[1],xs],[3]),visits,a,middle,b,c]
    """)
    check("captured snapshots and nested updates", """
        let mut seen=#[1]
        let before=seen
        let first=(seen=seen+#[2])
        seen=seen+#[3]
        let mut xs=[4]
        let change=|| { xs=[99]; 5 }
        xs=xs+[change()]
        [before,first,seen,xs]
    """)
    check("match still shares nested observations", """
        let mut visits=[]
        let xs=unfold(0,|i| {visits=visits+[i];[i,i+1]})
        let result=match [xs,1] {
            [[0,2,.._],_] { nil }
            [[a,b,.._],..rest] { [a,b,rest] }
        }
        [result,visits]
    """)
    check("eager flat_map visits in order", """
        let mut visits=[]
        let group=|n| {visits=visits+[n];map(|x| {visits=visits+[-x]; x},1..=n)}
        [flat_map(group,#{0:2,1:1}),visits]
    """)
    check("invalid flat_map group", "flat_map(|i| if i==3 {nil} else {[i]},[2,3,4])", error="Type")
    check("delegated, partial and captured projections", """
        let scale=|k,x| k*x
        let mul=|factor| |i| factor*i
        let coefficient=2
        let double=|x| coefficient*x
        let even=|x| x%2==0
        let twice=scale(2)
        [sum(map(double,1..=15)),sum(map(|x| double(x),1..=15)),
         1..=15 |> map(twice) |> sum, 1..=15 |> map(scale(_,2)) |> sum,
         1..=15 |> filter(even) |> map(mul(2)) |> sum]
    """, pipelines=5)
    check("repeated holes", """
        let sub=|a,b,c| a-b-c
        let sub_from=sub(100,_,_)
        let with_last=sub_from(_,5)
        2..=4 |> map(with_last) |> sum
    """, pipelines=1)
    check("captured tail recursion", """
        let stride=7
        let go=|n,x| if n==0 {x} else {go(n-1,x+stride)}
        [go(31,0),go(3,1.5),go(5,4611686018427387900)]
    """, loops=1)
    check("fallback observes evaluated arguments once", """
        let mut count=0
        let next=|n| { count=count+1; puts(n); n }
        let plus=|a,b| a+b
        let twice=|x| x*2
        [plus(next(3),next(4.5)),twice(next(4000000000000000000)),
         twice(next(10000000000000000000000)),plus(_,2)(next(6)),count]
    """)
    check("inline error retains call stack", """
        let divide=|a,b| a/b
        let wrapped=|x| divide(1,x)
        wrapped(0)
    """, error="ZeroDivision")
    check("a later binding is not a capture", """
        let f=|x| x+offset
        let offset=42
        1..=3 |> map(f) |> sum
    """, error="Name")
    check("changing captures and shadowed names", """
        let mut step=1
        let f=|x| x+step
        step=3
        let g=|f| 1..=3 |> map(f) |> sum
        [1..=3 |> map(f) |> sum,g(_*3)]
    """)
    check("a partial argument runs once", """
        let mut calls=0
        let value=|| { calls=calls+1; calls }
        let plus=|x,y| x+y
        [1..=3 |> map(plus(_,value())) |> sum,calls]
    """)
    # Several independent definitions share a module. Parameter order,
    # live values across the back edge and base expressions differ.
    defs = []
    values = []
    for i, expr in enumerate([
        "x + n", "n * x", "(x - n) / 3", "(n - x) % -7",
        "(x + y) % 97", "x * x - 1", "x * 1000000000",
    ]):
        defs.append(f"let f{i}=|n,x,y| if n<=0 {{x+y}} else {{f{i}(n-1,y,{expr})}}")
        for n in (0, 1, 3, 8):
            values.append(f"f{i}({n},-4,7)")
    check("generated integer loops", "\n".join(defs) + "\n[" + ",".join(values) + "]",
          loops=len(defs))
    check("early return and local", """
        let walk=|n,x| {
            if n==0 { return x }
            let next=x+n
            if n%2==1 { walk(n-1,next) } else { walk(n-1,x-1) }
        }
        [walk(19,2), walk(7,1.5), walk(3,4611686018427387904)]
    """, loops=1)
    check("guards preserve stack sites", """
        let go=|n,a| if n==0 { a } else { go(n-1,a/(n-1)) }
        go(5, 400)
    """, loops=1, error="ZeroDivision")
    check("assignment and self shadow", """
        let mut change=|n| if n==0 {0} else {change(n-1)}
        let saved=change
        change=|n| n+20
        let local=|n| { let local=|i| i+3; local(n) }
        let shadow=|shadow| if true { shadow(4) } else { 0 }
        [saved(6),local(4),shadow(local)]
    """)
    check("no duplicate effects on fallback", """
        let mut hits=0
        let next=|| {hits=hits+1; 1000000000}
        let grow=|n,a| if n==0 {a} else {grow(n-1,a*1000000000)}
        [grow(3,next()),hits]
    """, loops=1)
    check("effects force ordinary execution", """
        let emit=|n| if n==0 {nil} else { puts(n); emit(n-1) }
        emit(3)
        1..5 |> map(|x| {puts(x); x}) |> sum
    """)
    check("lazy demand and whole traversal", """
        let source=unfold(0,|i| if i<3 { [i,i+1] })
        let xs=flat_map(|i| { puts(i); [i,nil] },source)
        let [a,..mid,z]=xs
        [a,mid,z,list(limit(2,xs)),xs[-2],list(zip(xs,[1,2]))]
    """)
    check("zip failure order", "list(zip(unfold(0,|_| 1/0),[]))", error="ZeroDivision")
    check("name guards", """
        let map=|f,x| x
        2..=5 |> map(_*3) |> sum
    """)
    stages = ["", " |> filter(_ % 3 == -1)", " |> map(_ * -7) |> filter(_ < 12)",
              " |> filter(_ != 0) |> map(23 / _)", " |> map(abs) >> map(signum)"]
    cases = [f"{bounds}{stage} |> sum" for bounds in ["-7..5", "3..=-3", "4..4", "0..=0"]
             for stage in stages]
    cases += ["sum(map(_*2, 4611686018427387902..=4611686018427387903))",
              "sum(map(_*10000000000, 1000000000..1000000003))"]
    check("generated ranges", "[" + ",".join(cases) + "]", pipelines=len(cases))
    # A span can overflow even when the endpoints and the answer each fit.
    # Generate expected values independently with Python integers.
    extremes, answers = [], []
    for n in (2**62, 5 * 10**18, 2**63 - 1):
        for lo, hi in [(-n, n - 1), (n - 1, -n), (-n, n), (n, -n)]:
            for inclusive in (False, True):
                count = abs(hi - lo) + inclusive
                last = hi if inclusive else hi + (1 if lo > hi else -1)
                answer = (lo + last) * count // 2
                op = "..=" if inclusive else ".."
                extremes.append(f"sum({lo}{op}{hi})")
                answers.append(answer)
    check("range sums across signed limits", "[" + ",".join(extremes) + "]",
          pipelines=len(extremes), value=str(answers))
    check("callback errors", "1..=8 |> map(|x| 100 / (5-x)) |> sum", pipelines=1, error="ZeroDivision")
    check("unsupported endpoint", "let high=2.5; 1..high |> sum", pipelines=1, error="Type")


if __name__ == "__main__":
    main()
