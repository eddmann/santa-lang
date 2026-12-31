//! Check cold compilation shortcuts at the CLI boundary, including suites
//! that are validated but cannot run during an ordinary solution invocation.
use santa_runtime::compiler;
use serde_json::{json, Value};
use std::process::Command;

fn run(source: &str) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", source])
        .output()
        .unwrap();
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn omitted_test_code_still_participates_in_validation() {
    for suite in [
        "part_one: 5;part_one: 6",
        "part_one: { part_two: 4 }",
        "let f=|x| { part_two: x }",
        "part_two: 7",
    ] {
        let source = format!("part_one: 42;test: {{ {suite} }}");
        let err = compiler::standalone(&source).unwrap_err();
        let doc = run(&source);
        assert_eq!(doc["code"], "Section", "{source}");
        assert_eq!(doc["location"]["column"], err.at + 1);
    }
    for source in [
        "part_one: 42;test: ({ part_one: 42 })",
        "part_one: 42;@slow test: (({ part_one: 42 }))",
    ] {
        let err = compiler::standalone(source).unwrap_err();
        assert_eq!(err.code, "Section");
        assert_eq!(err.message, "`test` needs a block in braces.");
        assert_eq!(run(source)["code"], "Section");
    }
    let doc = run("part_one: 42;test: { part_one: puts(1) }");
    assert_eq!(doc["part_one"]["value"], "42");
    assert_eq!(doc["console"], json!([]));
}

#[test]
fn known_booleans_and_nil_short_circuit() {
    let program = "let f=|n| if !(n<4) || n == nil {nil}else{n}; f(5) ?? 42";
    let ir = compiler::standalone(program).unwrap();
    for helper in ["truth", "not", "nil"] {
        assert!(!ir.contains(&format!("call i64 @st_{helper}(")));
    }
    assert_eq!(run(program)["value"], "42");
    let source = r#"[(1 && -2), 0 || "", 0 ?? 42, !(-1 > 0), if 0 {1}else{2}, false && puts(0), true || puts(0)]"#;
    let doc = run(source);
    assert_eq!(doc["value"], "[true, false, 0, true, 2, false, true]");
    assert_eq!(doc["console"], json!([]));
}

#[test]
fn compiled_regexes_never_share_match_state() {
    let source = r#"[regex_match("(a)c|(b)", "xxab"),regex_match("(a)c|(b)", "🌱ac"),regex_match_all("","🌱é"),regex_match("é|x","🌱é"),regex_match("x*","é"),regex_match("x","é")]"#;
    assert_eq!(
        run(source)["value"],
        r#"[[nil, "b"], ["a", nil], ["", "", ""], ["é"], [""], []]"#
    );
}

// Work done by a program compared with the general emitter, which never
// speculates. Startup dominates the general run, so allow a large multiple.
fn stays_near_the_general_emitter(source: &str, value: &str) {
    use std::time::{Duration, Instant};
    let measure = |general: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_santa"));
        command.args(["-o", "json", "-e", source]);
        if general {
            command.env("SANTA_RUDOLPH_GENERAL", "1");
        }
        let start = Instant::now();
        let out = command.output().unwrap();
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got = if doc["code"].is_null() {
            &doc["value"]
        } else {
            &doc["code"]
        };
        assert_eq!(got, value, "{source}");
        start.elapsed()
    };
    let limit = measure(true) * 10 + Duration::from_secs(5);
    let spent = measure(false);
    assert!(spent < limit, "{spent:?} exceeds {limit:?}: {source}");
}

#[test]
fn a_short_circuit_never_searches_the_skipped_branch() {
    // Calls grow as 2^n and 3^n when both operands always run.
    stays_near_the_general_emitter(
        "let reach = |x, y, n| {
           if x == n && y == n { 1 } else if x > n || y > n { 0 }
           else if reach(x + 1, y, n) == 1 || reach(x, y + 1, n) == 1 { 1 } else { 0 } }
         reach(0, 0, 60)",
        "1",
    );
    stays_near_the_general_emitter(
        "let f = |n| if n == 0 { 0 } else {
           if f(n-1) == 0 || f(n-1) == 1 || f(n-1) == 2 { 0 } else { 1 } }
         let g = |n| if n == 0 { 0 } else {
           if g(n-1) == 1 && g(n-1) == 0 { 1 } else { 0 } }
         f(40) + g(40)",
        "0",
    );
}

#[test]
fn a_failed_guard_resumes_the_loop_where_it_stopped() {
    // Restarting from the first iteration costs n^2 / 2 steps.
    for (source, value) in [
        (
            "let go = |i, n, acc| if i > n { acc } else { go(i + 1, n, acc + i * i * i) }
             go(1, 200000, 0)",
            "400004000010000000000",
        ),
        (
            "let go = |i, n| if i == n { 1 / 0 } else { go(i + 1, n) }; go(0, 200000)",
            "ZeroDivision",
        ),
        (
            "let gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }
             let go = |n, acc| if n == 0 { acc }
               else { go(n - 1, acc + if gcd(n, 5040) == 1 { 1 } else { 0 }) }
             go(400000, 0)",
            "91428",
        ),
    ] {
        stays_near_the_general_emitter(source, value);
    }
    // State wider than a tagged word survives the hand-over.
    let doc = run(
        "let go = |i, x, y| if i == 0 { x } else { go(i - 1, y, x + 4611686018427387903) }
        [go(1, 0, 4611686018427387903), go(5, 1, 2), go(6, 1, 2), go(4, 0.5, 1)]",
    );
    assert_eq!(
        doc["value"],
        "[4611686018427387903, 9223372036854775808, 13835058055282163710, 9223372036854776000.0]"
    );
}

#[test]
fn analysis_scales_with_the_number_of_functions() {
    use std::time::{Duration, Instant};
    let mut source = String::from("let f0 = |x| x + 1\n");
    for i in 1..1200 {
        let previous = i - 1;
        source += &format!(
            "let f{i} = |x| {{ let y = f{previous}(x) * 2; if y > 5 {{ y - {i} }} else {{ y }} }}\n"
        );
    }
    let start = Instant::now();
    compiler::compile(&source, false, true).unwrap();
    let limit = start.elapsed() * 20 + Duration::from_secs(5);
    let start = Instant::now();
    compiler::standalone(&source).unwrap();
    let spent = start.elapsed();
    assert!(spent < limit, "{spent:?} exceeds {limit:?}");
}
