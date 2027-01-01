use crate::warn;
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::Path,
};
use tinsel_check::{check, check_bytes, file_report};

const HELP: &str = "Usage: tinsel check [--types] [--json] [--] [FILE|DIRECTORY ...]
       tinsel check [--types] [--json] -e SOURCE

Check Santa source without executing it. Read stdin if no path is given.
Directories include .santa files recursively. Symlinks are skipped in directories.
  --types             Include inferred binding and pipeline types
  --json, -o json     Emit one JSON report
  -e, --eval SOURCE   Check an inline program
  -h, --help          Print this help
A path that cannot be read is reported on stderr and left out of the report.
Exit status: 0 clean, 1 diagnostics, 2 usage or input error.";

/// Adds the sources under a path. What cannot be read is named and left out.
fn collect(p: &Path, files: &mut BTreeSet<String>, status: &mut u8) {
    if let Err(e) = visit(p, files, status) {
        warn(format_args!("tinsel: {}: {e}", p.display()));
        *status = 2
    }
}
fn visit(p: &Path, files: &mut BTreeSet<String>, status: &mut u8) -> io::Result<()> {
    if p.is_dir() {
        for entry in fs::read_dir(p)? {
            let e = entry?;
            let ty = e.file_type()?;
            if ty.is_dir() || ty.is_file() && e.path().extension().is_some_and(|x| x == "santa") {
                collect(&e.path(), files, status)
            }
        }
    } else if p.is_file() {
        files.insert(
            p.to_str()
                .ok_or_else(|| io::Error::other("invalid UTF-8 path"))?
                .to_owned(),
        );
    } else {
        return Err(io::Error::other("expected a regular file or directory"));
    }
    Ok(())
}
pub fn run(args: Vec<std::ffi::OsString>) -> Result<u8, String> {
    let mut out = io::stdout().lock();
    // A closed or full output ends the run, whatever remains to be checked.
    let stopped = |e: io::Error| format!("<stdout>: {e}");
    let mut status = 0;
    let mut paths = false;
    let mut files = BTreeSet::new();
    let mut inline = None;
    let mut stdin = None;
    let (mut types, mut json, mut opts) = (false, false, true);
    let mut args = args
        .into_iter()
        .map(|s| s.into_string().map_err(|_| "invalid UTF-8 argument"))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    while let Some(s) = args.next() {
        match s.as_str() {
            "-h" | "--help" if opts => {
                writeln!(out, "{HELP}").map_err(stopped)?;
                return Ok(0);
            }
            "--" if opts => opts = false,
            "--types" if opts => types = true,
            "--json" if opts => json = true,
            "-o" | "--output" if opts => match args.next().as_deref() {
                Some("text") => json = false,
                Some("json") => json = true,
                _ => return Err("expected text or json".into()),
            },
            "-e" | "--eval" if opts && inline.is_none() => {
                inline = Some(args.next().ok_or("missing source")?)
            }
            _ if opts && s.starts_with('-') => return Err(format!("unsupported option {s}")),
            _ => {
                paths = true;
                collect(Path::new(&s), &mut files, &mut status)
            }
        }
    }
    if paths && inline.is_some() {
        return Err("choose inline source or paths".into());
    }
    if files.is_empty() {
        if inline.is_some() {
            files.insert("<eval>".into());
        } else if status != 0 {
            return Ok(status);
        } else if paths {
            return Err("no .santa files found".into());
        } else {
            stdin = Some(vec![]);
            io::stdin()
                .read_to_end(stdin.as_mut().unwrap())
                .map_err(|e| format!("<stdin>: {e}"))?;
            files.insert("<stdin>".into());
        }
    }
    let mut results = vec![];
    let mut count = 0;
    let mut total = 0;
    let none = |_: &Path| Err(io::ErrorKind::NotFound.into());
    for path in files {
        let r = if let Some(source) = inline.take() {
            check(&source, types)
        } else if let Some(bytes) = stdin.take() {
            check_bytes(&bytes, None, &none, types)
        } else {
            // One unreadable file must not hide what the others contain.
            let loaded = fs::read(&path).and_then(|b| Ok((b, std::env::current_dir()?)));
            match loaded {
                Ok((bytes, folder)) => {
                    let origin = folder.join(&path);
                    check_bytes(&bytes, Some(&origin), &|p| fs::read(p), types)
                }
                Err(e) => {
                    warn(format_args!("tinsel: {path}: {e}"));
                    status = 2;
                    continue;
                }
            }
        };
        count += 1;
        total += r.diagnostics.len();
        if json {
            results.push(file_report(&path, &r));
        } else {
            for f in r.types {
                writeln!(out, "{path}:{}:{}  {}", f.line, f.column, f.message).map_err(stopped)?
            }
            for f in r.diagnostics {
                warn(format_args!(
                    "{path}:{}:{}  {}  {}",
                    f.line, f.column, f.code, f.message
                ))
            }
        }
    }
    if json {
        let report = json!({"checked":count,"diagnostics":total,"files":results});
        writeln!(out, "{report}").map_err(stopped)?
    } else {
        writeln!(out, "Checked {count} file(s), {total} diagnostic(s)").map_err(stopped)?
    }
    Ok(status.max(u8::from(total != 0)))
}
