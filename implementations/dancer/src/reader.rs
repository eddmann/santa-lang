//! File and HTTP policy. Each request gets a fresh curl handle. Redirects
//! are handled here so a session cookie can never travel to a second hop.
use curl::easy::Easy;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
    time::Duration,
};
use url::Url;

pub type Route = fn(&Url) -> Option<Url>;
pub struct Reader<'a> {
    pub base: &'a Path,
    pub route: Route,
}
impl Reader<'_> {
    pub fn read(&self, path: &str) -> Option<String> {
        if let Some(aoc) = path.strip_prefix("aoc://") {
            return self.puzzle(aoc);
        }
        if path.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }) {
            if path
                .chars()
                .any(|c| c.is_control() || c == ' ' || c == '\\')
            {
                return None;
            }
            return self.fetch(Url::parse(path).ok()?, None);
        }
        fs::read_to_string(self.base.join(path)).ok()
    }
    fn puzzle(&self, spec: &str) -> Option<String> {
        let (year, day) = spec.split_once('/')?;
        if year.len() != 4 || !year.bytes().chain(day.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let year = year.parse::<u16>().ok()?;
        let day = day.parse::<u8>().ok()?;
        if year < 2015 || !(1..=25).contains(&day) {
            return None;
        }
        let cache = self.base.join(format!("aoc{year}_day{day}.input"));
        match fs::metadata(&cache) {
            Ok(m) if m.is_dir() => (),
            Ok(_) => return fs::read_to_string(&cache).ok(),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            _ => return None,
        }
        let token = std::env::var("SANTA_CLI_SESSION_TOKEN").ok()?;
        if token.is_empty()
            || token
                .bytes()
                .any(|b| !(0x21..=0x7e).contains(&b) || b == b';')
        {
            return None;
        }
        let url = Url::parse(&format!("https://adventofcode.com/{year}/day/{day}/input")).ok()?;
        let data = self.fetch(url, Some(&token))?;
        // The next run trusts the cache, so only a complete file may appear there.
        let partial = cache.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        if let Ok(mut file) = options.open(&partial) {
            if file.write_all(data.as_bytes()).is_err() || fs::rename(&partial, &cache).is_err() {
                let _ = fs::remove_file(&partial);
            }
        }
        Some(data)
    }
    fn fetch(&self, mut url: Url, token: Option<&str>) -> Option<String> {
        for hop in 0..=5 {
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            let request = (self.route)(&url)?;
            let mut easy = Easy::new();
            easy.url(request.as_str()).ok()?;
            easy.proxy("").ok()?;
            easy.timeout(Duration::from_secs(20)).ok()?;
            easy.useragent(concat!(
                env!("CARGO_PKG_NAME"),
                "/",
                env!("CARGO_PKG_VERSION")
            ))
            .ok()?;
            easy.get(true).ok()?;
            if let Some(secret) = token {
                easy.cookie(&format!("session={secret}")).ok()?
            }
            let mut data = Vec::new();
            let mut location = None;
            {
                let mut transfer = easy.transfer();
                transfer
                    .write_function(|chunk| {
                        data.extend_from_slice(chunk);
                        Ok(chunk.len())
                    })
                    .ok()?;
                transfer
                    .header_function(|line| {
                        if let Ok(line) = std::str::from_utf8(line) {
                            if let Some((key, value)) = line.split_once(':') {
                                if key.eq_ignore_ascii_case("location") {
                                    location = Some(value.trim().to_owned())
                                }
                            }
                        }
                        true
                    })
                    .ok()?;
                transfer.perform().ok()?;
            }
            match easy.response_code().ok()? {
                200..=299 => return String::from_utf8(data).ok(),
                301 | 302 | 303 | 307 | 308 if hop < 5 && token.is_none() => {
                    let target = location?;
                    if target.is_empty()
                        || target
                            .chars()
                            .any(|c| c.is_control() || c == ' ' || c == '\\')
                    {
                        return None;
                    }
                    url = url.join(&target).ok()?;
                }
                _ => return None,
            }
        }
        None
    }
}
