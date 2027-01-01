use santa_runtime::driver::{self, Mode};
use std::{env, os::unix::process::CommandExt, process::Command};

fn main() {
    let mut args = env::args_os().skip(1).peekable();
    if matches!(
        args.peek().and_then(|arg| arg.to_str()),
        Some("fmt" | "check")
    ) {
        let tinsel = env::current_exe()
            .ok()
            .map(|exe| exe.with_file_name("tinsel"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| "tinsel".into());
        let error = Command::new(tinsel).args(args).exec();
        eprintln!("santa: cannot run tinsel ({error}). Install it beside santa or on PATH.");
        std::process::exit(2);
    }
    driver::main(Mode::Cli)
}
