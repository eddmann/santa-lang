use santa_dancer::{cli, memory};

#[global_allocator]
static MEMORY: memory::Counted = memory::Counted;

fn main() -> std::process::ExitCode {
    cli::main(cli::Entry::Core, cli::direct)
}
