"""Stress reclamation during re-entry, tail transfers and Runner snapshots."""
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/release/santa"


def run(source, *, stress=True, status=0):
    env = os.environ.copy()
    env.pop("SANTA_RUDOLPH_GENERAL", None)
    env.pop("SANTA_RUDOLPH_CACHE", None)
    env["SANTA_RUDOLPH_GC_STATS"] = "1"
    env.pop("SANTA_RUDOLPH_GC_STRESS", None)
    if stress:
        env["SANTA_RUDOLPH_GC_STRESS"] = "1"
    p = subprocess.run([CLI, "-o", "json", "-e", source], env=env,
                       text=True, capture_output=True, timeout=90)
    assert p.returncode == status, (p.stdout, p.stderr)
    stats = dict(pair.split("=") for pair in p.stderr.split())
    return json.loads(p.stdout), {k: int(v) for k, v in stats.items()}


def plateau():
    # The helper creates both a mutual cycle and a wrapper cache containing
    # a closure that reaches its own table through its reserved location.
    body = """
    let work=|n| {
      let mut x=n
      let a=|i| if i==0 {x} else {b(i-1)}
      let b=|i| if i==0 {x} else {a(i-1)}
      let memo=memoize(|k| || if k==0 {a(2)} else {memo(k-1)()})
      memo(1)()
    }
    """
    baseline = None
    for n in [1, 10, 100, 1000]:
        doc, stats = run(body + f"each(work,0..{n})", stress=False)
        assert doc["value"] == "nil", doc
        state = [stats[k] for k in ("live_cells", "live_memos", "peak_handles")]
        if baseline is None:
            baseline = state
        assert state == baseline and stats["reclaimed"] >= n * 4, stats
        print(n, stats)

    keep = """
    let make=|n| {let mut x=n; || {x=x+1; x}}
    let readers=map(make,list(0..1000))
    [sum(map(|f| f(),readers)), readers[5]()]
    """
    doc, stats = run(keep)
    assert doc["value"] == "[500500, 7]" and stats["live_cells"] >= 1000, (doc, stats)
    print("retained readers", stats)


def transfers():
    doc, stats = run("""
    let walk=|n,carry| {
      let mut i=n
      let mut discarded=||i
      if n==0 {carry()} else {walk(n-1, ||i)}
    }
    walk(1000,||0)
    """)
    assert doc["value"] == "1" and stats["peak_handles"] < 20, (doc, stats)

    doc, _ = run("""
    let mut saved=[]
    let save=|v| {saved=saved+[v]; nil}
    let install=|v| {
      let mut x=v
      let bump=|n,a| {x=x+n+a; x}
      let read=||x
      let get=||bump
      save(#{1:[get()(1) >> id,read]})
      nil
    }
    install(7)
    let result=breakable(|| {
      let mut x=4
      break || {x=x+1; x}
    })
    let mk=|| {
      let mut x=6
      let tail=flat_map(|i| [nil,||x+i],1..)
      uncons(tail)[1]
    }
    let stream=mk()
    let prefix=|| {
      let mut x=10
      let s=map(|i| || x+i,1..=1)
      match s {[_,_] {nil} [..rest] {rest}}
    }
    [saved[0][1][0](2),saved[0][1][1](),result(),stream[0](),prefix()[0]()]
    """)
    assert doc["value"] == "[10, 10, 5, 7, 11]", doc

    # The result escapes through a write to a memo table older than seed().
    # Transfer into an unfinished memo call must preserve the same table.
    doc, _ = run("""
    let cache=memoize(|n| {let mut x=n; || {x=x+1;x}})
    let seed=|| {cache(5); nil}
    let outer=|| {
      let mut x=20
      let f=memoize(|n| if n==0 {||x} else {f(n-1)})
      f(5)
    }
    seed()
    [cache(5)(),cache(5)(),outer()()]
    """)
    assert doc["value"] == "[6, 7, 20]", doc

    # Memoized integer rows can skip the barrier. A closure hidden in an
    # otherwise packed row still escapes, even between two such writes.
    doc, _ = run("""
    let rows=memoize |n| {
      let row=[n]*12
      if n!=1 {return row}
      let mut x=7
      assoc(10, || {x=x+1; x}, row)
    }
    let prepare=|| {rows(0); rows(1); rows(2); nil}
    prepare()
    [rows(0)[10], rows(1)[10](), rows(2)[10], rows(1)[10]()]
    """)
    assert doc["value"] == "[0, 8, 2, 9]", doc

    doc, _ = run("""
    let mut target=nil
    let put=|x| {target=x; nil}
    let factory=|| {
      let alpha=|i| if i==0 {42} else {beta(i-1)}
      put(alpha)
      let beta=|i| if i==0 {21} else {alpha(i-1)}
      nil
    }
    factory()
    [target(101),target(100)]
    """)
    assert doc["value"] == "[21, 42]", doc

    doc, _ = run("let f=|| g(); f(); let g=|| 1", status=2)
    assert doc["code"] == "Name", doc


def snapshots():
    doc, _ = run("""
    let make=|| {
      let mut n=0
      let bump=|| {n=n+1; n}
      [bump,memoize(|_| bump()),map(|_| bump(),1..)]
    }
    input: make()
    part_one: [input[0](),input[1](0),input[2][0],input[1](0)]
    part_two: [input[1](0),input[2][0],input[0]()]
    """)
    assert doc["part_one"]["value"] == "[1, 2, 3, 2]", doc
    assert doc["part_two"]["value"] == "[1, 2, 3]", doc


def operations():
    source = r"""
    let mut order=[]
    let cmp=|x,y| {order=order+[[x,y]]; x-y}
    let xs=list(0..75)
    let edited=assoc(-1,xs, xs)
    [sort(cmp,[3,1,2,1,0]),order,sort(>,5..=0),
     assoc(4,7,[1]),edited[-1][-1],xs[-1],take(8,rotate(-3,xs)),
     skip(71,xs),xs[4..-64],xs[5..=15],xs[11..5],list(xs)==xs,
     lines("a\r\n\nb\r\n"),lines(""),replace("","-","é🇨🇦"),replace("a","ab","aa"),
     reverse("é🇨🇦"),join("!",seq(["",3,nil,false,"a"])),
     join("",["e","́"]),bit_and(-9,15),bit_or(-9,3),bit_xor(-9,4),
     bit_shift_left(-3,65),bit_shift_right(-31,3),bit_not(-5)]
    """
    actual, _ = run(source)
    plain = (ROOT.parents[1] / "stdlib/standard.santa").read_text() + "\n"
    reference, _ = run(plain + source)
    assert actual["value"] == reference["value"], (actual, reference)
    doc, _ = run("sort(|x,y| nil,[2,1])", status=2)
    assert doc["code"] == "Type", doc


if __name__ == "__main__":
    plateau()
    transfers()
    snapshots()
    operations()
    print("ownership and library checks passed")
