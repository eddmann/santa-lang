//! Check eligibility and the resulting control-flow graph without requiring
//! a separately built standalone runtime archive.
use santa_runtime::compiler;
use std::{env, fs, process::Command};

#[test]
fn integer_pipelines_emit_verified_llvm() {
    let cases = [
        "1..=100000 |> filter(_ % 2 == 0) |> map(_ * 2) |> sum",
        "let n=10; n..0 |> filter(|x| x > 2) |> filter(_ < 8) |> sum",
        "sum(map(|n| { -n }, filter(id, -3..=3)))",
        "1..1 |> map(abs) >> map(signum) >> sum",
        "sum(2..=2)",
    ];
    let source = cases.join("\n");
    let ir = compiler::standalone(&source).unwrap();
    assert_eq!(ir.matches("; fused range").count(), cases.len());
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("fused.ll");
    fs::write(&input, ir).unwrap();
    let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["-Wno-override-module", "-O2", "-c"])
        .arg(input)
        .arg("-o")
        .arg(dir.path().join("fused.o"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn preserve_non_integer_or_observable_traversals() {
    for source in [
        "let map=|f,x| x; 1..2 |> map(_*2) |> sum",
        "let f=|sum| 1..2 |> sum",
        "let [filter]=[]; 1..2 |> filter(_ > 0) |> sum",
        "let abs=|x| 99; 1..2 |> map(abs) |> sum",
        "1..2 |> map(|x| {puts(x); x}) |> sum",
        "1..2 |> map(_ * 2.5) |> sum",
        "1..2 |> map(|[x]| x) |> sum",
        "1.. |> map(_*2) |> sum",
        "1..=2 |> map(_*2)",
        "[1,2] |> map(_*2) |> sum",
    ] {
        let ir = compiler::standalone(source).unwrap();
        assert!(!ir.contains("; fused range"), "{source}");
    }
}

#[test]
fn short_calls_use_parameter_handles_and_keep_spreads_general() {
    let ir = compiler::compile("let f=|x| x+x; let g=|x| f(x); g(1)", false, false).unwrap();
    assert_eq!(ir.matches("call i64 @st_parameter(").count(), 2);
    assert!(ir.contains("call i64 @st_transfer("));
    assert!(ir.contains("call i64 @st_call("));
    assert!(!ir.contains("@st_list("));
    let ir = compiler::compile("let g=|x| f(..x); g([1,2])", false, false).unwrap();
    assert!(ir.contains("call i64 @st_spread("));
    assert!(ir.contains("call i64 @st_tail("));
}

#[test]
fn guard_static_integer_calls_and_preserve_dynamic_calls() {
    let ir = compiler::standalone("let scale=|a,b| a*b; let twice=scale(_,2); twice(3)").unwrap();
    assert_eq!(ir.matches("; inline integer call").count(), 2);
    for source in [
        "let mut f=|x| x+1; f(3)",
        "let f=|x| x+1; let g=|f| f(1); g(id)",
        "let f=|x| x+later; let later=3; f(1)",
        "let f=|x| {puts(x); x+1}; f(3)",
        "let f=|x| x+1; let f=|x| x*2; f(3)",
    ] {
        let ir = compiler::standalone(source).unwrap();
        assert!(!ir.contains("; inline integer call"), "{source}");
    }
}

#[test]
fn destructuring_registers_and_guarded_collection_updates() {
    let source =
        "let f=|[a,[b,c]],_| {let d=a+b; d+c}; let mut s=#[]; s=s+#[3]; s=s+#[f([1,[2,3]],nil)]";
    let ir = compiler::compile(source, false, false).unwrap();
    assert_eq!(ir.matches("call i64 @st_parameter(").count(), 3);
    assert_eq!(ir.matches("call i64 @st_extend(").count(), 1);
    assert_eq!(ir.matches("call i64 @st_assign(").count(), 1);
}

#[test]
fn santa_ir_preserves_edges_and_only_fuses_direct_flows() {
    let mut listing = String::new();
    let llvm = compiler::listing(
        "let mut xs=[nil]*300; xs=assoc(2,9,xs); if xs[2] {sum(map(id, [1,2]))} else {0}",
        &mut listing,
    )
    .unwrap();
    for needle in [
        "index_word(",
        "assoc_word(",
        "fuse(",
        "[map -> sum]",
        "!unwind",
        "merge ",
    ] {
        assert!(listing.contains(needle), "{needle} in {listing}");
    }
    assert!(llvm.contains("call i64 @st_fuse("));
    for source in [
        "let map=|f,x| x; [1,2] |> map(id) |> sum",
        "let f=|sum| [1,2] |> map(id) |> sum",
        "let x=map(id,[1,2]); [sum(x),x]",
        "let mut n=0; [1] |> map(id) |> {n=n+1;sum}",
    ] {
        assert!(
            !compiler::standalone(source)
                .unwrap()
                .contains("call i64 @st_fuse("),
            "{source}"
        );
    }
}

#[test]
fn native_entries_have_a_guarded_scalar_abi() {
    let source = "let f=|[x,y],z| {let d=x-y; if d<0 {-d+z} else {d+z}}; let g=|x| x!=0 && x<10; [f([5,2],3),g(7)]";
    let mut listing = String::new();
    let llvm = compiler::listing(source, &mut listing).unwrap();
    assert_eq!(llvm.matches("define internal i64 @scalar").count(), 2);
    assert!(listing.contains("scalar 1 {"));
    assert!(llvm.contains("phi i64"));
    assert!(llvm.contains("select i1"));
    assert!(llvm.contains("ptrtoint (ptr @scalar"));
    for source in [
        "|n| {puts(n);n}",
        "let mut x=0; |n| {x=n;x}",
        "|[x,..xs]| x",
        "|x| if x {1} else {false}",
        "|a,b,c,d,e| a+b+c+d+e",
    ] {
        let ir = compiler::standalone(source).unwrap();
        assert!(!ir.contains("define internal i64 @scalar"), "{source}");
    }
}

#[test]
fn list_and_range_loops_keep_reducers_in_ssa() {
    for (source, needle) in [
        (
            "let xs=[1,2,3]; xs |> map(_*3) |> filter(_>3) |> fold(0,+)",
            "fused list stages=2 sink=fold",
        ),
        (
            "reduce(*,filter(_>1,map(_*2,[1,2])))",
            "fused list stages=2 sink=reduce",
        ),
        (
            "(7..=1) |> filter(_%2==0) |> map(_+2) |> reduce(-)",
            "fused range stages=2 sink=reduce",
        ),
        (
            "list(1..8) |> filter(_!=0) >> map(_+2) >> sum",
            "fused list stages=2 sink=sum",
        ),
    ] {
        let ir = compiler::standalone(source).unwrap();
        assert!(ir.contains(needle), "{source}");
        if needle.contains("list") {
            assert!(ir.contains("call i64 @st_scan"));
        }
        if needle.contains("reduce") {
            assert!(ir.contains("%accepted"));
        }
    }
    for source in [
        "[1,2] |> map(|x| {puts(x);x}) |> sum",
        "[1,2] |> map(1 / _) |> find(id)",
        "let fold=|a,b,xs| 17; [1] |> fold(0,+)",
        "[1,2] |> filter(id) |> reduce(|x,y| {puts(x);x+y})",
    ] {
        assert!(
            !compiler::standalone(source)
                .unwrap()
                .contains("; fused list"),
            "{source}"
        );
    }
}

#[test]
fn bare_scan_never_displaces_a_streaming_producer() {
    for (name, f) in [
        ("flat_map", "|x| [x,x]"),
        ("filter_map", "id"),
        ("transform", "|x| [x]"),
    ] {
        let program = format!("[1,2] |> {name}({f}) |> sum");
        let llvm = compiler::standalone(&program).unwrap();
        assert!(llvm.contains(&format!("; fused collection {name} -> sum")));
        assert!(!llvm.contains("; fused list stages=0 sink=sum"));
    }
}

#[test]
fn infer_across_sections_and_lower_closed_call_graphs() {
    let mut listing = String::new();
    let ir = compiler::listing(
        "let add1=|x| x+1; let scale=|n| add1(n)*2; part_one: scale(5)",
        &mut listing,
    )
    .unwrap();
    assert!(
        listing.contains("inferred add1 [Integer] -> Integer"),
        "{listing}"
    );
    assert!(listing.contains("inferred scale [Integer] -> Integer"));
    assert!(ir.contains("call i64 @direct"));
    assert!(ir.contains("call i64 @st_target"));
    let ir = compiler::standalone("let f=|n| if n<=1 {1} else {n*f(n-1)}; f(10)").unwrap();
    assert!(ir.matches("call i64 @direct").count() >= 2);
    for source in [
        "let mut f=|n| n*3; f(5)",
        "let f=|n| {puts(n);n}; f(1)",
        "let f=|n| n+1; let f=|n| n-1; f(7)",
        "let g=|n| f(n); let f=|n| n+1; g(1)",
    ] {
        assert!(
            !compiler::standalone(source)
                .unwrap()
                .contains("call i64 @direct4("),
            "{source}"
        );
    }
}

#[test]
fn linear_arguments_and_non_escaping_literals() {
    let ir = compiler::standalone("let f=|xs| push(5,xs); f([2,4])").unwrap();
    assert!(ir.contains("call i64 @st_take("));
    assert!(ir.contains("call i64 @st_point("));
    for source in [
        "let f=|xs| [push(5,xs),xs]; f([2,4])",
        "let f=|xs| {let copy=xs; [push(5,xs),copy]}; f([2,4])",
        "let f=|xs| {let get=|| xs; [push(5,xs),get()]}; f([2,4])",
    ] {
        assert!(
            !compiler::standalone(source)
                .unwrap()
                .contains("call i64 @st_take("),
            "{source}"
        );
    }
    let ir = compiler::standalone("[1,2,3][1]").unwrap();
    assert!(ir.contains("scalar replacement of list"));
    assert!(!ir.contains("@st_list("));
}

#[test]
fn mutable_registers_do_not_escape_and_partial_holes_survive() {
    let ir = compiler::standalone("let f=|n| {let mut a=n; a=a+1; a}; f(3)").unwrap();
    assert!(ir.contains("call i64 @st_local("));
    assert!(ir.contains("call i64 @st_write_local("));
    assert!(ir.contains("call i64 @st_read_local("));
    let captured =
        compiler::standalone("let make=|n| {let mut a=n; || {a=a+1; a}}; make(3)()").unwrap();
    assert!(!captured.contains("call i64 @st_local("));
    let saturated = compiler::standalone("[1] |> push(2)").unwrap();
    assert_eq!(saturated.matches("call i64 @st_call(").count(), 1);
    let hole = compiler::standalone("2 |> push(_)").unwrap();
    assert_eq!(hole.matches("call i64 @st_call(").count(), 2);
}

#[test]
fn move_single_use_fresh_locals_to_consumers() {
    let ir = compiler::standalone(
        "let f=|n| {let xs=list(0..n); let ys=push(n,xs); assoc(0,n,ys)}; f(10)",
    )
    .unwrap();
    assert_eq!(ir.matches("call i64 @st_take(").count(), 2);
    let captured = compiler::standalone(
        "let f=|n| {let xs=list(0..n); let get=|| xs; [push(n,xs),get()]}; f(10)",
    )
    .unwrap();
    assert!(!captured.contains("call i64 @st_take("));
}
