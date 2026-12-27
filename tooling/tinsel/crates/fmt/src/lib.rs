//! Canonical Santa formatting with structural and fixed-point verification.
mod printer;
mod verify;
use tinsel_diagnostics::{Error, Result};
use tinsel_syntax::{lexer, parser};
/// Parse, lay out, then independently reparse and check the proposed replacement.
pub fn format_bytes(bytes: &[u8]) -> Result<String> {
    let src = std::str::from_utf8(bytes).map_err(|err| {
        let prefix = std::str::from_utf8(&bytes[..err.valid_up_to()])
            .unwrap()
            .trim_start_matches('\u{feff}');
        Error::at(prefix, prefix.len(), "invalid UTF-8")
    })?;
    format(src)
}
/// Format a complete UTF-8 program. No code is evaluated.
pub fn format(src: &str) -> Result<String> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let (tokens, root) = tinsel_syntax::parse(src)?;
    let candidate = printer::print(&tokens, &root);
    let (after, next) = tinsel_syntax::parse(&candidate).map_err(|e| Error {
        message: format!("unsafe layout: {}", e.message),
        ..e
    })?;
    verify::check(src, (&tokens, &root), (&after, &next))?;
    if printer::print(&after, &next) != candidate {
        return Err(Error::at(src, 0, "layout is not a fixed point"));
    }
    Ok(candidate)
}
