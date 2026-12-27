use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    path::Path,
};
use tinsel_check::{check, check_with, file_report};

const HELP: &str = "Usage: tinsel check [--types] [--json] [--] [FILE|DIRECTORY ...]
       tinsel check [--types] [--json] -e SOURCE

Check Santa source without executing it. Read stdin if no path is given.
Directories include .santa files recursively. Symlinks are skipped in directories.
  --types             Include inferred binding and pipeline types
  --json, -o json     Emit one JSON report
  -e, --eval SOURCE   Check an inline program
  -h, --help          Print this help
Exit status: 0 clean, 1 diagnostics, 2 usage or input error.";

fn collect(p: &Path, files: &mut BTreeSet<String>) -> io::Result<()> {
    if p.is_dir() {
        for entry in fs::read_dir(p)? {
            let e = entry?;
            let ty = e.file_type()?;
            if ty.is_dir() || ty.is_file() && e.path().extension().is_some_and(|x| x == "santa") {
                collect(&e.path(), files)?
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
    let mut paths = false;
    let mut files = BTreeSet::new();
    let mut inline = None;
    let (mut types, mut json, mut opts) = (false, false, true);
    let mut args = args
        .into_iter()
        .map(|s| s.into_string().map_err(|_| "invalid UTF-8 argument"))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    while let Some(s) = args.next() {
        match s.as_str() {
            "-h" | "--help" if opts => {
                println!("{HELP}");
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
                collect(Path::new(&s), &mut files).map_err(|e| format!("{s}: {e}"))?;
            }
        }
    }
    if paths && inline.is_some() {
        return Err("choose inline source or paths".into());
    }
    if files.is_empty() {
        if inline.is_some() {
            files.insert("<eval>".into());
        } else if paths {
            return Err("no .santa files found".into());
        } else {
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            inline = Some(text);
            files.insert("<stdin>".into());
        }
    }
    let mut results = vec![];
    let count = files.len();
    let mut total = 0;
    for path in files {
        let r = match inline.take() {
            Some(s) => check(&s, types),
            None => {
                let source = fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                let origin = std::env::current_dir()
                    .map_err(|e| e.to_string())?
                    .join(&path);
                check_with(&source, Some(&origin), &|p| fs::read_to_string(p), types)
            }
        };
        total += r.diagnostics.len();
        if json {
            results.push(file_report(&path, &r));
        } else {
            for f in r.types {
                println!("{path}:{}:{}  {}", f.line, f.column, f.message)
            }
            for f in r.diagnostics {
                eprintln!("{path}:{}:{}  {}  {}", f.line, f.column, f.code, f.message)
            }
        }
    }
    if json {
        println!(
            "{}",
            json!({"checked":count,"diagnostics":total,"files":results})
        )
    } else {
        println!("Checked {count} file(s), {total} diagnostic(s)")
    }
    Ok(u8::from(total != 0))
}
