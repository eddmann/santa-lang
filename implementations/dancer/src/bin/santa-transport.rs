//! Test-only transport. No production binary visits the mock endpoint.
use santa_dancer::{cli, memory};
use url::{Host, Url};

#[global_allocator]
static MEMORY: memory::Counted = memory::Counted;

fn loopback(url: &Url) -> bool {
    url.scheme() == "http"
        && matches!(url.host(),Some(Host::Ipv4(ip)) if ip.is_loopback())
        && url.username().is_empty()
        && url.password().is_none()
}
fn route(url: &Url) -> Option<Url> {
    if loopback(url) {
        return Some(url.clone());
    }
    if url.origin().ascii_serialization() != "https://adventofcode.com" {
        return None;
    }
    let mut local = Url::parse(&std::env::var("SANTA_CONFORMANCE_AOC_ORIGIN").ok()?).ok()?;
    if !loopback(&local) {
        return None;
    }
    local.set_path(url.path());
    local.set_query(url.query());
    Some(local)
}
fn main() -> std::process::ExitCode {
    cli::main(cli::Entry::Transport, route)
}
