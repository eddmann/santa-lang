use std::process::Command;

#[test]
fn version_identifies_dancer() {
    let version = env!("CARGO_PKG_VERSION");
    for format in ["text", "json", "jsonl"] {
        let result = Command::new(env!("CARGO_BIN_EXE_santa"))
            .args(["--version", "-o", format])
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        if format == "text" {
            assert_eq!(result.stdout, format!("Dancer {version}\n").as_bytes());
        } else {
            let actual: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(
                actual,
                serde_json::json!({"reindeer":"Dancer","version":version})
            );
        }
    }
}

#[test]
fn streamed_solution_error() {
    let result = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args([
            "-o",
            "jsonl",
            "-e",
            r#"part_one: 8; part_two: {puts("here"); 1/0}"#,
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    let out = String::from_utf8(result.stdout).unwrap();
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(lines[0]["status"], "pending");
    assert_eq!(lines[1][0]["value"], "running");
    assert_eq!(lines[2][0]["path"], "/part_one/status");
    assert_eq!(lines[3][0]["value"], "8");
    assert_eq!(lines[4][0]["path"], "/part_two/status");
    assert_eq!(lines[5][0]["value"]["message"], "here");
    assert_eq!(lines[6][1]["value"]["code"], "ZeroDivision");
}
#[test]
fn usage_stays_on_stderr() {
    let result = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-s"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(!result.stderr.is_empty());
}

#[test]
fn core_source_bypasses_library_shortcuts_even_for_identical_bytes() {
    for source in [true, false] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_santa-core"));
        cmd.env_remove("SANTA_CONFORMANCE_LIBRARY");
        if source {
            cmd.env("SANTA_CONFORMANCE_LIBRARY", "../../stdlib/standard.santa");
        }
        let result = cmd
            .env("SANTA_DANCER_FAST", "1")
            .env("SANTA_DANCER_STATS", "1")
            .args(["-e", "sum([1, 2, 3])"])
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"6\n");
        let stats = String::from_utf8(result.stderr).unwrap();
        let shortcuts: usize = stats
            .split_whitespace()
            .find_map(|s| s.strip_prefix("library_shortcuts="))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(shortcuts == 0, source, "{stats}");
    }
}

#[test]
fn a_module_has_one_identity_from_any_directory() {
    let root = std::env::temp_dir().join(format!("dancer-imports-{}", std::process::id()));
    let folder = root.join("y");
    std::fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    write("m.santa", "let mut n = 0; || { n = n + 1; n }");
    write(
        "main.santa",
        "let a = import \"./m.santa\"; let b = import \"../y/m.santa\"; [a(), b(), a == b]",
    );
    write("cycle.santa", "1; import \"../y/cycle.santa\"");
    write("bad.santa", "let f = |x| 1 / x; f(0)");
    write("use.santa", "import \"../y/bad.santa\"");
    let run = |dir: &std::path::Path, args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_santa"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    assert_eq!(run(&folder, &["main.santa"]).0, "[1, 2, true]\n");
    assert_eq!(run(&root, &["y/main.santa"]).0, "[1, 2, true]\n");
    assert!(run(&folder, &["cycle.santa"])
        .1
        .starts_with("Import error in cycle.santa, line 1, column 4\n"));
    let text = run(&folder, &["use.santa"]).1;
    assert_eq!(
        text,
        "ZeroDivision error in bad.santa, line 1, column 15

  1 | let f = |x| 1 / x; f(0)
                    ^
Cannot divide by zero.
  in f, bad.santa, line 1, column 15
  in <top-level>, bad.santa, line 1, column 20
"
    );
    let json: serde_json::Value =
        serde_json::from_str(&run(&folder, &["-o", "json", "use.santa"]).0).unwrap();
    assert_eq!(json["location"]["file"], "bad.santa");
    assert_eq!(json["stack"][0]["file"], "bad.santa");
    assert_eq!(json["stack"][1]["file"], "bad.santa");
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_closed_or_full_output_ends_the_run() {
    use std::{io::Read, process::Stdio};
    for format in ["text", "jsonl"] {
        let mut run = Command::new(env!("CARGO_BIN_EXE_santa"))
            .args(["-o", format, "-e", "each(puts, 1..)"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut start = [0; 2];
        run.stdout.take().unwrap().read_exact(&mut start).unwrap();
        let result = run.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stderr.is_empty());
    }
    if let Ok(full) = std::fs::File::create("/dev/full") {
        let result = Command::new(env!("CARGO_BIN_EXE_santa"))
            .args(["-o", "json", "-e", "1"])
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(String::from_utf8(result.stderr).unwrap().lines().count(), 1);
    }
}

#[test]
fn limited_address_space_is_shared_with_the_stack() {
    for (kib, source, status, expected) in [
        ("250000", "1 + 1", 0, "2"),
        (
            "250000",
            "let f = |n| if n == 0 { 0 } else { 1 + f(n - 1) }; f(1024)",
            0,
            "1024",
        ),
        (
            "250000",
            "let f = |n| 1 + f(n + 1); f(0)",
            2,
            "Resource error",
        ),
    ] {
        let out = Command::new("sh")
            .args(["-c", "ulimit -v $1; shift; exec \"$@\"", "sh", kib])
            .args([env!("CARGO_BIN_EXE_santa"), "-e", source])
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(status), "{kib} {text}");
        assert!(text.starts_with(expected), "{kib} {text}");
    }
}
