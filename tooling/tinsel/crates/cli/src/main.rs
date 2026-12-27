//! Both reindeer launchers and standalone users enter through this dispatcher.
mod check;
mod diff;
mod fmt;

use std::{env, ffi::OsString, process::ExitCode};

const HELP: &str = "Tinsel — Santa developer tools

Usage:
  tinsel fmt [--check|--diff|--write] [PATH]   Format Santa source
  tinsel check [--types] [--json] [PATH...]    Analyze without executing
  tinsel check -e SOURCE                       Check inline source
  tinsel --help
  tinsel --version

Both tools read stdin when no source is given. Use 'tinsel fmt --help'
or 'tinsel check --help' for details. Legacy formatter commands still work.";

fn run(mut args: Vec<OsString>) -> Result<u8, String> {
    match args.first().and_then(|s| s.to_str()) {
        Some("--help" | "-h") if args.len() == 1 => {
            println!("{HELP}");
            return Ok(0);
        }
        Some("check") => return check::run(args.split_off(1)),
        Some("fmt") => {
            args.remove(0);
        }
        // Keep tinsel FILE and tinsel --check PATH working for existing projects.
        _ => {}
    }
    fmt::run(args).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    // Keep sufficient headroom for the parser's supported nesting limit.
    let result = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| run(env::args_os().skip(1).collect()))
        .expect("Tinsel worker")
        .join()
        .expect("Tinsel worker");
    match result {
        Ok(status) => ExitCode::from(status),
        Err(msg) => {
            eprintln!("tinsel: {msg}");
            ExitCode::from(2)
        }
    }
}
