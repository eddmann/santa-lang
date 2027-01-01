//! Canonical Santa formatting with structural and fixed-point verification.
mod printer;
mod verify;
use tinsel_diagnostics::{Error, Result};
use tinsel_syntax::{lexer, parser};
/// Parse, lay out, then independently reparse and check the proposed replacement.
pub fn format_bytes(bytes: &[u8]) -> Result<String> {
    let src = tinsel_diagnostics::decode(bytes)?;
    format(src)
}
/// Format a complete UTF-8 program. No code is evaluated.
pub fn format(src: &str) -> Result<String> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let (tokens, root) = tinsel_syntax::parse(src)?;
    let layout = printer::print(&tokens, &root);
    let candidate = &layout.text;
    let refuse = |offset, why: String| {
        let at = tokens[layout.token(offset)].offset;
        Error::at(src, at, "Format", format!("cannot format safely: {why}"))
    };
    let (after, next) =
        tinsel_syntax::parse(candidate).map_err(|e| refuse(e.offset(candidate), e.message))?;
    verify::check(src, (&tokens, &root), (&after, &next))?;
    let again = printer::print(&after, &next).text;
    if again != *candidate {
        let same = candidate.bytes().zip(again.bytes());
        let offset = same.take_while(|(a, b)| a == b).count();
        return Err(refuse(offset, "the layout is not stable".into()));
    }
    Ok(layout.text)
}
