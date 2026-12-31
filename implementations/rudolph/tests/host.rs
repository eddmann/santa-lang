//! The process boundary: arguments, unwritable output and the module cache.
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::Path,
    process::{Command, Output, Stdio},
};

fn santa(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_santa"));
    command.args(args);
    command
}

#[test]
fn a_reader_that_leaves_stops_the_program() {
    for args in [
        &["-e", "each(|x| puts(x), 1..)"][..],
        &["-o", "jsonl", "-e", "each(|x| puts(x), 1..)"],
        &["-e", "1.. |> each |i| { [i] |> map(|x| puts(x)) }"],
    ] {
        let mut child = santa(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert!(out.stderr.is_empty(), "{out:?}");
    }
}

#[test]
fn full_output_is_one_diagnostic_line() {
    for args in [
        &["-e", "1"][..],
        &["-e", "puts(1)"],
        &["-o", "json", "-e", "1"],
        &["-o", "json", "-e", "1 +"],
        &["-o", "jsonl", "-e", "puts(1)"],
        &["-e", "part_one: 1"],
        &["-t", "-e", "part_one: 1; test: { part_one: 1 }"],
        &["--version"],
        &["--help"],
    ] {
        let full = fs::File::options().write(true).open("/dev/full").unwrap();
        let out = santa(args).stdout(full).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?} {out:?}");
        assert_eq!(out.stderr.split(|&b| b == b'\n').count(), 2, "{out:?}");
    }
}

#[test]
fn arguments_need_not_be_text() {
    let dir = tempfile::tempdir().unwrap();
    let bad = |bytes| std::ffi::OsStr::from_bytes(bytes);
    let path = dir.path().join(bad(b"bad\xff.santa"));
    fs::write(&path, "6 * 7").unwrap();
    for prefix in [&[][..], &["--"]] {
        let out = santa(prefix).arg(&path).output().unwrap();
        assert_eq!(out.stdout, b"42\n", "{out:?}");
    }
    for args in [
        &["-e".as_ref(), bad(b"\"\xff\"")][..],
        &["-o".as_ref(), bad(b"\xff")],
        &[bad(b"-\xff")],
    ] {
        let out = santa(&[]).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(out.stderr.split(|&b| b == b'\n').count(), 2, "{out:?}");
    }
}

#[test]
fn printed_text_is_not_retained() {
    // Formats that never repeat the console must not hold a million messages.
    for format in ["text", "jsonl"] {
        let script = format!(
            "ulimit -v 700000; exec '{}' -o {format} -e '1..=1000000 |> each(puts)' > /dev/null",
            env!("CARGO_BIN_EXE_santa")
        );
        let out = Command::new("sh").args(["-c", &script]).output().unwrap();
        assert!(out.status.success(), "{format} {out:?}");
    }
}

fn cached(cache: &Path, configure: impl FnOnce(&mut Command)) -> Output {
    let mut command = santa(&["-e", "20 + 22"]);
    command.env("SANTA_RUDOLPH_CACHE", cache);
    configure(&mut command);
    let out = command.output().unwrap();
    assert_eq!(out.stdout, b"42\n", "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    out
}

#[test]
fn a_damaged_cache_entry_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    cached(&cache, |_| ());
    let entry = |name: &str| {
        let entries: Vec<_> = fs::read_dir(&cache).unwrap().collect();
        assert_eq!(entries.len(), 1);
        entries[0].as_ref().unwrap().path().join(name)
    };
    let module = fs::read(entry("module.so")).unwrap();
    let identity = fs::read(entry("identity")).unwrap();
    let damage: [&dyn Fn(); 5] = [
        &|| fs::write(entry("module.so"), &module[..4096.min(module.len() / 2)]).unwrap(),
        &|| fs::write(entry("module.so"), b"").unwrap(),
        &|| fs::remove_file(entry("module.so")).unwrap(),
        &|| fs::write(entry("identity"), b"").unwrap(),
        &|| {
            let mut bytes = module.clone();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            fs::write(entry("module.so"), bytes).unwrap()
        },
    ];
    for damage in damage {
        damage();
        cached(&cache, |_| ());
        assert_eq!(fs::read(entry("identity")).unwrap(), identity);
        assert_eq!(fs::read(entry("module.so")).unwrap(), module);
    }
}

#[test]
fn the_cache_needs_neither_a_linker_nor_writable_storage() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    cached(&cache, |c| {
        c.env("CC", "/nonexistent");
    });
    cached(&cache, |c| {
        c.env("CC", "false");
    });
    cached(&cache, |c| {
        c.env("TMPDIR", "/nonexistent");
    });
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o700)).unwrap();
    cached(&cache, |_| ());
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
}

#[test]
fn limited_address_space_is_shared_with_the_stack() {
    for (kib, source, status, expected) in [
        ("1100000", "1 + 1", 0, "2"),
        (
            "1100000",
            "let f = |n| if n == 0 { 0 } else { 1 + f(n - 1) }; f(1024)",
            0,
            "1024",
        ),
        (
            "1100000",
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
