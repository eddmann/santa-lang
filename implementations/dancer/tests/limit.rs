//! A program that needs too much memory ends in a diagnostic.
use serde_json::Value;
use std::process::Command;

fn santa(limit: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let run = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(args)
        .env("SANTA_DANCER_MEMORY", limit)
        .output()
        .unwrap();
    (
        run.status.code(),
        String::from_utf8(run.stdout).unwrap(),
        String::from_utf8(run.stderr).unwrap(),
    )
}

#[test]
fn growth_ends_in_resource() {
    // The column of the failure, unless it depends on the size of a value.
    for (source, column) in [
        ("1.. |> list", Some(5)),
        ("fold([], |xs, x| push(x, xs), 1..)", None),
        ("fold([], |xs, x| [..xs, [x]], 1..)", None),
        ("fold(#{}, |d, x| assoc(x, [x], d), 1..)", None),
        ("fold(#[], |s, x| s + #[x], 1..)", None),
        ("fold(\"\", |s, x| s + \"abc\" * 9999, 1..)", None),
        ("fold(\"x\", |s, _| s + s, 1..)", Some(20)),
        ("fold([1, 2, 3], |xs, _| xs + xs, 1..)", Some(28)),
        ("fold(1, |n, _| bit_shift_left(n, 99999999), 1..)", Some(16)),
        ("let f = memoize(|n| [n]); each(f, 1..)", None),
        ("let f = memoize(|n| f(n + 1)); f(0)", None),
        (
            "1.. |> map(|i| { let mut n = i; || { n = n + 1 } }) |> list",
            None,
        ),
        ("fold(1.., |s, i| map(_ + i, s), 1..)", None),
        ("1.. |> map(|i| i.. |> map(|j| [i, j])) |> list", None),
        ("sum(1..)", Some(1)),
        ("(1..)[-3000000000]", Some(6)),
        ("match 1.. { [..xs, 5] { xs } }", Some(13)),
        ("cycle(1..)", Some(1)),
    ] {
        let (code, out, err) = santa("64", &["-e", source]);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{source}\n{err}");
        let at = column.map_or(String::new(), |c| format!("{c}\n"));
        let start = format!("Resource error at line 1, column {at}");
        assert!(err.starts_with(&start), "{source}\n{err}");
        assert!(
            err.contains("\nThe program needs more than its 64 MiB of memory.\n"),
            "{source}\n{err}"
        );
    }
}

// Each of these grows a small value in one step, without calling back.
#[test]
fn one_large_operation_ends_in_resource() {
    for source in [
        "[0] * 60000000 |> sort(<)",
        "id(..[0] * 60000000)",
        "[\"a\"] * 60000000 + [\"b\"] * 60000000",
        "vec_add([1] * 60000000, [2] * 60000000)",
        "split(\"\", \"ab\" * 20000000)",
        "split(\",\", \",\" * 2000000)",
        "replace(\"a\", \"b\" * 100000, \"a\" * 1000000)",
        "join(\"\", [\"a\" * 1000000] * 60000000)",
        "regex_match_all(\"a\", \"a\" * 10000000)",
        "\"\" + fold(\"x\", |a, _| [a, a], 0..100)",
        "puts(fold(\"x\", |a, _| [a, a], 0..100))",
        "bit_shift_left(1, 2000000000)",
    ] {
        let (code, out, err) = santa("64", &["-e", source]);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{source}\n{err}");
        assert!(err.contains("its 64 MiB of memory"), "{source}\n{err}");
    }
}

#[test]
fn earlier_output_and_structure_survive() {
    let source = "part_one: { puts(\"kept\"); 7 }; part_two: 1.. |> list";
    let (code, out, err) = santa("64", &["-e", source]);
    assert_eq!(code, Some(2));
    assert_eq!(out, "kept\nPart one  7\n");
    assert!(
        err.starts_with("Resource error at line 1, column 46\n"),
        "{err}"
    );

    let (code, out, err) = santa("64", &["-o", "json", "-e", source]);
    assert_eq!((code, err.as_str()), (Some(2), ""));
    let error: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(error["type"], "error");
    assert_eq!(error["code"], "Resource");
    assert_eq!(error["location"]["column"], 46);
    assert_eq!(error["stack"][0]["function"], "<top-level>");

    let (code, out, err) = santa("64", &["-o", "jsonl", "-e", source]);
    assert_eq!((code, err.as_str()), (Some(2), ""));
    let lines: Vec<Value> = out
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(lines[3][0]["value"]["message"], "kept");
    assert_eq!(lines[4][0]["value"], "7");
    let last = lines.last().unwrap();
    assert_eq!(last[0]["value"], "error");
    assert_eq!(last[1]["path"], "/error");
    assert_eq!(last[1]["value"]["code"], "Resource");

    let source = "part_one: input; test: { input: 1; part_one: 1 }; \
                  test: { input: 1.. |> list; part_one: 1 }";
    let (code, out, err) = santa("64", &["-t", "-e", source]);
    assert_eq!((code, out.as_str()), (Some(2), "Test 1  passed\n"));
    assert!(
        err.starts_with("Resource error at line 1, column 70\n"),
        "{err}"
    );
}

#[test]
fn an_import_names_its_file() {
    let folder = std::env::temp_dir().join(format!("dancer-limit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let main = folder.join("main.santa");
    std::fs::write(&main, "import \"./big.santa\"").unwrap();
    std::fs::write(folder.join("big.santa"), "1;\nlist(1..)").unwrap();
    let (code, _, err) = santa("64", &[main.to_str().unwrap()]);
    std::fs::remove_dir_all(folder).unwrap();
    assert_eq!(code, Some(2));
    assert!(
        err.starts_with("Resource error in big.santa, line 2, column 1\n"),
        "{err}"
    );
}

// Slots keep their values until a collection, which used to wait for a
// thousand of them. These hold 4 GB in total and 4 MB at a time.
#[test]
fn garbage_is_collected_before_the_limit() {
    let source = "let f = |x| { let mut xs = list(0..1000000); let g = || xs; xs = push(x, g()); \
                  size(xs) }; 0..1000 |> map(f) |> sum";
    let (code, out, err) = santa("64", &["-e", source]);
    assert_eq!((code, out.as_str()), (Some(0), "1000001000\n"), "{err}");
}

// Most of the memory at the first pass is gone when the slots fill it again.
#[test]
fn garbage_is_collected_at_the_limit() {
    for live in [130_000, 150_000, 160_000, 170_000] {
        let source = format!(
            "let cell = |n| {{ let mut xs = list(map(|i| [i], 0..n)); let g = || xs; \
             xs = push(0, g()); size(xs) }}; let phase = |n| size(list(map(|i| [i], 0..n))); \
             [phase({live}), 0..60 |> map(|_| cell(20000)) |> sum]"
        );
        let (code, out, err) = santa("64", &["-e", &source]);
        let expected = format!("[{live}, 1200060]\n");
        assert_eq!((code, out), (Some(0), expected), "{err}");
    }
}
// Little garbage fits next to a large value that stays in use. A pass for each
// bit of it would take longer than the program.
#[test]
fn a_nearly_full_program_is_not_traced_again_and_again() {
    for live in (172_000..=178_000).step_by(1000) {
        let source = format!(
            "let cell = |n| {{ let mut xs = list(map(|i| [i], 0..n)); let g = || xs; \
             xs = push(0, g()); size(xs) }}; let keep = list(map(|i| [i], 0..{live})); \
             0..2000 |> map(|_| cell(100)) |> sum"
        );
        let run = Command::new(env!("CARGO_BIN_EXE_santa"))
            .args(["-e", &source])
            .env("SANTA_DANCER_MEMORY", "64")
            .env("SANTA_DANCER_STATS", "1")
            .output()
            .unwrap();
        let log = String::from_utf8(run.stderr).unwrap();
        let passes = log.split("passes=").nth(1).unwrap();
        let passes: usize = passes.split(' ').next().unwrap().parse().unwrap();
        assert!(passes < 60, "{log}");
    }
}

// A single pass over a long list of numbers boxes one at a time.
#[test]
fn numbers_stay_packed() {
    let source =
        "let xs = list(1..=10000000); [max(xs), includes?(xs, 0), fold(0, |a, x| [x], xs)]";
    let (code, out, err) = santa("192", &["-e", source]);
    assert_eq!(
        (code, out.as_str()),
        (Some(0), "[10000000, false, [10000000]]\n"),
        "{err}"
    );
}

#[test]
fn the_limit_can_be_changed() {
    let source = "size(list(map(id, 0..1000000)))";
    let (code, _, err) = santa("32", &["-e", source]);
    assert_eq!(code, Some(2));
    assert!(err.contains("its 32 MiB of memory"), "{err}");
    for limit in ["256", "", "0", "many"] {
        let (code, out, err) = santa(limit, &["-e", source]);
        assert_eq!((code, out.as_str()), (Some(0), "1000000\n"), "{err}");
    }
}
