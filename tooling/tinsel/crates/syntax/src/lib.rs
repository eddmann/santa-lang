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
    Ok((tokens, tree))
}
