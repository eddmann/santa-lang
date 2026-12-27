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
    assert_eq!(error.site, Some(3 << 32 | 5));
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
    assert_eq!(error.site, Some(1 << 32 | 24));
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
