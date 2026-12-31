use serde_json::{json, Value};
use std::process::Command;

fn execute(src: &str, fast: bool, gc: &str) -> (Value, String) {
    let run = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", src])
        .env("SANTA_DANCER_GC", gc)
        .env("SANTA_DANCER_STATS", "1")
        .env("SANTA_DANCER_FAST", if fast { "1" } else { "0" })
        .output()
        .unwrap();
    let stats = String::from_utf8(run.stderr).unwrap();
    assert!(matches!(run.status.code(), Some(0 | 2)), "{stats}\n{src}");
    (serde_json::from_slice(&run.stdout).unwrap(), stats)
}
fn metric(log: &str, n: &str) -> usize {
    log.split_whitespace()
        .find_map(|kv| kv.strip_prefix(&format!("{n}=")))
        .unwrap()
        .parse()
        .unwrap()
}
#[test]
fn optimized_callback_failure_keeps_nested_demand_site() {
    let src = "let divide=|i| 12/(3-i); if let [[..xs,y]]=[0..5 |> map(divide)] {y}";
    let (expected, _) = execute(src, false, "off");
    let (actual, stats) = execute(src, true, "on");
    assert!(metric(&stats, "library_shortcuts") > 0, "{stats}");
    assert_eq!(actual["code"], "ZeroDivision");
    assert_eq!(actual["stack"][0]["function"], "divide");
    assert_eq!(actual["stack"][1]["column"], src.find("[..xs").unwrap() + 1);
    assert_eq!(actual, expected);
}
fn compare(src: &str) {
    let observe = |fast, gc| {
        let (result, _) = execute(src, fast, gc);
        let events: Vec<_> = result["console"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| &e["message"])
            .collect();
        json!([result["value"], result["code"], result["location"], events])
    };
    let expected = observe(false, "off");
    for fast in [false, true] {
        assert_eq!(expected, observe(fast, "stress"), "fast={fast}\n{src}")
    }
}
#[test]
fn reclamation_plateaus_and_escape_grows() {
    let mut live = vec![];
    for n in [1, 10, 100, 1000] {
        let source = format!(
            r#"
            let query=|i|{{
                let mut x=i
                let a=|| b()
                let b=|| {{ x=x+1; a }}
                let cache=memoize(|_|cache)
                cache(i)
                a()
                x
            }}
            0..{n} |> each(query)
            42
        "#
        );
        let (v, log) = execute(&source, true, "on");
        assert_eq!(v["value"], "42", "{v}");
        let count = metric(&log, "live_slots");
        eprintln!("n={n} {log}");
        live.push(count);
        if n == 1000 {
            assert!(metric(&log, "reclaimed") >= 3000);
            assert!(metric(&log, "peak_slots") < 1200)
        }
    }
    assert!(live.iter().all(|v| v == &live[0]), "{live:?}");
    let (v, log) = execute(
        r#"
        let keep=0..2000 |> map(|i| {let mut n=i; || {n=n+1}}) |> list
        [keep[0](),keep[1999](),keep[0]()]
    "#,
        true,
        "on",
    );
    assert_eq!(v["value"], "[1, 2000, 2]", "{v}");
    assert!(metric(&log, "live_slots") >= 2000);
}
#[test]
fn root_chain_stress() {
    let setup = r#"
        let box=|i| { let mut n=i; || { n=n+1 } }
        let mut calls=0
        let cache=memoize(|i|{calls=calls+1; box(i)})
        let stream=unfold(0,|i| if i<4 {[box(i),i+1]})
    "#;
    for tail in [
        "let r=[box(1),..stream,cache(1)]; [r[0](), r[3](),cache(1)==r[-1], calls]",
        "let old=cache(3); id(0); [cache(3)(), old(), calls]",
        "let saved=stream[-3]; saved()",
        "let f=(|a,b| a()+b())(box(3)); id(2); f(box(5))",
        "let v=(id >> (|f,x| f()+x)(box(5)))(8); v",
        "let [c,..tail]=stream; [c(),first(tail)(),first(tail)()]",
        "match stream { [a,b] {0} [a,..t] if id(false) {1} [a,..t] {[a(),first(t)()]} }",
        "match [stream,stream] { [[a,.._],[b,c]] {0} [[x,.._],[y,z,.._]] {[x(), y(),z()]} }",
        "let saved=map(box,[1,2,3]); [saved[0](),saved[1](),saved[0]()]",
        "let saved=sort(|a,b| false,stream); [saved[0](),saved[1]()]",
        "let c=breakable(|| {break box(7)}); id(false); c()",
        "let a=|| b(); id(2); let b=|| box(1); a()()",
        "let x=|| f(); id(1); x(); let f=|| 1",
    ] {
        compare(&format!("{setup}\n{tail}"))
    }
}
#[test]
fn standard_binding_and_edits() {
    for src in [
        "let a=#[2,1]; let b=#[1,2]; let d=#{a:nil}; [includes?(d,b),excludes?(d,a),includes?(#[a],b),keys(assoc(b,2,d))]",
        "let f=includes?(#[1,2]); let includes?=|_,_| 9; [f(2),f(4),includes?(nil,nil)]",
        "let mut xs=[1,2]; let old=xs; xs=assoc(1,xs,xs); [xs,old,assoc(5,7,xs)]",
        "let mut xs=[9,2]; xs=update(-1,|v|{xs=[7];v+3},xs); xs",
        "includes?(#{},[1..])",
        "let bad=includes?(#[],_); bad(#{})",
        "assoc(-4,1,[1,2])",
        "let b=[||5,seq([])]; [b==list(b),list(b)[0]()]",
        "let d=#{2:1,5:2}; map(|v|{puts(v);v*2},d)",
        "sort(|x,y| {puts(x,y);x<y}, [5,3,0,8,1,9,2])",
        "breakable(|| sort(|x,y| {break 77}, [1,2]))",
        "breakable(|| filter_map(|x| {if x==1 {break 9};x}, #[3,1,2]))",
        "let s=join(\"\",[\"a\",\"́\",\"🇮\",\"🇪\"]); [size(s),replace(\"\",\"?\",s),s[1..]]",
        "list(1.. |> map(|n|{puts(n); n}) |> take(3))",
        "let mut n=0; let s=unfold(0,|i|{n=n+1;if i<2{[i,i+1]}}); [join(\"-\",s),n]",
        "let rot=rotate(-3); [rot([1,2,3,4,5]),rotate(7,[1]),rot([])]",
        "[bit_shift_left(-19,84), bit_shift_right(-1,500),bit_xor(-12,4),bit_and(-1,-9)]",
    ]{compare(src)}
}
#[test]
fn snapshot_stress() {
    let (v, _) = execute(
        r#"
        let mut count=0
        let cached=memoize(|i|{count=count+1;count+i})
        input: { let mut x=cached(0); || { x=x+1 }}
        part_one: [input(),input(),cached(1),cached(0),count]
        part_two: [count,input(),cached(2),count]
    "#,
        true,
        "stress",
    );
    assert_eq!(v["part_one"]["value"], "[2, 3, 3, 1, 2]");
    assert_eq!(v["part_two"]["value"], "[1, 2, 4, 2]");
}
#[test]
fn suspended_cursors_and_handlers() {
    for src in [
        "let make=|i|{let mut n=i; ||{n=n+1}}; let xs=map(make,1..5); let fs=fold([], |a,b| push(b,a), xs); [fs[0](),fs[1](),fs[0]()]",
        "let make=|i|{let mut n=i; ||{n=n+1}}; let h=scan(make(0), |_,x|make(x),[1,2,3]); map(|f| f(),h)",
        "let step=|i| if i<4 { [i,i+1] } else {break 19}; fold(0,+,unfold(0,step))",
        "reduce(|a,b|{break a},[false,nil])",
        "breakable(|| count(|x| {if x==2 {break x};true}, 1..))",
        "any?(|x| {puts(x);x==2},1..)",
        "fold(0,|a,b| {puts(b);a+b},#{1:2,2:3})",
        "find_map(|x|if x==3{false},1..)",
        "all?(_>2,[4,5,3])",
        "let f=|x| { puts(x); if x<2 {x} else {false} }; sum(map(f,0..4))",
        "sum([9007199254740993,-9007199254740992,0.0])",
        "[skip(2,3..=1),skip(3,3..=1),skip(1,3..3)]",
        "map(uncons,[[],[1,2],\"\",\"añ\",#[],#[3,1],#{},#{2:nil},4..4,4..2])",
        "let step=|i|{puts(i);if i<3{[i,i+1]}}; let [x,rest]=uncons(unfold(1,step)); [x,uncons(rest)[0],uncons(rest)[0]]",
        "let step=|i| 1/(1-i); uncons(unfold(1,step))",
        "breakable(|| uncons(unfold(1,|i| {break [i]})))",
        "let f=uncons; f(#{1:2}[1])",
        "uncons([1],[2])",
        "let uncons=|xs| [size(xs)]; [uncons([1,2]),first(#[4,5]),chunk(2,#[1,2,3])]",
    ] {compare(src)}
}
#[test]
fn edits_against_source() {
    // Reproducible small differential programs, including old versions.
    let mut seed = 293u64;
    let mut source = String::from("let mut xs=[1,2,3,4]; let mut history=[];");
    for _ in 0..24 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let i = (seed >> 32) % 12;
        let n = seed % 19;
        source.push_str(&format!(
            "history=push(xs,history); xs=rotate({n}-9,assoc({i},{n},xs));"
        ));
    }
    source.push_str("[xs,map(sum,history)]");
    compare(&source)
}

#[test]
fn native_pipelines_have_source_pull_order_and_roots() {
    for src in [
        r#"let f=|i|{puts(i);if i%2==0{nil}else{i}}; let s=1.. |> map(f) |> limit(4); [take(2,s),take(2,s),list(s)]"#,
        r#"let f=|i|{puts(i);if i==2{false}}; 0..4 |> filter_map(f) |> list"#,
        r#"let f=|i|{puts(i); if i%2==0 {[nil]}}; 0..4 |> transform(f) |> list"#,
        r#"let s=iterate(|x|{puts(x);x+1},4); [first(s),s[2],take(0,s),take(3,skip(1,s))]"#,
        r#"let xs=cycle(map(|n|{puts(n);n},1..4));[take(4,xs),take(2,xs),first(cycle([]))]"#,
        r#"let mark=|x|{puts(x);x}; zip(map(mark,0..4),map(mark,7..8)) |> list"#,
        r#"let box=|x|{let mut n=x; ||{n=n+1}}; let a=zip(map(box,0..3),map(box,2..4)) |> list; [a[0][0](),a[1][1]()]"#,
        r#"let box=|x|{let mut n=x; ||{n=n+1}}; let xs=flat_map(|x| [box(x),box(x+2)],0..3) |> list; [xs[1](),xs[5]()]"#,
        r#"flat_map(|i|if i==1{[]}else{0..i},#{2:1,3:2,4:4})"#,
        r#"let f=|x|{puts(x);if x==2{break x};x}; breakable(||min(map(f,0..4)))"#,
        r#"let s=0.. |> map(|i|{puts(i);if i==2{"bad"}else{i}});max(s)"#,
        r#"let f=|x|{puts(x); x}; [sum(0..0),sum(8..=3),sum(-12..0),min(1.0,1),max(1,1.0),last(#[4,3]),last([]),last(8..2)]"#,
        r#"let x="á🇮🇪b"; [take(2,x),skip(1,x),take(2,#[2,1,7]),list(limit(1,#{2:3}))]"#,
        r#"let xs=[1,2]; update(2,|x|{puts(x);42},xs)"#,
    ] {
        compare(src)
    }
}

#[test]
fn quickening_rechecks_types_overflow_and_captures() {
    let src = r#"
        let make=|offset| |x| x+offset
        let f=make(1)
        let g=make(9)
        let mut bias=10
        let add=|x|x+bias
        let v=0..30 |> map(add) |> list
        bias=20
        let a=map(f,v)
        let mut xs=[1,2]
        let at=|i|xs[i]
        let b=map(at,[0]*30)
        xs=assoc(0,8,xs)
        [a[0],a[-1],g(0),f(0.5),f(9223372036854775807),add(1),b[0],at(0),at(-1)]
    "#;
    let (out, log) = execute(src, true, "on");
    assert_eq!(
        out["value"],
        "[11, 40, 9, 1.5, 9223372036854775808, 21, 1, 8, 2]"
    );
    assert!(metric(&log, "quick_calls") >= 60, "{log}");
    assert_eq!(execute(src, false, "off").0["value"], out["value"]);
}

#[test]
fn shadowed_captures_do_not_disable_numeric_loops() {
    // Both the library function and the outer mixed list are unsupported
    // numeric inputs. The callback only uses their local namesakes.
    let src = r#"
        let mut xs=[0]*1024
        let mut temp=["unused"]
        0..1024 |> each |i| {
            let count=xs[i]+1
            let temp=count+1
            xs=assoc(i,temp,xs)
        }
        [xs[0],xs[-1],temp]
    "#;
    let (out, log) = execute(src, true, "on");
    assert_eq!(out["value"], r#"[2, 2, ["unused"]]"#);
    // The lowered loop handles assoc internally instead of dispatching
    // the library call once per element.
    assert!(metric(&log, "library_shortcuts") < 1024, "{log}");
}

#[test]
fn memo_key_types_and_captured_bindings() {
    let src = r#"
        let mut calls=0
        let memo=memoize(|_,_| {calls=calls+1; calls})
        let get=|x| memo(x, -1)
        let large=9223372036854775808
        let read=|value| {
            let outer=|| { let inner=|| [later(),value]; inner }
            let later=|| get(value)
            outer()
        }
        let saved=read(4)
        [saved(),get(4.0),get(large),get(4),get(large),get([4]),get([4]),calls]
    "#;
    for gc in ["on", "stress"] {
        assert_eq!(
            execute(src, true, gc).0["value"],
            "[[1, 4], 2, 3, 1, 3, 4, 4, 4]"
        );
    }
    compare("let f=memoize(|x| 0); f([|| nil])");
}

#[test]
fn vector_addition_keeps_source_errors_and_order() {
    for src in [
        "vec_add([1,2.5,3],[4.5,6,7])",
        "vec_add([false],[0,1])",
        "vec_add([1,2],[1,nil])",
        "vec_add([1,2],map(|n| {puts(n); n},0..2))",
        "let f=vec_add([1]); let vec_add=|_,_| 42; [f([2]),vec_add([],[])]",
    ] {
        compare(src)
    }
}

#[test]
fn scalar_branches_replay_no_effects_and_recheck_inputs() {
    let src = r#"
        let mut calls=0
        let mut table=[[1,8]]
        let f=|[row,col]| {
            let n=table[row][col]
            if n>4 && col>0 { return n+1 }
            calls=calls+1
            n
        }
        let warm=map(f,[[0,1]]*32)
        let a=f([0,0])
        table=[[4,12]]
        let b=f([0,1])
        let c=f([0,-1])
        let unused=|[_]| 7
        map(unused,[[0]]*32)
        let d=unused(unfold(1,|i| {calls=calls+1; [i,i+1]}))
        let shadow=|flag| { let x=4; flag && (let x=6); x }
        map(shadow,[false]*32)
        [warm[31],a,b,c,d,calls,shadow(true),shadow(false)]
    "#;
    let (out, log) = execute(src, true, "on");
    assert_eq!(out["value"], "[9, 1, 13, 12, 7, 3, 6, 4]", "{out}");
    assert!(metric(&log, "quick_calls") >= 72, "{log}");
    assert_eq!(execute(src, false, "off").0["value"], out["value"]);
}

// Longer than the native stack could follow one level per call.
#[test]
fn deep_values_need_no_native_stack() {
    for (source, expected) in [
        ("fold([], |a, i| [a, i], 0..N) |> size", "2"),
        (
            "let f = || fold(nil, |t, x| [x, t], 0..N); f() == f()",
            "true",
        ),
        (
            "let f = |n| fold(nil, |t, x| [x, t], 0..n); f(N) == [0, 1, f(N)]",
            "false",
        ),
        (
            "let f = |t| fold(t, |t, x| #{\"next\": t}, 0..20000); [f(1) == f(1), f(1) == f(2)]",
            "[true, false]",
        ),
        ("size(\"\" + fold([], |t, _| [t], 0..N))", "2000002"),
        ("size(#[fold([], |t, x| [x, t], 0..N)])", "1"),
        (
            "let f = memoize(size); f(fold([], |t, x| [x, t], 0..N))",
            "2",
        ),
        (
            "let f = fold(id, |f, _| || f, 0..N); match f { Function(_) { 1 } }",
            "1",
        ),
        (
            "let f = fold(id, |f, _| f >> id, 0..N); match f { Function(_) { 1 } }",
            "1",
        ),
        (
            "let s = fold(1.., |s, _| map(id, s), 0..N); match s { LazySequence(_) { 1 } }",
            "1",
        ),
        (
            "let s = fold([0] * 2000, |s, _| [0] * 2000 |> assoc(3, s), 0..2000); size(s)",
            "2000",
        ),
        (
            "let set = fold(#[], |s, _| #[s], 0..150); #[set] == #[set]",
            "true",
        ),
    ] {
        let source = source.replace('N', "1000000");
        let run = execute(&source, true, "on").0;
        assert_eq!(run["value"], expected, "{source}: {run}");
    }
    for source in [
        "fold(#[], |s, _| #[s], 0..1000)",
        "fold(id, |f, _| f >> id, 0..1000000)(1)",
        "fold(1.., |s, _| map(id, s), 0..1000000) |> first",
    ] {
        let run = execute(source, true, "on").0;
        assert_eq!(run["code"], "Resource", "{source}");
    }
}

// One slot per call must not trace a large table once per thousand calls.
#[test]
fn collections_wait_for_work_in_proportion_to_the_heap() {
    let src = "
        let grid = dict(map(|i| [[i, 0], [i, 0]], 0..100000))
        let root = |n| { let go = |i| if i < 2 { i } else { go(i / 2) }; go(n) }
        fold(0, |a, i| a + root(i), 0..50000) + size(grid)
    ";
    let (run, stats) = execute(src, true, "on");
    assert_eq!(run["value"], "149999");
    assert!(metric(&stats, "passes") <= 5, "{stats}");
    // Without a large heap the slots are still reused.
    let (_, stats) = execute(&src.replace("100000", "10"), true, "on");
    assert!(metric(&stats, "peak_slots") < 3000, "{stats}");
}
