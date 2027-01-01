//! Exercise both the isolated path and observations which prohibit it.
use serde_json::Value;
use std::process::Command;

fn run(source: &str, general: bool) -> (Value, String) {
    // A later speculative row deliberately diverges in one regression.
    let mut cmd = Command::new("timeout");
    cmd.args(["30", env!("CARGO_BIN_EXE_santa")]);
    cmd.env_remove("SANTA_RUDOLPH_GENERAL")
        .env("SANTA_RUDOLPH_ROW_STATS", "1");
    if general {
        cmd.env("SANTA_RUDOLPH_GENERAL", "1");
    }
    let output = cmd.args(["-o", "json", "-e", source]).output().unwrap();
    assert!(matches!(output.status.code(), Some(0 | 2)), "{output:?}");
    let mut result: Value = serde_json::from_slice(&output.stdout).unwrap();
    result.as_object_mut().unwrap().remove("duration_ms");
    if let Some(console) = result["console"].as_array_mut() {
        for line in console {
            line.as_object_mut().unwrap().remove("timestamp_ms");
        }
    }
    (result, String::from_utf8(output.stderr).unwrap())
}

const SETUP: &str = r#"
let rows = 32..64 |> list
let work = |offset, n| {
    let mut visits=0
    let fib = memoize |i| {
        visits = visits + 1
        if i < 2 { return i }
        fib(i - 1) + fib(i - 2)
    }
    [fib(n) + offset, visits]
}
"#;

fn check(source: &str) -> (Value, String) {
    let program = format!("{SETUP}\n{source}");
    let (actual, stats) = run(&program, false);
    assert_eq!(actual, run(&program, true).0, "{source}");
    (actual, stats)
}

#[test]
fn local_cells_and_memo_tables_are_fresh_for_every_row() {
    let (doc, stats) = check("rows |> map(work(1))");
    assert!(doc["value"]
        .as_str()
        .unwrap()
        .starts_with("[[2178310, 33], [3524579, 34]"));
    if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
        assert!(stats.contains("committed=true"), "{stats}");
    }
}

#[test]
fn captures_aliases_and_effects_stay_serial() {
    for source in [
        r#"let mut i=0
        let table=#{"next": |x| {i=i+1; i}}
        rows |> map(|x| { work(1,x); table["next"](x) })"#,
        r#"let remember=memoize(list)
        rows |> map(|n| { work(1,n); if n%2==0 { remember(#[1,2]) } else { remember(#[2,1]) } })"#,
        r#"let print=puts
        rows |> map(|n| { work(1,n); print(n); n })"#,
        r#"let mut i=0
        rows |> map(|n| { work(1,n); i=i+n; i })"#,
        r#"let fs=rows |> map(|n| { work(1,n); |x| x+n })
        [fs[0]==fs[0],fs[0]==fs[1],fs[2](3)]"#,
        r#"let f=|n| { work(1,n); n }
        32.. |> map(f) |> take(3)"#,
    ] {
        let (doc, stats) = check(source);
        assert_eq!(doc["status"], "complete", "{doc}");
        assert!(!stats.contains("committed=true"), "{stats}");
    }
}

#[test]
fn ordered_consumer_and_diagnostic_replay() {
    let (doc, _) = check(
        r#"rows |> map(|n| {
        work(1,n)
        if n==32 { return nil }
        if n==34 { return 1/0 }
        n
    }) |> sum"#,
    );
    assert_eq!(doc["code"], "ZeroDivision");
    let (doc, _) = check(
        r#"rows |> map(|n| {
        work(1,n)
        if n==32 { return 9007199254740992 }
        if n==33 { return 1 }
        if n==34 { return -9007199254740992 }
        0.0
    }) |> sum"#,
    );
    assert_eq!(doc["value"], "0.0");
}

#[test]
fn immutable_dictionary_fold_and_fused_consumer() {
    let (doc, stats) = check(
        r#"let evaluate=|ops| |row| split("",row) |> fold(0,|acc,x| acc+ops[x])
        ["a"*128]*32 |> map(evaluate(#{"a":3})) |> sum"#,
    );
    assert_eq!(doc["value"], "12288");
    if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
        assert!(stats.contains("committed=true"), "{stats}");
    }
}

#[test]
fn bounded_replay_preserves_success_and_earliest_fault() {
    let (success, stats) = check(
        r#"rows |> map(|n| {
        work(1,n)
        if n==34 { return size([1]*8193) }
        n
    }) |> sum"#,
    );
    assert_eq!(success["value"], "9679");
    if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
        assert!(stats.contains("committed=false"), "{stats}");
    }
    let (fault, _) = check(
        r#"rows |> map(|n| {
        work(1,n)
        if n==34 { return 1/0 }
        if n==35 {
            let spin=memoize |i| spin(i)
            return spin(0)
        }
        n
    }) |> sum"#,
    );
    assert_eq!(fault["code"], "ZeroDivision");
}

#[test]
fn eager_transforms_keep_selection_order_and_combine_exact_summaries() {
    for (source, value, path) in [
        (
            "rows |> filter(|n| {work(1,n); n%2==0})",
            "[32, 34, 36, 38, 40, 42, 44, 46, 48, 50, 52, 54, 56, 58, 60, 62]",
            "Filter terminal=Collect",
        ),
        (
            "rows |> filter_map(|n| {work(1,n); if n%2==0 { n }}) |> sum",
            "752",
            "FilterMap terminal=Sum",
        ),
        (
            "rows |> transform(|n| {work(1,n); if n%2==0 { [n] }}) |> max",
            "62",
            "Transform terminal=Max",
        ),
        (
            "rows |> transform(|n| {work(1,n); if n%2==0 { [nil] }}) |> size",
            "16",
            "Transform terminal=Size",
        ),
        (
            "rows |> filter_map(|n| {work(1,n); if n==35 { false }})",
            "[false]",
            "FilterMap terminal=Collect",
        ),
        (
            "rows |> filter(|n| {work(1,n); false}) |> min",
            "nil",
            "Filter terminal=Min",
        ),
        (
            "rows |> count(|n| {work(1,n); n%2==0})",
            "16",
            "Filter terminal=Size",
        ),
        (
            "rows |> map(|n| {work(1,n); 9223372036854775807}) |> sum",
            "295147905179352825824",
            "Map terminal=Sum",
        ),
    ] {
        let (doc, stats) = check(source);
        assert_eq!(doc["value"], value, "{source}: {doc}");
        if std::thread::available_parallelism().is_ok_and(|n| n.get() > 1) {
            assert!(
                stats.contains(&format!("committed=true stage={path}")),
                "{source}: {stats}"
            );
        }
    }
}

#[test]
fn effects_early_exits_and_pattern_failures_replay_in_order() {
    for source in [
        "rows |> filter(|n| {work(1,n); puts(n); n%2==0})",
        "breakable(|| rows |> count(|n| {work(1,n); if n==34 {break 91}; true}))",
        "let mut i=0; rows |> count(|n| {work(1,n); i=i+1; i<8})",
        "rows |> find(|n| {work(1,n); if n==33 {1/0}; true})",
        "rows |> transform(|n| {work(1,n); if n==34 {return []}; if n==35 {1/0}; [n]}) |> size",
        "rows |> filter_map(|n| {work(1,n); if n==34 {return 0.5}; n}) |> sum",
    ] {
        let (doc, stats) = check(source);
        assert!(!stats.contains("committed=true"), "{source}: {stats}");
        if source.contains("transform") {
            assert_eq!(doc["code"], "Pattern");
        } else {
            assert_eq!(doc["status"], "complete");
        }
    }
}
