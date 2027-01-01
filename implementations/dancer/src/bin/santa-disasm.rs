use santa_dancer::cli;
fn main() -> std::process::ExitCode {
    cli::main(cli::Entry::Inspect, cli::direct)
}
