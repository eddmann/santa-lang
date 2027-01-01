use santa_dancer::{cli, memory};
use std::process::{Command, ExitCode};

#[global_allocator]
static MEMORY: memory::Counted = memory::Counted;

fn main() -> ExitCode {
    if matches!(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(|s| s.to_str()),
        Some("check" | "fmt")
    ) {
        let helper = std::env::current_exe()
            .ok()
            .map(|path| path.with_file_name("tinsel"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| "tinsel".into());
        return match Command::new(helper)
            .args(std::env::args_os().skip(1))
            .status()
        {
            Ok(status) => ExitCode::from(status.code().unwrap_or(2) as u8),
            Err(e) => {
                eprintln!("Cannot run Tinsel ({e}). Run make tinsel or install it on PATH.");
                ExitCode::from(2)
            }
        };
    }
    cli::main(cli::Entry::Main, cli::direct)
}
