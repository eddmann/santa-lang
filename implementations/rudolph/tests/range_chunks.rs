//! Check the generated worker ABI and observables against ordinary execution.
use santa_runtime::compiler;
use serde_json::Value;
use std::process::Command;

fn run(source: &str, general: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_santa"));
    cmd.env_remove("SANTA_RUDOLPH_GENERAL");
    if general {
        cmd.env("SANTA_RUDOLPH_GENERAL", "1");
    }
    let output = cmd.args(["-o", "json", "-e", source]).output().unwrap();
    assert!(matches!(output.status.code(), Some(0 | 2)), "{output:?}");
    let mut result: Value = serde_json::from_slice(&output.stdout).unwrap();
    result.as_object_mut().unwrap().remove("duration_ms");
    result
}

fn kernels(program: &str, count: usize) {
    let mut listing = String::new();
    let ir = compiler::listing(program, &mut listing).unwrap();
    assert_eq!(
        ir.matches("call i64 @st_parallel_range(").count(),
        count,
        "{program}"
    );
    assert_eq!(
        listing.lines().filter(|l| l.starts_with("chunk ")).count(),
        count
    );
    for body in ir.split("define internal i64 @chunk").skip(1) {
        let body = body.split_once("\n}").unwrap().0;
        assert!(body.contains("(i64 %first, i64 %last, i64 %step)"));
        assert!(!body.contains("%frame"));
        for call in body.lines().filter(|l| l.contains(" = call ")) {
            assert!(call.contains("@llvm."), "{call}");
        }
    }
}

#[test]
fn closed_projections_and_independent_integer_reductions() {
    let program = r#"
        let factor=3
        let scale=|x| x*factor
        [
            0..=1048576 |> filter(_%2 != 0) >> map(scale) >> sum,
            1048576..0 |> count(_%3 == 0),
            size(range(2000000,-2,-3)),
            -2000003..=2000003 |> by(3) |> size,
        ]
    "#;
    kernels(program, 4);
    assert_eq!(
        run(program, false)["value"],
        "[824633720832, 349525, 666668, 1333336]"
    );
    assert!(!compiler::compile(program, false, true)
        .unwrap()
        .contains("@st_parallel_range"));
}

#[test]
fn retain_serial_paths_and_effect_boundaries() {
    for program in [
        "let n=32; 1..n |> map(_+2) |> sum",
        "1..=1000000 |> sum",
        "1.. |> map(_*2) |> sum",
        "1..1000000 |> map(_*2) |> find(id)",
        "1..1000000 |> fold(0,-)",
        "1..1000000 |> map(_*1.5) |> sum",
        "1..1000000 |> map(|x| {puts(x); x}) |> sum",
        "let mut k=3; 1..1000000 |> map(_*k) |> sum",
        "let f=|g| 1..1000000 |> count(g)",
        "let [count]=[]; 1..1000000 |> count(id)",
        "let by=|k,xs| xs; 1..1000000 |> by(3) |> sum",
        "let range=|a,b,c| [3]; range(1,1000000,2) |> sum",
        "1..1000000 |> map(1/_) |> by(3) |> sum",
    ] {
        kernels(program, 0);
    }
    for (program, want) in [
        ("1..1000000 |> map(|n| 1/(n-2)) |> find(id)", "-1"),
        (
            "let mut k=0; let n=1..=5 |> map(|x| {k=k+x; k}) |> sum; [n,k]",
            "[35, 15]",
        ),
    ] {
        let result = run(program, false);
        assert_eq!(result["value"], want);
        assert_eq!(result, run(program, true));
    }
}

#[test]
fn dynamic_bounds_and_checked_arithmetic_replay() {
    let program = r#"
        let scan=|a,b| a..b |> map(_+1) |> sum
        let wide=|n| 1..=n |> map(|x| (9223372036854775807*x) % 5) |> sum
        let total=|n| 1..=n |> map(_*4611686018427387903) |> sum
        [scan(3,3),scan(8,7),scan(-3,0),wide(3),total(2),range(10,1,-4) |> sum]
    "#;
    kernels(program, 4);
    let result = run(program, false);
    assert_eq!(result["value"], "[0, 9, -3, 7, 13835058055282163709, 18]");
    assert_eq!(result, run(program, true));
}

#[test]
fn earliest_failure_preserves_the_original_stack() {
    for (program, code) in [
        (
            "1..=1048576 |> map(|x| if x == 2 { 9/0 } else { 1/(x-600000) }) |> sum",
            "ZeroDivision",
        ),
        ("range(1,6,-1) |> sum", "Domain"),
        ("range(1,1,0) |> sum", "Domain"),
        ("let scan=|n| 1..n |> map(id) |> sum; scan(3.5)", "Type"),
    ] {
        kernels(program, 1);
        let result = run(program, false);
        assert_eq!(result["code"], code, "{program}");
        assert_eq!(result, run(program, true), "{program}");
    }
}

#[test]
fn additive_folds_seed_once_and_reduce_preserves_empty() {
    let program = r#"
        [
            1..=1048576 |> fold(7,+),
            1048576..0 |> reduce(+),
            1..=1048576 |> filter(_ < 3) |> reduce(+),
        ]
    "#;
    kernels(program, 3);
    assert_eq!(
        run(program, false)["value"],
        "[549756338183, 549756338176, 3]"
    );
    for program in [
        "let add=|x,y| x..y |> fold(7,+); [add(3,3),add(6,1)]",
        "let add=|x,y| x..y |> reduce(+); add(3,3)",
        "let add=|x,y| x..y |> filter(_ < 0) |> reduce(+); add(3,8)",
        "let add=|x,y| x..y |> fold(4611686018427387903,+); add(1,5)",
        "range(8,1,-2) |> map(_+1) |> fold(-7,+)",
        "range(8,1,-2) |> filter(_ > 10) |> fold(7,+)",
        "range(8,1,-2) |> map(1/_) |> reduce(+)",
    ] {
        kernels(program, 1);
        assert_eq!(run(program, false), run(program, true), "{program}");
    }
    for program in [
        "1..1000000 |> fold(0.5,+)",
        "1..1000000 |> reduce(-)",
        "1..1000000 |> fold(puts(1),+)",
        "1..1000000 |> map(|n| { puts(n); n }) |> reduce(+)",
    ] {
        kernels(program, 0);
    }
}
