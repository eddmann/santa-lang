//! Guarded bulk updates may commit only complete iterations.
//! Compare emitted code to ordinary code including all partial effects.
use santa_runtime::compiler;
use std::process::Command;

fn check(program: &str, eligible: bool, want: &str) {
    let ir = compiler::standalone(program).unwrap();
    assert_eq!(ir.contains("; staged packed edits"), eligible, "{program}");
    for general in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_santa"));
        cmd.env_remove("SANTA_RUDOLPH_GENERAL");
        if general {
            cmd.env("SANTA_RUDOLPH_GENERAL", "1");
        }
        let out = cmd.args(["-o", "json", "-e", program]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["value"], want, "{program}");
    }
}

#[test]
fn staged_read_after_write_alias_and_widening() {
    check(
        r#"
        let mut xs=list(0..512)
        let snapshot=xs
        let mut result=0
        0..3 |> each |i| {
            let key=i+2
            xs=assoc(key,2147483650,xs)
            xs=assoc(3,xs[key]+i,xs)
            result=xs[key]
        }
        [result,xs[2..5],snapshot[2..5]]
    "#,
        true,
        "[2147483650, [2147483650, 2147483652, 2147483650], [2, 3, 4]]",
    );
    check(
        r#"
        let mut xs=[nil]*8192
        let mut k=0
        1..=4 |> each |i| {
            let prev=xs[k]
            xs=assoc(k,i,xs)
            k=i-(prev ?? i)
        }
        [xs[0],xs[1],k]
    "#,
        true,
        "[4, 3, 2]",
    );
}
#[test]
fn fallback_never_replays_effects() {
    check(
        r#"
        let mut xs=[0]*256
        0..3 |> each |i| {
            xs=assoc(0,xs[0]+1,xs)
            xs=assoc(i+255, i, xs)
        }
        [size(xs),xs[0],xs[256],xs[257]]
    "#,
        true,
        "[258, 3, 1, 2]",
    );
    check(
        r#"
        let mut xs=[0]*256
        let mut n=0
        0..2 |> each |_| {
            xs=assoc(0,xs[0]+1,xs)
            n=4611686018427387903+xs[0]
        }
        [xs[0],n]
    "#,
        true,
        "[2, 4611686018427387905]",
    );
}
#[test]
fn local_selection_and_ordinary_invocation() {
    check(
        r#"
        let mut xs=list(0..512)
        let f=|i| {
            let mut k=if i>0 {i-1}else{2}
            if k==2 || k==1 { k=if k==1 {1}else{0} }
            xs=assoc(k, xs[k]+1, xs)
        }
        0..3 |> each(f)
        let from_call=f(1)
        [xs[0],xs[1],from_call[0],size(from_call)]
    "#,
        true,
        "[3, 2, 3, 512]",
    );
    check(
        r#"
        let assoc=|a,b,c| [b]
        let mut xs=list(0..512)
        0..2 |> each |i| {xs=assoc(0,i,xs)}
        xs
    "#,
        false,
        "[1]",
    );
}

#[test]
fn whole_range_commit_and_scalar_overflow() {
    let program = r#"
        let mut sum = 0
        100..=1 |> each |i| { sum = sum + i }
        2..2 |> each |i| { sum = 10 }
        let mut count = 4611686018427387901
        0..5 |> each |_| { count = count + 1 }
        let f = |i| { sum = sum + i }
        [sum, count, f(1), sum]
    "#;
    let ir = compiler::standalone(program).unwrap();
    assert!(ir.contains("; whole integer each"));
    assert!(ir.contains("%edit_index = phi i64"));
    assert!(!compiler::compile(program, false, false)
        .unwrap()
        .contains("edit_complete"));
    check(program, false, "[5050, 4611686018427387906, 5051, 5051]");
}

#[test]
fn dense_alias_forwarding_and_bounds_exit() {
    let program = r#"
        let mut xs = [0] * 256
        let snapshot = xs
        let mut count = 0
        0..258 |> each |i| {
            xs = assoc(0, xs[0] + 1, xs)
            xs = assoc(i, xs[0], xs)
            count = count + 1
        }
        [size(xs), xs[0], xs[1], xs[255], xs[257], snapshot[0], count]
    "#;
    let ir = compiler::standalone(program).unwrap();
    assert!(ir.contains("store i32 %packed"));
    let body = ir
        .split("%edit_index = phi")
        .nth(1)
        .unwrap()
        .split("%edit_done =")
        .next()
        .unwrap();
    assert!(
        !body.contains("@st_"),
        "no runtime calls in the native loop"
    );
    check(program, true, "[258, 258, 2, 256, 258, 0, 258]");
}

#[test]
fn dense_widening_after_committed_prefix() {
    check(
        r#"
        let mut xs = [nil] * 256
        let mut count = 0
        0..128 |> each |i| {
            xs = assoc(0, (xs[0] ?? 0) + 1, xs)
            xs = assoc(i+1, if i == 72 { 0 - 2147483648 } else { i }, xs)
            count = count + 1
        }
        [xs[0], xs[73], xs[128], count]
        "#,
        true,
        "[128, -2147483648, 127, 128]",
    );
}

#[test]
fn scan_alias_nil_out_of_bounds_and_overflow() {
    let program = r#"
        let source = [2] * 256 + [nil] * 256
        let snapshot = source
        let mut sum = 0
        0..514 |> each |i| { sum = sum + (source[i] ?? 3) }
        let mut last = 0
        3..=-1 |> each |i| { last = last + (source[i] ?? 7) }
        [sum, last, snapshot[0], snapshot[-1]]
    "#;
    let ir = compiler::standalone(program).unwrap();
    assert!(ir.contains("%edit_base = inttoptr"));
    assert!(!ir.contains("store i32 %packed"));
    check(program, false, "[1286, 15, 2, nil]");
    check(
        r#"
        let mut xs = [1] * 256 + [2] * 256
        let saved = xs
        let mut n = 4611686018427387902
        0..4 |> each |i| { n = n + xs[i] }
        xs = assoc(0, 9, xs)
        [n, saved[0], xs[0]]
    "#,
        false,
        "[4611686018427387906, 1, 9]",
    );
}

#[test]
fn scan_general_fallback_for_other_collections_and_shadowing() {
    check(
        r#"
        let d = #{0: 4, 1: 9}
        let mut n = 0
        0..2 |> each |i| { n = n + d[i] }
        let xs = [3] * 256 + [4] * 256
        0..2 |> each |i| { let xs = [10, 20]; n = n + xs[i] }
        n
    "#,
        false,
        "43",
    );
    // An accumulator that replaces its own indexed source is not a scan.
    check(
        r#"
        let mut x = [[2, 3]]
        0..2 |> each |i| { x = x[i] }
        x
    "#,
        false,
        "3",
    );
}
