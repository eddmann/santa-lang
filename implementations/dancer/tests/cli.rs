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
