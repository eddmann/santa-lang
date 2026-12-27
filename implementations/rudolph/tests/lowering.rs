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
    let source = r#"[regex_match("(a)c|(b)", "xxab"),regex_match("(a)c|(b)", "🌱ac"),regex_match_all("","🌱é")]"#;
    assert_eq!(
        run(source)["value"],
        r#"[[nil, "b"], ["a", nil], ["", "", ""]]"#
    );
}
