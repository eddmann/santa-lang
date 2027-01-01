use santa_runtime::compiler;
use std::{fs, process::Command};

#[test]
fn compile_every_dependency_once_even_in_unselected_arms() {
    let mut reads = vec![];
    let source = r#"let x = import "./values.santa"
        if false { import "./d/f.santa" }
        x"#;
    let llvm = compiler::compile_with_resolver(source, "app/main.santa".as_ref(), true, |path| {
        reads.push(path.to_owned());
        Some(match path.to_str()? {
            "app/values.santa" => b"42".to_vec(),
            "app/d/f.santa" => br#"import "../values.santa""#.to_vec(),
            _ => return None,
        })
    })
    .unwrap();
    assert_eq!(reads.len(), 2);
    assert!(llvm.contains("call i64 @st_import("));
    assert_eq!(
        compiler::compile(source, false, true).unwrap_err().code,
        "Import"
    );
}

#[test]
fn changed_files_affect_jit_but_not_linked_program() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let main = path.join("main.santa");
    let math = path.join("math.santa");
    let binary = path.join("standalone");
    fs::write(&main, r#"import "./math.santa"(21)"#).unwrap();
    fs::write(&math, "|x| x*2").unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_santa"))
            .env("SANTA_RUDOLPH_CACHE", path.join("cache"))
            .arg(&main)
            .output()
            .unwrap()
    };
    assert_eq!(run().stdout, b"42\n");
    assert!(Command::new(env!("CARGO_BIN_EXE_santa"))
        .arg("--compile")
        .arg(&binary)
        .arg(&main)
        .status()
        .unwrap()
        .success());
    fs::write(&math, "|x| x*3").unwrap();
    assert_eq!(run().stdout, b"63\n");
    fs::remove_file(math).unwrap();
    fs::remove_file(main).unwrap();
    assert_eq!(Command::new(binary).output().unwrap().stdout, b"42\n");
}

#[test]
fn diagnostic_coordinates_are_local_to_the_faulting_file() {
    let error = compiler::compile_with_resolver(
        r#"import "./a.santa""#,
        "main.santa".as_ref(),
        false,
        |path| {
            Some(match path.to_str()? {
                "a.santa" => br#"import "./b.santa""#.to_vec(),
                "b.santa" => b"\n\nlet =".to_vec(),
                _ => return None,
            })
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "Syntax");
    assert_eq!(error.site, Some((3 << 32 | 5, "b.santa".into())));
}

#[test]
fn sections_checked_before_following_imports() {
    let error = compiler::compile_with_resolver(
        r#"import "./lib.santa""#,
        "case.santa".as_ref(),
        false,
        |_| Some(b"import \"./case.santa\"; part_one: 1".to_vec()),
    )
    .unwrap_err();
    assert_eq!(error.code, "Section");
    assert_eq!(error.site, Some((1 << 32 | 24, "lib.santa".into())));
    let err = compiler::compile_with_resolver(
        "part_one: 1\npart_one: 2\nimport \"./lib.santa\"",
        "case.santa".as_ref(),
        false,
        |_| panic!("must check entry first"),
    )
    .unwrap_err();
    assert_eq!(err.code, "Section");
}

#[test]
fn outputs_are_distinct_new_files_even_through_aliases() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let main = r#"import "./dep.santa""#;
    fs::write(path.join("app.santa"), main).unwrap();
    fs::write(path.join("dep.santa"), "42").unwrap();
    fs::write(path.join("old"), "saved").unwrap();
    fs::hard_link(path.join("dep.santa"), path.join("hard")).unwrap();
    symlink("app.santa", path.join("soft")).unwrap();
    symlink("absent", path.join("dangling")).unwrap();
    symlink(".", path.join("alias")).unwrap();
    let compile = |opts: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_santa"))
            .current_dir(path)
            .args(opts)
            .arg("app.santa")
            .output()
            .unwrap()
    };
    for opt in ["--emit-santa-ir", "--emit-llvm", "--compile"] {
        for dest in ["app.santa", "dep.santa", "old", "hard", "soft", "dangling"] {
            let out = compile(&[opt, dest]);
            assert_eq!(out.status.code(), Some(1), "{opt} {dest}: {out:?}");
        }
    }
    for opts in [
        &["--emit-santa-ir", "out", "--compile", "old"][..],
        &["--emit-llvm", "out", "--compile", "alias/out"],
        &["--emit-santa-ir", "out", "--emit-llvm", "./out"],
    ] {
        assert_eq!(compile(opts).status.code(), Some(1));
        assert!(!path.join("out").exists());
    }
    assert_eq!(fs::read(path.join("old")).unwrap(), b"saved");
    assert_eq!(fs::read(path.join("dep.santa")).unwrap(), b"42");
    assert_eq!(fs::read_to_string(path.join("app.santa")).unwrap(), main);
    assert!(!path.join("absent").exists());
    assert!(path.join("dangling").is_symlink());
    let result = compile(&[
        "--emit-santa-ir",
        "out.sir",
        "--emit-llvm",
        "out.ll",
        "--compile",
        "out",
    ]);
    assert!(result.status.success(), "{result:?}");
    assert!(!fs::read(path.join("out.sir")).unwrap().is_empty());
    assert!(!fs::read(path.join("out.ll")).unwrap().is_empty());
    assert_eq!(
        Command::new(path.join("out")).output().unwrap().stdout,
        b"42\n"
    );
}

fn program(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}
fn outcome(folder: &std::path::Path, args: &[&str]) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_santa"))
        .current_dir(folder)
        .args(["-o", "json"])
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn one_file_is_one_module_from_any_directory() {
    let dir = program(&[
        (
            "y/main.santa",
            "let a = import \"./m.santa\"; let b = import \"../y/m.santa\"; [a(), b(), a == b]",
        ),
        ("y/m.santa", "let mut n = 0; || { n = n + 1; n }"),
        ("y/self.santa", "part_one: 1; import \"../y/self.santa\""),
    ]);
    let inside = dir.path().join("y");
    for (folder, prefix) in [(inside.as_path(), ""), (dir.path(), "y/")] {
        let main = format!("{prefix}main.santa");
        assert_eq!(outcome(folder, &[&main])["value"], "[1, 2, true]");
        let doc = outcome(folder, &[&format!("{prefix}self.santa")]);
        assert_eq!(doc["code"], "Import");
        assert_eq!(doc["location"]["column"], 14);
    }
}

#[test]
fn errors_name_the_imported_file() {
    use serde_json::json;
    let at = |line: u32, column: u32| json!({"line": line, "column": column});
    let within =
        |file: &str, line: u32, column: u32| json!({"line": line, "column": column, "file": file});
    let frame = |name: &str, mut place: serde_json::Value| {
        place["function"] = json!(name);
        place
    };
    let dir = program(&[
        ("a/lib.santa", "\r\nlet half = |x|\n  1 / x\nhalf"),
        ("x/m.santa", "import \"../a/lib.santa\""),
        ("a/init.santa", "let f = |n| n / 0\n\nf(2)"),
        ("a/raise.santa", "\n1 / 0"),
        ("a/bad.santa", "\n1 +"),
        ("a/section.santa", "\npart_one: 1"),
        ("a/missing.santa", "\n  import \"./absent.santa\""),
        (
            "a/run.santa",
            "let g = import \"../x/m.santa\"\nlet h = |v|\n 0 + g(v)\nh(0)",
        ),
        (
            "a/start.santa",
            "let g = |x| x + import \"./init.santa\"\ng(1)",
        ),
        (
            "a/top.santa",
            "let g = |x| x + import \"./raise.santa\"\ng(1)",
        ),
        ("a/static.santa", "import \"./bad.santa\""),
        ("a/nested.santa", "import \"./section.santa\""),
        ("a/link.santa", "import \"./missing.santa\""),
        ("a/bytes.santa", "import \"../x/bytes.santa\""),
    ]);
    fs::write(dir.path().join("x/bytes.santa"), b"\n\xff").unwrap();
    for (entry, code, location, stack) in [
        (
            "run",
            "ZeroDivision",
            within("lib.santa", 3, 5),
            vec![
                frame("half", within("lib.santa", 3, 5)),
                frame("h", at(3, 6)),
                frame("<top-level>", at(4, 1)),
            ],
        ),
        (
            "start",
            "ZeroDivision",
            within("init.santa", 1, 15),
            vec![
                frame("f", within("init.santa", 1, 15)),
                frame("g", within("init.santa", 3, 1)),
                frame("<top-level>", at(2, 1)),
            ],
        ),
        (
            "top",
            "ZeroDivision",
            within("raise.santa", 2, 3),
            vec![
                frame("g", within("raise.santa", 2, 3)),
                frame("<top-level>", at(2, 1)),
            ],
        ),
        ("static", "Syntax", within("bad.santa", 2, 4), vec![]),
        ("nested", "Section", within("section.santa", 2, 1), vec![]),
        ("link", "Import", within("missing.santa", 2, 3), vec![]),
        ("bytes", "Syntax", within("../x/bytes.santa", 2, 1), vec![]),
    ] {
        let name = format!("{entry}.santa");
        for (folder, path) in [
            (dir.path().join("a"), name.clone()),
            (dir.path().to_owned(), format!("a/{name}")),
        ] {
            let doc = outcome(&folder, &[&path]);
            assert_eq!(doc["code"], code, "{entry}: {doc}");
            assert_eq!(doc["location"], location, "{entry}");
            assert_eq!(doc["stack"], json!(stack), "{entry}");
        }
        let text = Command::new(env!("CARGO_BIN_EXE_santa"))
            .arg(dir.path().join("a").join(&name))
            .output()
            .unwrap();
        let file = location["file"].as_str().unwrap();
        assert!(String::from_utf8_lossy(&text.stderr).contains(file));
    }
    let doc = outcome(&dir.path().join("a"), &["--", "run.santa"]);
    assert_eq!(doc["stack"][0]["file"], "lib.santa");
    let binary = dir.path().join("standalone");
    assert!(Command::new(env!("CARGO_BIN_EXE_santa"))
        .arg("--compile")
        .args([&binary, &dir.path().join("a/run.santa")])
        .status()
        .unwrap()
        .success());
    let out = Command::new(binary).args(["-o", "json"]).output().unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["location"],
        within("lib.santa", 3, 5)
    );
}
