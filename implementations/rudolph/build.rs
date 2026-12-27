#[path = "src/compiler.rs"]
mod compiler;
#[allow(dead_code)]
#[path = "src/llvm.rs"]
mod llvm;
#[path = "src/parse.rs"]
mod parse;
#[path = "src/schema.rs"]
mod schema;
use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let path = "../../stdlib/standard.santa";
    for p in [
        path,
        "src/parse.rs",
        "src/parse",
        "src/schema.rs",
        "src/compiler.rs",
        "src/compiler",
        "build.rs",
        "src/llvm.rs",
    ] {
        println!("cargo:rerun-if-changed={p}");
    }
    println!("cargo:rerun-if-env-changed=SANTA_LLVM");
    let source = fs::read_to_string(path).unwrap();
    fs::write(out.join("standard.santa"), &source).unwrap();
    let ll = compiler::compile(&source, true, true).expect("compile standard.santa");
    fs::write(
        out.join("standard.o"),
        llvm::object(&ll, true).expect("build standard library"),
    )
    .unwrap();
    assert!(Command::new("ar")
        .current_dir(&out)
        .args(["crs", "libstandard.a", "standard.o"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=standard");
    println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic");
}
