//! Exhausted limits are Santa errors, and depth of data alone is no limit.
use serde_json::Value;
use std::{path::Path, process::Command, time::Duration, time::Instant};

fn run(source: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", source])
        .output()
        .unwrap();
    answer(source, out)
}
fn answer(source: &str, out: std::process::Output) -> String {
    let doc: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{source}: {}", String::from_utf8_lossy(&out.stderr)));
    let field = if doc["type"] == "error" {
        "code"
    } else {
        "value"
    };
    doc[field].as_str().unwrap().to_owned()
}

#[test]
fn deep_values_can_be_compared_displayed_hashed_and_released() {
    for (source, value) in [
        ("let f = |n| fold(nil, |a, x| [x, a], 1..=n); let a = f(500000); [a == f(500000), a == f(499999), size(\"\" + a)]", "[true, false, 4888898]"),
        ("let f = |n| fold([], |a, x| [a], 1..=n); let a = f(300000); [size(#[a, f(300000), f(299999)]), #[a][a] == a]", "[2, true]"),
        ("let f = |z| fold(z, |a, x| #{1: a}, 1..=300000); [f(1) == f(1), f(1) == f(2), size(\"\" + f(1))]", "[true, false, 1800001]"),
        ("let m = memoize(|x| size(x)); let x = fold(nil, |a, x| [x, a], 1..=100000); [m(x), m(x)]", "[2, 2]"),
        ("let wide = |a, x| [a] + [\"x\"] * 20; let f = || fold([], wide, 1..=200000); f() == f()", "true"),
        ("let x = fold(nil, |a, x| [x, a], 1..=3000000); x[0]", "3000000"),
        ("let f = fold(id, |f, i| |x| f(x), 1..=500000); let g = fold(id, |f, i| f >> id, 1..=500000); 1", "1"),
        ("let s = fold(1.., |s, i| map(id, s), 1..=500000); 1", "1"),
        ("let s = fold(nil, |s, i| map(|x| s, 1..), 1..=500000); 1", "1"),
    ] {
        assert_eq!(run(source), value, "{source}");
    }
}

#[test]
fn display_and_replacement_keep_their_order() {
    let source = r#"let x = fold(0, |a, x| [a, #[x, "k"], #{x: a, "b": [nil, 1.5]}, []], 1..=2)
        ["" + x, "" + #[], "" + #{}, "" + [[]], [1..3, 1.., id]]"#;
    assert_eq!(
        run(source),
        r##"["[[0, #[1, \"k\"], #{1: 0, \"b\": [nil, 1.5]}, []], #[2, \"k\"], #{2: [0, #[1, \"k\"], #{1: 0, \"b\": [nil, 1.5]}, []], \"b\": [nil, 1.5]}, []]", "#[]", "#{}", "[[]]", [1..3, 1.., <Function>]]"##
    );
}

#[test]
fn runaway_work_reports_a_resource_error() {
    for source in [
        "let f = |n| 1 + f(n + 1); f(0)",
        "let f = |x| [f(x)]; f(0)",
        "fold(id, |f, i| f >> id, 1..=100000)(1)",
        "fold(1.., |s, i| map(id, s), 1..=100000)[0]",
        "fold(#[], |a, x| (#[a]), 1..=100000)",
        "bit_shift_left(1, 1000000000000000000000000000000)",
        "bit_shift_left(-3, 100000000)",
        "let square = |n, x| if n == 0 { x } else { square(n - 1, x * x) }; square(100, 7) > 0",
        "let double = |n, x| if n == 0 { x } else { double(n - 1, x + x) }; double(60, \"ab\") == \"\"",
    ] {
        assert_eq!(run(source), "Resource", "{source}");
    }
    assert_eq!(
        run("bit_shift_left(0, 1000000000000000000000000000000)"),
        "0"
    );
    assert_eq!(
        run("bit_shift_right(bit_shift_left(5, 16777216), 16777216)"),
        "5"
    );
    // The compiled definition, without a native replacement, stops as well.
    let source = "bit_shift_left(1, 1000000000000000000000000000000)";
    let out = Command::new(env!("CARGO_BIN_EXE_santa-core"))
        .env(
            "SANTA_CONFORMANCE_LIBRARY",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../stdlib/standard.santa"),
        )
        .args(["-o", "json", "-e", source])
        .output()
        .unwrap();
    assert_eq!(answer(source, out), "Resource");
}

#[test]
fn deep_data_fits_beside_the_deepest_calls() {
    // Sets nested to their limit, with lists in between, at full call depth.
    let source = "let deep = || fold(#[], |a, x| (#[fold(a, |b, y| [b, y], 1..=40)]), 1..=950)
        let a = deep(); let b = deep()
        let down = |n| if n == 0 { [a == b, size(#[a, b]), size(\"\" + a) > 0] }
          else { let r = [down(n - 1)]; r[0] }
        down(1300)";
    assert_eq!(run(source), "[true, 1, true]");
}

#[test]
fn a_breakable_call_in_tail_position_keeps_the_stack_flat() {
    for (source, value) in [
        (
            "let f = |n| if n == 0 { 7 } else { breakable(|| f(n - 1)) }; f(100000)",
            "7",
        ),
        (
            "let f = |n| if n == 0 { break 9 } else { breakable(|| f(n - 1)) }; [f(100000)]",
            "[9]",
        ),
        // A Break crosses a memo call unless that call has its own handler.
        (
            "let mut c = 0; let m = memoize(|n| { c = c + 1; break n })
             let g = memoize(|n| { c = c + 100; breakable(|| m(n)) })
             [g(1), g(1), c, breakable(|| m(1)), c]",
            "[1, 1, 101, 1, 102]",
        ),
        (
            "[breakable(|x| x)(3), breakable(|| [breakable(|| { break 1 }), 2])]",
            "[3, [1, 2]]",
        ),
        ("breakable(3)", "Type"),
        ("[breakable(|| 1), { break 2 }]", "Control"),
    ] {
        assert_eq!(run(source), value, "{source}");
    }
}

#[test]
fn reclaiming_a_cell_does_not_visit_older_data() {
    // The captured cell makes each call a collection. It used to trace all of
    // the program's Lists, Dictionaries and memo tables every time.
    for body in [
        "let mut big = list(map(|i| [i, \"x\"], 0..50000))
         let step = |i| { let MUT c = 0; let g = || c; g(); big = assoc(i, [i, \"y\"], big); nil }
         0..10000 |> each |i| { step(i) }; size(big)",
        "let step = |acc, i| { let MUT c = i; let g = || c; assoc(i, [\"a\", g()], acc) }
         size(fold(#{}, step, 0..40000)) + 10000",
        "let make = |n| { let MUT c = n; || c }
         let keep = list(map(make, 0..20000)); let old = list(map(|f| [f], keep))
         let step = |i| { let MUT c = i; let g = || c; let r = [old, g()]; r }
         0..20000 |> each |i| { step(i) }; size(old) + 30000",
    ] {
        let measure = |cell: &str| {
            let start = Instant::now();
            assert_eq!(run(&body.replace("MUT", cell)), "50000");
            start.elapsed()
        };
        let limit = measure("") * 10 + Duration::from_secs(5);
        let spent = measure("mut");
        assert!(spent < limit, "{spent:?} exceeds {limit:?}: {body}");
    }
}

#[test]
fn prepending_does_not_copy_the_list() {
    let build = |n: usize, step: &str| {
        let start = Instant::now();
        let source = format!("let xs = fold([], |a, x| {step}, 0..{n}); [size(xs), xs[0], xs[-1]]");
        (run(&source), start.elapsed())
    };
    let limit = build(100000, "a + [x]").1 * 10 + Duration::from_secs(5);
    for step in ["[x] + a", "[x, ..a]"] {
        let (value, spent) = build(100000, step);
        assert_eq!(value, "[100000, 99999, 0]");
        assert!(spent < limit, "{spent:?} exceeds {limit:?}: {step}");
    }
    // Growth in front crosses every storage form and leaves aliases alone.
    let source = r#"let items = [|i| i, |i| [i, i], |i| "s" + i, |i| if i % 50 == 0 { [i] } else { i }]
        items |> all?(|f| {
          let grow = |n| fold([], |a, i| [f(i)] + a, 0..n)
          let old = grow(300); let kept = old[0..]
          let more = [nil, f(7)] + old[5..290] + [f(1)]
          let plain = 0..300 |> map(|i| f(299 - i)) |> list
          old == plain && kept == plain && more[2..-1] == plain[5..290] &&
            size(#[old, plain]) == 1 && more[0] == nil && assoc(0, "z", old)[1..] == plain[1..]
        })"#;
    assert_eq!(run(source), "true");
}
