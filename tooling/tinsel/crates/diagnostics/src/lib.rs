//! Source locations and diagnostics shared by Tinsel tools.
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    pub code: &'static str,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Error>;
/// The end of each scalar with the line and column after it. A CRLF pair is
/// one line break.
fn positions(src: &str) -> impl Iterator<Item = (usize, (usize, usize))> + '_ {
    let (mut line, mut column, mut cr) = (1, 1, false);
    src.char_indices().map(move |(i, ch)| {
        if matches!(ch, '\r' | '\n') {
            if ch != '\n' || !cr {
                line += 1
            }
            column = 1;
        } else {
            column += 1
        }
        cr = ch == '\r';
        (i + ch.len_utf8(), (line, column))
    })
}
impl Error {
    pub fn at(src: &str, at: usize, code: &'static str, message: impl Into<String>) -> Self {
        let (mut line, mut column) = (1, 1);
        for (_, next) in positions(&src[..at]) {
            (line, column) = next
        }
        Self {
            line,
            column,
            code,
            message: message.into(),
        }
    }
    /// The token at `at` has no place there. Its first line stands for it,
    /// and an empty one for the end of the program.
    pub fn syntax(src: &str, at: usize, token: &str) -> Self {
        let message = match token.split(['\r', '\n']).next() {
            None | Some("") => "The program ends too early.".into(),
            Some(token) => format!("Did not expect `{token}` here."),
        };
        Self::at(src, at, "Syntax", message)
    }
    /// The offset that `at` was given for this location.
    pub fn offset(&self, src: &str) -> usize {
        let target = (self.line, self.column);
        let before = positions(src).take_while(|(_, next)| *next <= target);
        before.last().map_or(0, |(end, _)| end)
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

/// Decode source bytes, locating the first invalid one.
pub fn decode(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|err| {
        let prefix = std::str::from_utf8(&bytes[..err.valid_up_to()])
            .unwrap()
            .trim_start_matches('\u{feff}');
        Error::at(
            prefix,
            prefix.len(),
            "Syntax",
            "The program is not valid UTF-8.",
        )
    })
}
