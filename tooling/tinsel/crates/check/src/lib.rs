//! The source-to-report API shared by the native CLI and browser.
mod modules;
use serde_json::json;
use std::{io, path::Path};
use tinsel_diagnostics::Error;
pub use tinsel_diagnostics::{Finding, Report};

fn syntax(e: Error) -> Finding {
    Finding {
        line: e.line,
        column: e.column,
        code: parse_error(&e),
        message: e.message,
    }
}
fn parse_error(e: &Error) -> &'static str {
    if e.message.starts_with("decimal literal") {
        "Numeric"
    } else {
        "Syntax"
    }
}

pub fn check(source: &str, report_types: bool) -> Report {
    check_with(
        source,
        None,
        &|_| Err(io::ErrorKind::NotFound.into()),
        report_types,
    )
}

pub fn check_with(
    source: &str,
    origin: Option<&Path>,
    read: &dyn Fn(&Path) -> io::Result<String>,
    report_types: bool,
) -> Report {
    modules::check(source, origin, read, report_types).unwrap_or_else(|error| Report {
        diagnostics: vec![error],
        types: vec![],
    })
}

/// Check a file as read from disk. Invalid UTF-8 is a Syntax error (§2) at the
/// first byte that cannot be decoded.
pub fn check_bytes(
    bytes: &[u8],
    origin: Option<&Path>,
    read: &dyn Fn(&Path) -> io::Result<String>,
    report_types: bool,
) -> Report {
    match tinsel_diagnostics::decode(bytes) {
        Ok(source) => check_with(source, origin, read, report_types),
        Err(e) => Report {
            diagnostics: vec![syntax(e)],
            types: vec![],
        },
    }
}

/// Accept a JSON virtual project and return the same file record as check_source.
pub fn check_files(input: &[u8], report_types: bool) -> Result<serde_json::Value, String> {
    let data: serde_json::Value = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    let entry = data["entry"].as_str().ok_or("expected an entry path")?;
    let files = data["files"].as_object().ok_or("expected a file map")?;
    let source = files
        .get(entry)
        .and_then(|s| s.as_str())
        .ok_or("missing entry source")?;
    let path = Path::new(entry);
    if path.is_absolute() || entry.contains(['\\', '\0']) || entry.split('/').any(|s| s == "..") {
        return Err("invalid entry path".into());
    }
    let report = check_with(
        source,
        Some(path),
        &|p| {
            p.to_str()
                .and_then(|name| files.get(name))
                .and_then(|s| s.as_str())
                .map(str::to_owned)
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        },
        report_types,
    );
    Ok(file_report(entry, &report))
}

fn record(f: &Finding) -> serde_json::Value {
    json!({"code":f.code,"line":f.line,"column":f.column,"message":f.message})
}

pub fn file_report(path: &str, r: &Report) -> serde_json::Value {
    json!({
        "path":path,
        "diagnostics":r.diagnostics.iter().map(record).collect::<Vec<_>>(),
        "types":r.types.iter().map(record).collect::<Vec<_>>()
    })
}
