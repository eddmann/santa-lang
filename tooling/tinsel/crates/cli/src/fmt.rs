use crate::{diff, warn};

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const HELP: &str = "Tinsel — santa-lang 2.0 formatter

Usage:
  tinsel fmt                       Format stdin to stdout
  tinsel fmt [--] FILE             Format one file to stdout
  tinsel fmt --check [--] PATH     List files that would change
  tinsel fmt --diff [--] PATH      Show unified differences
  tinsel fmt --write [--] PATH     Atomically replace changed files
  tinsel fmt --help                Show this help
  tinsel fmt --version             Print the formatter version

A path is a file or a directory of .santa files. Directories are traversed
recursively without following symbolic links. Use -- before a dash-prefixed path.
Write mode keeps a file's owner and permissions, and refuses read-only files and
files with other hard links.
Exit 0 on success, 1 for differences in check or diff mode, 2 for errors.";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Print,
    Check,
    Diff,
    Write,
}
/// Tells a failed stdout, which ends the run, from a failure in one file.
struct Output<W> {
    to: W,
    failed: bool,
}
impl<W: Write> Write for Output<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.to.write(bytes);
        self.failed |= result
            .as_ref()
            .is_err_and(|e| e.kind() != io::ErrorKind::Interrupted);
        result
    }
    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}
fn usage<T>() -> io::Result<T> {
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid arguments (see tinsel fmt --help)",
    ))
}

pub fn run(args: Vec<OsString>) -> io::Result<u8> {
    let mut out = Output {
        to: io::stdout().lock(),
        failed: false,
    };
    if args.len() == 1 {
        if args[0] == "--help" {
            writeln!(out, "{HELP}")?;
            return Ok(0);
        }
        if args[0] == "--version" {
            writeln!(out, "tinsel {}", env!("CARGO_PKG_VERSION"))?;
            return Ok(0);
        }
    }
    if args.is_empty() {
        let mut bytes = vec![];
        io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| io::Error::other(format!("<stdin>: {e}")))?;
        let formatted = format("<stdin>", &bytes)?;
        out.write_all(formatted.as_bytes())?;
        out.flush()?;
        return Ok(0);
    }
    let mut args = args.iter().peekable();
    let mode = match args.peek().and_then(|a| a.to_str()) {
        Some("--check") => Mode::Check,
        Some("--diff") => Mode::Diff,
        Some("--write") => Mode::Write,
        _ => Mode::Print,
    };
    if mode != Mode::Print {
        args.next();
    }
    let escaped = args.peek().is_some_and(|v| *v == "--");
    if escaped {
        args.next();
    }
    let Some(raw) = args.next() else {
        return usage();
    };
    if args.next().is_some() || (!escaped && raw.to_string_lossy().starts_with('-')) {
        return usage();
    }
    let path = Path::new(raw);
    let label = display(path)?;
    let meta = fs::symlink_metadata(path).map_err(|e| io::Error::other(format!("{label}: {e}")))?;
    let mut status = 0;
    let mut files = vec![];
    if meta.is_dir() {
        if mode == Mode::Print {
            return Err(io::Error::other(format!(
                "{label}: print mode needs a regular file"
            )));
        }
        collect(path, &mut files, &mut status);
        files.sort_by_cached_key(|p| portable(p.strip_prefix(path).unwrap().to_str().unwrap()));
    } else if meta.is_file() {
        files.push(path.to_owned())
    } else {
        return Err(io::Error::other(format!(
            "{label}: expected a regular file or directory"
        )));
    }
    for file in files {
        let name = display(if meta.is_dir() {
            file.strip_prefix(path).unwrap()
        } else {
            &file
        })?;
        match process(mode, &file, &name, &mut out) {
            Ok(true) if mode == Mode::Check || mode == Mode::Diff => status = status.max(1),
            Ok(_) => {}
            Err(err) if out.failed => return Err(err),
            Err(err) => {
                warn(format_args!("{name}: {err}"));
                status = 2
            }
        }
    }
    out.flush()?;
    Ok(status)
}
fn portable(s: &str) -> String {
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.to_owned()
    }
}
fn display(p: &Path) -> io::Result<String> {
    let s = p
        .to_str()
        .ok_or_else(|| io::Error::other(format!("path {p:?} is not UTF-8")))?;
    Ok(portable(s)
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n"))
}
fn collect(dir: &Path, files: &mut Vec<PathBuf>, status: &mut u8) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            warn(format_args!("{}: {err}", display(dir).unwrap()));
            *status = 2;
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                warn(format_args!("{}: {err}", display(dir).unwrap()));
                *status = 2;
                continue;
            }
        };
        let path = entry.path();
        let label = match display(&path) {
            Ok(x) => x,
            Err(err) => {
                warn(format_args!("{err}"));
                *status = 2;
                continue;
            }
        };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect(&path, files, status),
            Ok(kind) if kind.is_file() && path.to_str().unwrap().ends_with(".santa") => {
                files.push(path)
            }
            Err(err) => {
                warn(format_args!("{label}: {err}"));
                *status = 2
            }
            _ => {}
        }
    }
}
fn format(name: &str, input: &[u8]) -> io::Result<String> {
    tinsel_fmt::format_bytes(input).map_err(|e| io::Error::other(format!("{name}:{e}")))
}
fn process(mode: Mode, path: &Path, label: &str, out: &mut impl Write) -> io::Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let original = fs::read(path)?;
    let candidate = tinsel_fmt::format_bytes(&original).map_err(io::Error::other)?;
    let changed = candidate.as_bytes() != original;
    match mode {
        Mode::Print => out.write_all(candidate.as_bytes())?,
        _ if !changed => {}
        Mode::Check => writeln!(out, "{label}")?,
        Mode::Diff => diff::unified(
            label,
            std::str::from_utf8(&original).unwrap(),
            &candidate,
            out,
        )?,
        Mode::Write => {
            replaceable(path, &meta)?;
            // Persist only after verification and successful close. TempPath
            // cleans up an uncommitted file on every error path.
            let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            tmp.write_all(candidate.as_bytes())?;
            // Changing the owner clears special permission bits.
            keep_owner(tmp.as_file(), &meta)?;
            tmp.as_file().set_permissions(meta.permissions())?;
            tmp.as_file().sync_all()?;
            let replacement = tmp.into_temp_path();
            if !fs::symlink_metadata(path)?.is_file() || fs::read(path)? != original {
                return Err(io::Error::other("file changed during formatting"));
            }
            replacement.persist(path).map_err(|e| e.error)?;
        }
    }
    Ok(changed)
}

/// A rename succeeds where writing would not, and leaves other hard links with
/// the old contents. Refuse rather than do either behind the owner's back.
fn replaceable(path: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if meta.permissions().readonly() {
        return Err(io::Error::other("file is read-only"));
    }
    fs::OpenOptions::new().write(true).open(path)?;
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(meta) > 1 {
        return Err(io::Error::other(
            "file has other hard links, which a replacement would detach",
        ));
    }
    Ok(())
}
#[cfg(unix)]
fn keep_owner(new: &fs::File, old: &fs::Metadata) -> io::Result<()> {
    use std::os::unix::fs::{fchown, MetadataExt};
    let meta = new.metadata()?;
    if (meta.uid(), meta.gid()) == (old.uid(), old.gid()) {
        return Ok(());
    }
    fchown(new, Some(old.uid()), Some(old.gid()))
        .map_err(|e| io::Error::other(format!("cannot preserve the file's owner: {e}")))
}
#[cfg(not(unix))]
fn keep_owner(_: &fs::File, _: &fs::Metadata) -> io::Result<()> {
    Ok(())
}
