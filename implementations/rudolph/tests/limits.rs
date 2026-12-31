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

/// A recursion `f(i)` that ends at `f(last)`, with this many lines of locals.
fn large(lines: usize, last: i64) -> String {
    let line = |i| format!("  let a{i} = n * {i} + k - {i} / 3\n");
    let body: String = (0..lines).map(line).collect();
    format!("let f = |n, k| {{\n{body}  if n == {last} {{ a0 }} else {{ 1 + f(n + 1, k) }}\n}}\nf(1, 1)")
}

#[test]
fn a_large_function_meets_its_limit_before_the_stack_ends() {
    let dir = tempfile::tempdir().unwrap();
    // The native frame grows with the body. The last one needs more stack for
    // 4,096 calls than there is.
    for (lines, last, value, compile) in [
        (120, 0, "Resource", true),
        (1000, 0, "Resource", false),
        (4000, 0, "Resource", false),
        (200, 4000, "4000", true),
        (3000, 1024, "1024", false),
    ] {
        let source = large(lines, last);
        let file = dir.path().join("large.santa");
        std::fs::write(&file, &source).unwrap();
        let santa = env!("CARGO_BIN_EXE_santa");
        let mut commands = vec![Command::new(santa)];
        commands[0].args(["-o", "json"]).arg(&file);
        if compile {
            let exe = dir.path().join(format!("large{lines}"));
            let mut build = Command::new(santa);
            build.arg("--compile").args([&exe, &file]);
            assert!(build.status().unwrap().success());
            commands.push(Command::new(&exe));
            commands[1].args(["-o", "json"]);
        }
        for mut command in commands {
            let out = command.output().unwrap();
            assert_eq!(answer(&format!("{lines} lines"), out), value);
        }
    }
}

#[test]
fn comparing_nested_sets_fits_below_the_last_call() {
    // Lists between the Sets make a comparison recurse natively. Run it at the
    // last levels that still have room on the stack.
    let line = |i| format!("  let a{i} = n * {i} + k - {i} / 3\n");
    let body: String = (0..3000).map(line).collect();
    let program = |check: &str| {
        format!(
            "let deep = |w| fold(#[], |a, x| (#[fold(a, |b, y| [b, y], 1..=w)]), 1..=990)
             let a = deep(31); let b = deep(31); let c = deep(40); let d = deep(40)
             let f = |n, k| {{\n{body}  {check}\n  1 + f(n + 1, k)\n}}
             f(1, 1)"
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("deep.santa");
    let run = |check: &str| {
        std::fs::write(&file, program(check)).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_santa"))
            .args(["-o", "jsonl"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{check}");
        String::from_utf8(out.stdout).unwrap()
    };
    let calls = run("puts(\"\")").matches("\"message\":\"\"").count();
    assert!((1024..4096).contains(&calls), "{calls}");
    let output = run(&format!(
        "if n > {} {{ puts(a == b, c == d, size(#[a, b]), #[c] == #[d], \"\" + a == \"\" + b) }}",
        calls - 8
    ));
    // The larger frame may cost the last few levels.
    let compared = output.matches("true true 1 true true").count();
    assert!((1..8).contains(&compared), "{compared} {output}");
}

#[test]
fn user_calls_nest_however_they_are_made() {
    // §7.2 asks for 1,024. Each level here is one call of `f`, and some
    // levels also call a lambda.
    for body in [
        "f(n - 1)",
        "([n - 1] |> map(f))[0]",
        "([f, f] |> sort(|g, h| { f(n - 1); false }) |> size) * 0 + n - 1",
        "fold(0, |a, x| f(x), [n - 1])",
        "(map(f, seq([0, n - 1])) |> skip(1) |> limit(1) |> first)",
        "(iterate(f, n - 1) |> second)",
        "(zip(map(f, seq([n - 1])), 0..) |> first)[0]",
        "(chunk(2, map(f, seq([n - 1]))) |> first)[0]",
        "(by(1, map(f, seq([n - 1]))) |> first)",
        "(scan(0, |a, x| f(x), seq([n - 1])) |> second)",
        "(seq([n - 1]) |> map(f) |> filter(|_| true) |> map(id) |> filter_map(id) |> flat_map(|x| [x]) |> map(id) |> limit(1) |> skip(0) |> map(id) |> first)",
        "(id >> f >> id)(n - 1)",
        "g(n - 1)",
        "(id >> g >> id)(n - 1)",
        "fold(0, |a, h| h(n - 1), [g, f])",
        "((|a, b, c| f(b))(1, _, 3))(n - 1)",
        "(unfold(n - 1, |x| [f(x), x]) |> first)",
        "(match [n - 1] |> seq |> map(f) { [x, ..rest] { x } })",
    ] {
        let source = format!(
            "let f = |n| if n == 0 {{ 0 }} else {{ 1 + {body} }}
             let g = memoize(|n| if n == 0 {{ 0 }} else {{ 1 + {body} }}); f(1023)"
        );
        assert_eq!(run(&source), "1023", "{body}");
    }
    for (last, value) in [("4095", "[4095]"), ("4096", "Resource")] {
        let source = format!("let f = |n| if n == 0 {{ 0 }} else {{ 1 + f(n - 1) }}; [f({last})]");
        assert_eq!(run(&source), value);
    }
}

#[test]
fn chains_of_lazy_stages_are_limited_by_memory_alone() {
    for (source, value) in [
        ("let mut s = 1..; 0..500000 |> each(|i| { s = map(_ + 1, s) }); 1", "1"),
        ("let mut s = 1..; 0..500000 |> each(|i| { let mut c = i; s = map(|x| { c = c + x; c }, s) }); 1", "1"),
        ("fold(1.., |s, i| map(id, s), 1..=100000)[0]", "1"),
        ("fold(id, |f, i| f >> id, 1..=100000)(1)", "1"),
        ("fold(id, |f, i| id >> f, 1..=100000)(1)", "1"),
        ("fold(id, |f, i| memoize(f), 1..=100000)(1)", "1"),
        ("let mut f = id; 0..100000 |> each(|i| { let g = f; let mut c = i; f = |x| { c = x; g(c) } }); 1", "1"),
    ] {
        assert_eq!(run(source), value, "{source}");
    }
}

#[test]
fn a_missed_speculation_is_not_repeated_at_every_level() {
    let fib = "let fib = |n| if n < 2 { n } else { fib(n - 1) + fib(n - 2) }\n";
    let measure = |source: &str, value: &str| {
        let start = Instant::now();
        assert_eq!(run(&format!("{fib}{source}")), value, "{source}");
        start.elapsed()
    };
    // The same work in calls that always succeed.
    let limit =
        measure("0..4000 |> map(|i| fib(18) + i) |> sum", "18334000") * 10 + Duration::from_secs(2);
    for (source, value) in [
        (
            "let f = |n| if n == 0 { 0 } else { fib(18) % 2 + f(n - 1) }; f(4000)",
            "0",
        ),
        (
            "let f = |n| if n == 0 { 1 } else { fib(18) + 3 * f(n - 1) }; f(4000) % 7",
            "2",
        ),
        // Shallow calls that succeed between the misses.
        (
            "let f = |n| if n <= 0 { 0 } else { fib(18) % 2 + f(n % 3 - 1) % 2 + f(n - 1) }; f(4000)",
            "0",
        ),
        (
            "let f = |n, k| if n == 0 { k } else { f(n - 1, k + fib(18) % 2) }; f(10000, 1)",
            "1",
        ),
    ] {
        let spent = measure(source, value);
        assert!(spent < limit, "{spent:?} exceeds {limit:?}: {source}");
    }
}

#[test]
fn removing_from_a_set_does_not_copy_it() {
    let run = |step: &str| {
        let start = Instant::now();
        let source = format!(
            "let all = set(map(|i| KEY, 0..20000))
             size(fold(all, |s, i| {step}, 0..20000))"
        );
        for key in ["i", "[i, 1]", "[i, 1, 2]", "\"k\" + i"] {
            let expected = if step == "s" { "20000" } else { "0" };
            assert_eq!(run(&source.replace("KEY", key)), expected, "{step} {key}");
        }
        start.elapsed()
    };
    let limit = run("s") * 10 + Duration::from_secs(5);
    let spent = run("s - #[KEY]");
    assert!(spent < limit, "{spent:?} exceeds {limit:?}");
}

#[test]
fn a_set_keeps_its_order_and_its_older_versions_after_a_removal() {
    // Compare with filtering, which builds each result from nothing.
    let source = r#"let same = |s, items| list(s) == items && size(s) == size(items) &&
            last(s) == items[-1] && first(s) == items[0] && "" + s == "" + set(items) &&
            s == set(reverse(items)) && all?(|x| includes?(s, x), items) &&
            all?(|[a, b]| a == b, zip(s, items)) && list(skip(3, s)) == items[3..]
        let check = |key| {
          let mut seed = 7
          let next = |n| { seed = (seed * 1103515245 + 12345) % 2147483648; seed / 65536 % n }
          let mut versions = [[#[], []]]
          1..=300 |> each(|i| {
            let [s, items] = versions[if next(4) == 0 { next(size(versions)) } else { -1 }]
            let start = next(size(items) + 1)
            let some = match next(5) {
              0 { items[start..start + 5] } 1 { items[0..start] } 2 { items[start..] }
              3 { items |> filter(|_| next(3) > 0) } _ { [key(next(500))] }
            }
            let more = 0..next(60) |> map(|_| key(next(500))) |> list
            let left = items |> filter(|x| !includes?(some, x))
            let grown = set(left + more)
            versions = versions + [[s - set(some) + set(more), list(grown)]]
          })
          versions |> all?(|[s, items]| same(s, items))
        }
        [|i| i, |i| [i % 20, i / 20], |i| [i, 0, 1], |i| "k" + i, |i| if i % 9 == 0 { #[i] } else { i }] |> map(check)"#;
    assert_eq!(run(source), "[true, true, true, true, true]");
}

#[test]
fn only_live_set_members_count_towards_the_nesting_limit() {
    for (step, expected) in [
        ("#[a, 0] - #[a]", "#[0]"),
        ("uncons(#[a, 0])[1]", "#[0]"),
        ("#[a, 0, 1, 2, 3, 4, 5, 6] - #[a]", "#[0, 1, 2, 3, 4, 5, 6]"),
        (
            "uncons(#[a, 0, 1, 2, 3, 4, 5, 6])[1]",
            "#[0, 1, 2, 3, 4, 5, 6]",
        ),
        ("#[assoc(0, 0, [a])]", "#[[0]]"),
    ] {
        let source = format!("fold(#[0], |a, _| {step}, 1..=1100)");
        assert_eq!(run(&source), expected, "{step}");
    }
    // The same limit still applies through Lists, even with shared values.
    assert_eq!(run("fold(#[], |a, _| #[[a, a]], 1..=1100)"), "Resource");
}

#[test]
fn a_range_is_summed_without_visiting_it() {
    for (source, value) in [
        ("0..1000000000000 |> sum", "499999999999500000000000"),
        ("let r = 0..1000000000000; sum(r)", "499999999999500000000000"),
        ("[sum(10..=1), sum(10..1), sum(3..3), sum(3..=3), sum(-4..=4), sum(-4..4)]", "[55, 54, 0, 3, 0, -4]"),
        (
            "let r = |a, b| [sum(a..b), sum(a..=b)]; [r(10, 1), r(3, 3), r(-4, 4), r(4611686018427387904, 4611686018427387902)]",
            "[[54, 55], [0, 3], [-4, 0], [9223372036854775807, 13835058055282163709]]",
        ),
        ("sum(-4611686018427387904..=4611686018427387903)", "-4611686018427387904"),
        ("sum(-5000000000000000000..=4999999999999999999)", "-5000000000000000000"),
        ("sum(4999999999999999999..=-5000000000000000000)", "-5000000000000000000"),
        ("sum(-5000000000000000000..5000000000000000000)", "-5000000000000000000"),
    ] {
        assert_eq!(run(source), value, "{source}");
    }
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
