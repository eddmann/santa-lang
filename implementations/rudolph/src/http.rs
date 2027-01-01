//! File, HTTP and puzzle input reads (§11.2).
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::Path,
    process::{Command, Stdio},
};

const AOC: &str = "https://adventofcode.com/";
const LOOPBACK: &str = "http://127.0.0.1:";

fn transport(url: &str, test: bool) -> Option<String> {
    if !test {
        return Some(url.to_owned());
    }
    // A test process must never fall back to a live site. Accept only a
    // numeric loopback origin, rejecting user information, query or paths.
    if let Some(path) = url.strip_prefix(AOC) {
        let origin = env::var("SANTA_CONFORMANCE_AOC_ORIGIN").ok()?;
        let port = origin.strip_prefix(LOOPBACK)?.parse::<u16>().ok()?;
        return Some(format!("{LOOPBACK}{port}/{path}"));
    }
    let (port, path) = url.strip_prefix(LOOPBACK)?.split_once('/')?;
    let port = port.parse::<u16>().ok()?;
    Some(format!("{LOOPBACK}{port}/{path}"))
}

fn fetch(url: &str, session: Option<&str>, test: bool) -> Option<String> {
    let mut current = url.to_owned();
    for hop in 0..=5 {
        let mut client = Command::new("curl");
        client
            .args([
                "-q",
                "-gs",
                "--max-time",
                "30",
                "--proto",
                "=https,http",
                "-w",
                "\n%{response_code}\n%{redirect_url}",
                "--url",
            ])
            .arg(transport(&current, test)?)
            .env_remove("SANTA_CLI_SESSION_TOKEN")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if test {
            client.args(["--noproxy", "*"]);
        }
        if session.is_some() {
            // Send the cookie over an anonymous pipe, never via argv.
            client.args(["--header", "@-"]).stdin(Stdio::piped());
        }
        let mut process = client.spawn().ok()?;
        if let Some(token) = session {
            let mut input = process.stdin.take()?;
            if writeln!(input, "Cookie: session={token}").is_err() {
                drop(input);
                let _ = process.wait_with_output();
                return None;
            }
        }
        let response = process.wait_with_output().ok()?;
        if !response.status.success() {
            return None;
        }
        let mut chunks = response.stdout.rsplitn(3, |&b| b == b'\n');
        let redirect = chunks.next()?;
        let code = std::str::from_utf8(chunks.next()?)
            .ok()?
            .parse::<u16>()
            .ok()?;
        match code {
            200..=299 => return String::from_utf8(chunks.next()?.to_vec()).ok(),
            301 | 302 | 303 | 307 | 308 if session.is_none() && hop < 5 && !redirect.is_empty() => {
                current = std::str::from_utf8(redirect).ok()?.to_owned();
            }
            _ => return None,
        }
    }
    None
}

fn puzzle(base: &Path, uri: &str, test: bool) -> Option<String> {
    let (year, day) = uri.split_once('/')?;
    if year.len() != 4 || !year.bytes().chain(day.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year = year.parse::<u16>().ok()?;
    let day = day.trim_start_matches('0').parse::<u8>().ok()?;
    if year < 2015 || !(1..=25).contains(&day) {
        return None;
    }
    let file = base.join(format!("aoc{year}_day{day}.input"));
    match fs::symlink_metadata(&file) {
        Ok(meta) if meta.is_dir() => (),
        Ok(_) => return fs::read_to_string(&file).ok(),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(_) => return None,
    }
    let token = env::var("SANTA_CLI_SESSION_TOKEN").ok()?;
    if token.is_empty() || token.bytes().any(|b| b <= 32 || b == 127 || b == b';') {
        return None;
    }
    let content = fetch(&format!("{AOC}{year}/day/{day}/input"), Some(&token), test)?;
    // A partial download must not become the next run's input.
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(base) {
        if tmp.write_all(content.as_bytes()).is_ok() {
            let _ = tmp.persist_noclobber(file);
        }
    }
    Some(content)
}

pub fn read(path: &str, base: &Path, mock: bool) -> Option<String> {
    if let Some(uri) = path.strip_prefix("aoc://") {
        return puzzle(base, uri, mock);
    }
    if let Some((scheme, _)) = path.split_once("://") {
        if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") {
            return fetch(path, None, mock);
        }
    }
    fs::read_to_string(base.join(path)).ok()
}
