//! Source locations and diagnostics shared by Tinsel tools.
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn at(src: &str, at: usize, message: impl Into<String>) -> Self {
        let prefix = &src[..at];
        let mut line = 1;
        let mut column = 1;
        let mut cr = false;
        for ch in prefix.chars() {
            if matches!(ch, '\r' | '\n') {
                if ch != '\n' || !cr {
                    line += 1
                }
                column = 1;
            } else {
                column += 1
            }
            cr = ch == '\r';
        }
        Self {
            line,
            column,
            message: message.into(),
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub column: usize,
    pub code: &'static str,
    pub message: String,
}
#[derive(Debug, Default)]
pub struct Report {
    pub diagnostics: Vec<Finding>,
    pub types: Vec<Finding>,
}
