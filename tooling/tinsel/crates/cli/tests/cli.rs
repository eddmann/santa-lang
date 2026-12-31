use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

fn run(dir: &Path, args: &[&str], input: &[u8], status: i32) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tinsel"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    cmd.stdin.take().unwrap().write_all(input).unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(status), "{args:?} {out:?}");
    if status != 2 {
        assert!(out.stderr.is_empty())
    } else {
        assert!(!out.stderr.is_empty())
    }
    out
}
#[test]
fn stdin_and_usage() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    assert_eq!(run(d, &[], b"1+1", 0).stdout, b"1 + 1\n");
    assert_eq!(
        run(d, &[], b"read(\"aoc://2020/1\");puts(2);1..", 0).stdout,
        b"read(\"aoc://2020/1\")\nputs(2)\n1..\n"
    );
    assert!(run(d, &[], b"\xff", 2).stdout.is_empty());
    assert!(run(d, &[], b"1; let x =", 2).stdout.is_empty());
    assert_eq!(
        run(d, &["--version"], b"", 0).stdout,
        format!("tinsel {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    assert!(String::from_utf8(run(d, &["--help"], b"", 0).stdout)
        .unwrap()
        .contains("--write"));
    for args in [
        &["--check"][..],
        &["--help", "x"],
        &["--write", "--check", "."],
        &["--check", "--check", "."],
        &["x", "y"],
        &["--"],
        &["--foo"],
        &["."],
        &["missing"],
    ] {
        assert!(run(d, args, b"", 2).stdout.is_empty())
    }
}
#[test]
fn print_check_and_write() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    let p = d.join("-file");
    fs::write(&p, "let a=1").unwrap();
    assert_eq!(run(d, &["--", "-file"], b"", 0).stdout, b"let a = 1\n");
    assert_eq!(
        run(d, &["--check", "--", "-file"], b"", 1).stdout,
        b"-file\n"
    );
    assert_eq!(fs::read(&p).unwrap(), b"let a=1");
    assert!(run(d, &["--write", "--", "-file"], b"", 0)
        .stdout
        .is_empty());
    assert_eq!(fs::read(&p).unwrap(), b"let a = 1\n");
    let modified = p.metadata().unwrap().modified().unwrap();
    run(d, &["--write", "--", "-file"], b"", 0);
    assert_eq!(p.metadata().unwrap().modified().unwrap(), modified);
    assert!(run(d, &["--check", "--", "-file"], b"", 0)
        .stdout
        .is_empty());
}
#[test]
fn unified_diff() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("a"), "1+2").unwrap();
    assert_eq!(
        run(d, &["--diff", "a"], b"", 1).stdout,
        b"--- a\n+++ a\n@@ -1 +1 @@\n-1+2\n\\ No newline at end of file\n+1 + 2\n"
    );
    fs::write(d.join("a"), "").unwrap();
    assert_eq!(
        run(d, &["--diff", "a"], b"", 1).stdout,
        b"--- a\n+++ a\n@@ -0,0 +1 @@\n+\n"
    );
    let bytes = b"0+0\n1\n2\n3\n4\n5\n6\n7\n8+8\n";
    fs::write(d.join("a"), bytes).unwrap();
    assert_eq!(run(d,&["--diff","a"],b"",1).stdout,
      b"--- a\n+++ a\n@@ -1,4 +1,4 @@\n-0+0\n+0 + 0\n 1\n 2\n 3\n@@ -6,4 +6,4 @@\n 5\n 6\n 7\n-8+8\n+8 + 8\n");
    assert_eq!(fs::read(d.join("a")).unwrap(), bytes);
    run(d, &["--write", "a"], b"", 0);
    assert!(run(d, &["--diff", "a"], b"", 0).stdout.is_empty())
}
#[test]
fn trees_and_per_file_failure() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    fs::create_dir(d.join(".hidden")).unwrap();
    run(d, &["--check", "."], b"", 0);
    for name in [
        "z.santa",
        "a.santa",
        ".hidden/q.santa",
        "skip.SANTA",
        "skip.txt",
    ] {
        fs::write(d.join(name), "1+1").unwrap()
    }
    assert_eq!(
        run(d, &["--check", "."], b"", 1).stdout,
        b".hidden/q.santa\na.santa\nz.santa\n"
    );
    fs::write(d.join("bad.santa"), b"1\nlet =").unwrap();
    fs::write(d.join("bytes.santa"), b"\xff").unwrap();
    let check = run(d, &["--check", "."], b"", 2);
    assert_eq!(check.stdout, b".hidden/q.santa\na.santa\nz.santa\n");
    assert!(String::from_utf8(check.stderr)
        .unwrap()
        .contains("bad.santa: 2:5:"));
    run(d, &["--write", "."], b"", 2);
    assert_eq!(fs::read(d.join("bad.santa")).unwrap(), b"1\nlet =");
    assert_eq!(fs::read(d.join("bytes.santa")).unwrap(), b"\xff");
    assert_eq!(fs::read(d.join(".hidden/q.santa")).unwrap(), b"1 + 1\n");
    assert_eq!(fs::read(d.join("z.santa")).unwrap(), b"1 + 1\n");
    assert_eq!(fs::read(d.join("skip.SANTA")).unwrap(), b"1+1");
    assert_eq!(fs::read(d.join("skip.txt")).unwrap(), b"1+1");
    assert_eq!(fs::read_dir(d).unwrap().count(), 7);
}
#[cfg(unix)]
#[test]
fn permissions_symlinks_and_escaped_names() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempdir().unwrap();
    let d = dir.path();
    let file = d.join("line\nfeed.santa");
    fs::write(&file, "1+2").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
    symlink(&file, d.join("link.santa")).unwrap();
    symlink(".", d.join("loop")).unwrap();
    run(d, &["--write", "link.santa"], b"", 2);
    assert_eq!(
        run(d, &["--check", "."], b"", 1).stdout,
        b"line\\nfeed.santa\n"
    );
    run(d, &["--write", "."], b"", 0);
    assert!(d.join("link.santa").is_symlink());
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o750);
}

#[cfg(unix)]
#[test]
fn write_keeps_what_a_rename_would_lose() {
    use std::os::unix::fs::{chown, MetadataExt, PermissionsExt};
    let dir = tempdir().unwrap();
    let d = dir.path();
    let refused = |name: &str, reason: &str| {
        let out = run(d, &["--write", name], b"", 2);
        assert!(String::from_utf8(out.stderr).unwrap().contains(reason));
        assert_eq!(fs::read(d.join(name)).unwrap(), b"1+2");
    };
    let locked = d.join("locked.santa");
    fs::write(&locked, "1+2").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    refused("locked.santa", "read-only");
    fs::write(d.join("one.santa"), "1+2").unwrap();
    fs::hard_link(d.join("one.santa"), d.join("two.santa")).unwrap();
    refused("one.santa", "hard links");
    assert_eq!(fs::read(d.join("two.santa")).unwrap(), b"1+2");
    // Only root can give a file away to test this.
    let owned = d.join("owned.santa");
    fs::write(&owned, "1+2").unwrap();
    fs::set_permissions(&owned, fs::Permissions::from_mode(0o2755)).unwrap();
    if chown(&owned, Some(1234), Some(2345)).is_ok() {
        fs::set_permissions(&owned, fs::Permissions::from_mode(0o2755)).unwrap();
        run(d, &["--write", "owned.santa"], b"", 0);
        let meta = owned.metadata().unwrap();
        assert_eq!((meta.uid(), meta.gid()), (1234, 2345));
        assert_eq!(meta.mode() & 0o7777, 0o2755);
    }
    // Nothing temporary is left behind.
    assert_eq!(fs::read_dir(d).unwrap().count(), 4);
}

#[test]
fn commands_share_syntax_but_have_distinct_check_modes() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("valid.santa"), "let x=1").unwrap();
    assert_eq!(
        run(d, &["fmt", "--check", "valid.santa"], b"", 1).stdout,
        b"valid.santa\n"
    );
    assert!(run(d, &["check", "valid.santa"], b"", 0).stderr.is_empty());
    assert_eq!(run(d, &["fmt"], b"let x=1", 0).stdout, b"let x = 1\n");
    let report = run(d, &["check", "--types", "--json"], b"let x=1", 0);
    let json: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(json["files"][0]["types"][0]["message"], "x  Integer");
    let bad = run(d, &["check", "--json", "-e", "chunk(0, [])"], b"", 1);
    let json: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(json["files"][0]["diagnostics"][0]["code"], "Domain");
    for name in ["fmt", "check"] {
        fs::write(d.join(name), "1+2").unwrap();
        assert_eq!(run(d, &["fmt", "--", name], b"", 0).stdout, b"1 + 2\n");
    }
}

#[test]
fn one_unreadable_file_does_not_hide_the_others() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("a.santa"), b"1\n\"\xe9\"").unwrap();
    fs::write(d.join("b.santa"), "nil + 1").unwrap();
    let out = run(d, &["check", "--json", "."], b"", 1).stdout;
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["checked"], 2);
    let first = &json["files"][0]["diagnostics"][0];
    assert_eq!(first["code"], "Syntax");
    assert_eq!((&first["line"], &first["column"]), (&2.into(), &2.into()));
    assert_eq!(json["files"][1]["diagnostics"][0]["code"], "Type");
    // Reading a folder like this fails even for root, unlike one without
    // permission to read.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bad = d.join("sub");
        fs::create_dir(&bad).unwrap();
        fs::write(bad.join(std::ffi::OsStr::from_bytes(b"\xff.santa")), "1").unwrap();
        let out = run(d, &["check", "--json", ".", "missing"], b"", 2);
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            (&json["checked"], &json["diagnostics"]),
            (&2.into(), &2.into())
        );
        let text = String::from_utf8(out.stderr).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.contains("missing: "), "{text}");
    }
    let out = run(d, &["check", "--json"], b"\xff", 1).stdout;
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["files"][0]["path"], "<stdin>");
}

// A full device fails like a closed pipe, without depending on timing.
#[cfg(target_os = "linux")]
#[test]
fn a_failed_output_ends_the_run_quietly() {
    let dir = tempdir().unwrap();
    let d = dir.path();
    for i in 0..20 {
        fs::write(d.join(format!("{i}.santa")), "let x=1").unwrap();
    }
    for args in [
        &["--help"][..],
        &["fmt", "--help"],
        &["check", "--help"],
        &["check", "--types", "."],
        &["check", "--json", "."],
        &["fmt", "--check", "."],
        &["fmt", "--diff", "."],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_tinsel"))
            .current_dir(d)
            .args(args)
            .stdout(fs::File::create("/dev/full").unwrap())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let text = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?} {text}");
        assert_eq!(text.lines().count(), 1, "{args:?} {text}");
    }
}
