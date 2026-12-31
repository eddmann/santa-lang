//! The shared conformance cases fix the words of a diagnostic. These check
//! that every route to an error agrees on them: the optimized program, the
//! general emitter, both library modes and a linked executable.
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const SANTA: &str = env!("CARGO_BIN_EXE_santa");
const CORE: &str = env!("CARGO_BIN_EXE_santa-core");

fn stderr(out: Output) -> String {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}
fn compiled(dir: &Path, input: &[&str]) -> String {
    let program = dir.join("program");
    let _ = fs::remove_file(&program);
    let status = Command::new(SANTA)
        .current_dir(dir)
        .arg("--compile")
        .arg(&program)
        .args(input)
        .status()
        .unwrap();
    assert!(status.success());
    stderr(Command::new(&program).output().unwrap())
}

#[test]
fn every_route_uses_the_same_words() {
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../stdlib/standard.santa");
    let dir = tempfile::tempdir().unwrap();
    for (source, message) in [
        (
            "map(id, 5)",
            "`map` needs a collection or sequence, but got an Integer.",
        ),
        // Partial calls and compositions with a public name of their own.
        ("first(5)", "`first` needs a sequence, but got an Integer."),
        ("list(1, 2)", "`list` takes 1 argument, but got 2."),
        (
            "let t = take(2); t(#{})",
            "`take` needs a sequence, but got a Dictionary.",
        ),
        // The call is fine, but not an item. Producer and consumer are fused.
        ("map(upper, [1])", "`map` got a value of the wrong type."),
        (
            "[1, nil] |> map(id) |> min",
            "`min` got a value of the wrong type.",
        ),
        // A sequence keeps the name of the call that made it.
        (
            "let xs = flat_map(id, 1..); size(xs)",
            "`flat_map` got a value of the wrong type.",
        ),
        (
            "scan(0, upper, 1..) |> list",
            "`upper` takes 1 argument, but got 2.",
        ),
        // A call without arguments keeps the name of a derived definition.
        (
            "list()()(5)",
            "`list` needs a collection or sequence, but got an Integer.",
        ),
        ("rest(_)(5)", "`rest` needs a sequence, but got an Integer."),
        ("repeat()(1, 2)", "`repeat` takes 1 argument, but got 2."),
        // Operators and callbacks speak for themselves.
        ("sort(<, [1, nil])", "Cannot use `<` on nil and an Integer."),
        (
            "[1] |> map(|x| lines(x))",
            "`lines` needs a String, but got an Integer.",
        ),
        // Loops that leave their native path at the failing iteration.
        (
            "1..=100 |> map(|x| if x == 90 { x + \"a\" } else { x }) |> sum",
            "Cannot use `+` on an Integer and a String.",
        ),
        (
            "let mut n = 0; 0..100 |> each |i| { n = n + i; if i == 70 { n = n + \"a\" } }",
            "Cannot use `+` on an Integer and a String.",
        ),
        (
            "let f = |n| if n == 0 { size(5) } else { f(n - 1) }; f(99)",
            "`size` needs a collection or sequence, but got an Integer.",
        ),
        // Indexed captures and private registers know their names.
        ("let f = || g(); f(); let g = || 1", "`g` has no value yet."),
        (
            "let x = 1; let f = |y| { x = y }; f(2)",
            "Cannot change `x`. Declare it with `let mut` to allow that.",
        ),
    ] {
        let run = |program: &str, key: &str, value: &Path| {
            let mut command = Command::new(program);
            stderr(
                command
                    .env(key, value)
                    .args(["-e", source])
                    .output()
                    .unwrap(),
            )
        };
        let none = Path::new("1");
        let expected = run(SANTA, "UNUSED", none);
        assert!(expected.contains(&format!("^\n{message}\n")), "{expected}");
        assert_eq!(run(SANTA, "SANTA_RUDOLPH_GENERAL", none), expected);
        assert_eq!(run(CORE, "UNUSED", none), expected);
        assert_eq!(run(CORE, "SANTA_CONFORMANCE_LIBRARY", &library), expected);
        assert_eq!(compiled(dir.path(), &["-e", source]), expected);
    }
}

#[test]
fn an_executable_carries_the_text_of_every_file() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("main.santa");
    let import = dir.path().join("typo.santa");
    fs::write(&entry, "let f = import \"./typo.santa\"\nf(1)").unwrap();
    fs::write(&import, "|total| {\n\ttotl + 1\n}").unwrap();
    let run = Command::new(SANTA)
        .current_dir(dir.path())
        .arg("main.santa")
        .output()
        .unwrap();
    let expected = "Name error in typo.santa, line 2, column 2\n\n  2 |  totl + 1\n       ^^^^\n\
        Unknown name `totl`. Did you mean `total`?\n  \
        in <lambda>, typo.santa, line 2, column 2\n  in <top-level>, line 2, column 1\n";
    assert_eq!(stderr(run), expected);
    assert_eq!(compiled(dir.path(), &["main.santa"]), expected);
}

#[test]
fn a_long_line_or_stack_is_cut() {
    let run = |source: &str| stderr(Command::new(SANTA).args(["-e", source]).output().unwrap());
    let pad = " ".repeat(200);
    assert_eq!(
        run(&format!("{pad}1/0{pad}")),
        format!(
            "ZeroDivision error at line 1, column 202\n\n  1 | ...{}1/0{}...\n{}^\nCannot divide by zero.\n",
            " ".repeat(49),
            " ".repeat(48),
            " ".repeat(59)
        )
    );
    let deep = run("let f = |n| if n == 0 { nil + 1 } else { 1 + f(n - 1) }; f(100)");
    assert!(deep.contains("\n  ... 62 more frames\n"), "{deep}");
    assert_eq!(deep.lines().count(), 5 + 20 + 1 + 20);
}
