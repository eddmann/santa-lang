//! Lossless tokens and concrete trees shared by formatting and checking.
pub mod lexer;
pub mod parser;
pub use lexer::{Class, Token};
pub use parser::{Kind, Node, AND, COALESCE, COMPOSE, EQUALITY, OR, PIPE};
use tinsel_diagnostics::{Error, Result};

/// Parse without executing or expanding placeholders. Offsets refer to src.
pub fn parse(src: &str) -> Result<(Vec<Token<'_>>, Node)> {
    let tokens = lexer::scan(src)?;
    let tree = parser::parse(src, &tokens)?;
    // A Decimal literal must be finite (§4.1). An Integer has no limit.
    let huge = |t: &&Token| {
        let digits = t.text.replace('_', "");
        t.class == Class::Number && t.text.contains('.') && digits.parse() == Ok(f64::INFINITY)
    };
    if let Some(t) = tokens.iter().find(huge) {
        let message = "This number is out of range.";
        return Err(Error::at(src, t.offset, "Numeric", message));
    }
    Ok((tokens, tree))
}
