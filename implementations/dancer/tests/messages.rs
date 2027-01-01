//! The shared conformance cases fix the words of a diagnostic. These check that
//! the native library and its Santa source agree on them, and the layout.
use santa_dancer::{Core, Error, STANDARD};

fn failure(source: &str, library: &[u8]) -> Error {
    Core::compile(source.as_bytes())
        .and_then(|core| core.eval_with_library(library))
        .expect_err(source)
}

#[test]
fn both_libraries_blame_the_call() {
    let santa = [STANDARD, b"\n"].concat();
    for (source, message) in [
        (
            "map(id, 5)",
            "`map` needs a collection or sequence, but got an Integer.",
        ),
        ("map(5, 1..)", "`map` needs a function, but got an Integer."),
        // Defined as compositions and partial calls of other functions.
        ("first(5)", "`first` needs a sequence, but got an Integer."),
        ("rest(nil)", "`rest` needs a sequence, but got nil."),
        ("dict([1])", "`dict` got a value of the wrong shape."),
        ("list(1, 2)", "`list` takes 1 argument, but got 2."),
        (
            "let t = take(2); t(#{})",
            "`take` needs a sequence, but got a Dictionary.",
        ),
        (
            "memoize(take(2))(5)",
            "`take` needs a sequence, but got an Integer.",
        ),
        // The arguments of the call are fine, but not an item.
        ("map(upper, [1])", "`map` got a value of the wrong type."),
        ("min([1, nil])", "`min` got a value of the wrong type."),
        // A sequence keeps the name of the call that made it.
        (
            "map(upper, 1..) |> list",
            "`map` got a value of the wrong type.",
        ),
        (
            "iterate(upper, 1) |> take(3)",
            "`iterate` got a value of the wrong type.",
        ),
        (
            "let s = unfold(1, |x| 5); size(s)",
            "`unfold` got a value of the wrong shape.",
        ),
        (
            "let f = |x| map(x, 1..); f(5)",
            "`map` needs a function, but got an Integer.",
        ),
        // An operator or callback speaks for itself.
        ("sort(<, [1, nil])", "Cannot use `<` on nil and an Integer."),
        (
            "map(|x| x + nil, [1])",
            "Cannot use `+` on an Integer and nil.",
        ),
        (
            "map(|x| lines(x), [1])",
            "`lines` needs a String, but got an Integer.",
        ),
        (
            "map(|| 1, [1])",
            "This function takes no arguments, but got 1.",
        ),
        (
            "breakable(5)",
            "`breakable` needs a function, but got an Integer.",
        ),
        ("require(false, \"Hash\")", "A `require` check failed."),
        (
            "require(true, \"Nope\")",
            "`require` got a value out of range.",
        ),
    ] {
        for library in [STANDARD, &santa] {
            assert_eq!(failure(source, library).message(), message, "{source}");
        }
    }
    // More arguments than a call records in full.
    let source = format!("zip({}5, [1])", "[1], ".repeat(20));
    let message = "`zip` needs a sequence, but got an Integer.";
    assert_eq!(failure(&source, STANDARD).message(), message);
}

#[test]
fn similar_names() {
    for (source, message) in [
        (
            "let #{total: t} = #{}; totle",
            "Unknown name `totle`. Did you mean `total`?",
        ),
        ("abcd; let ab = 1; let abcdef = 2", "Unknown name `abcd`."),
        ("red(1)", "Unknown name `red`. Did you mean `read`?"),
        (
            "let x = [1, 2]; x |> sizes",
            "Unknown name `sizes`. Did you mean `size`?",
        ),
    ] {
        assert_eq!(failure(source, STANDARD).message(), message, "{source}");
    }
}

#[test]
fn a_report_shows_the_source_line() {
    let report = |source: &str| failure(source, STANDARD).report(None);
    assert_eq!(
        report("nil\r\n\tnil + \"é\""),
        "Type error at line 2, column 6\n\n  2 |  nil + \"é\"\n           ^\n\
         Cannot use `+` on nil and a String.\n"
    );
    assert_eq!(
        report("1 \"a\nb\""),
        "Syntax error at line 1, column 3\n\n  1 | 1 \"a\n        ^^\n\
         Did not expect `\"a` here.\n"
    );
    // A character that starts no token, right after each kind of line end.
    for end in ["\n", "\r", "\r\n"] {
        assert_eq!(
            report(&format!("1{end}$ 2{end}3")),
            "Syntax error at line 2, column 1\n\n  2 | $ 2\n      ^\nDid not expect `$` here.\n"
        );
    }
    let blank = |n| " ".repeat(n);
    assert_eq!(
        report(&format!("{}1/0{}", blank(200), blank(200))),
        format!(
            "ZeroDivision error at line 1, column 202\n\n  1 | ...{}1/0{}...\n{}^\n\
             Cannot divide by zero.\n",
            blank(49),
            blank(48),
            blank(59)
        )
    );
    let error = Core::compile(b"1\nx=\xc3").err().unwrap();
    assert_eq!(
        error.report(Some("day.santa")),
        "Syntax error in day.santa, line 2, column 3\n\nThe program is not valid UTF-8.\n"
    );
    let deep = report("let f = |n| 1 + if n == 0 { nil + 1 } else { f(n - 1) }; f(99)");
    assert!(deep.contains("\n  ... 61 more frames\n"), "{deep}");
    assert_eq!(deep.lines().count(), 46);
}
