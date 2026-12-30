use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Name,
    Number,
    String,
    Symbol,
    Eof,
}

#[derive(Debug)]
pub struct Comment<'a> {
    pub text: &'a str,
    pub trailing: bool,
    pub blank_before: bool,
}

impl Comment<'_> {
    pub fn body(&self) -> &str {
        self.text
            .strip_prefix([' ', '\t'])
            .unwrap_or(self.text)
            .trim_end_matches([' ', '\t'])
    }
}

/// Token slices and offsets refer to the unmodified input. Trivia belongs to
/// the following token (including EOF). This also keeps trailing comments.
#[derive(Debug)]
pub struct Token<'a> {
    pub text: &'a str,
    pub offset: usize,
    pub class: Class,
    pub newline: bool,
    pub blank: bool,
    pub comments: Vec<Comment<'a>>,
    /// Whether an opening delimiter has a comma between its items.
    pub comma: bool,
}
fn digits(bytes: &[u8], i: &mut usize) {
    while bytes.get(*i).is_some_and(u8::is_ascii_digit) {
        *i += 1;
        if bytes.get(*i) == Some(&b'_') && bytes.get(*i + 1).is_some_and(u8::is_ascii_digit) {
            *i += 1
        }
    }
}
fn name_char(s: &[u8]) -> bool {
    s.first().is_some_and(|b| {
        b.is_ascii_alphanumeric() || *b == b'_' || *b == b'?' && !s.starts_with(b"??")
    })
}
/// Nothing can continue or start a token here.
fn unexpected(src: &str, at: usize) -> Error {
    let end = src[at..].chars().next().map_or(at, |c| at + c.len_utf8());
    Error::syntax(src, at, &src[at..end])
}
pub fn scan(src: &str) -> Result<Vec<Token<'_>>> {
    let b = src.as_bytes();
    let mut out: Vec<Token> = vec![];
    // Open delimiters, each with whether it is inside lambda parameters.
    let mut delimiters: Vec<(usize, bool)> = vec![];
    let mut i = 0;
    loop {
        let mut breaks = 0;
        let mut newline = false;
        let mut comments = vec![];
        loop {
            match b.get(i) {
                Some(b' ' | b'\t') => i += 1,
                Some(b'\r' | b'\n') => {
                    i += if b[i..].starts_with(b"\r\n") { 2 } else { 1 };
                    breaks += 1;
                    newline = true
                }
                Some(b'/') if b.get(i + 1) == Some(&b'/') => {
                    let start = i + 2;
                    i = start;
                    while i < b.len() && !matches!(b[i], b'\r' | b'\n') {
                        i += 1
                    }
                    comments.push(Comment {
                        text: &src[start..i],
                        trailing: !out.is_empty() && !newline,
                        blank_before: breaks > 1,
                    });
                    breaks = 0;
                }
                _ => break,
            }
        }
        let start = i;
        let class = match b.get(i).copied() {
            None => Class::Eof,
            Some(b'"') => {
                i += 1;
                loop {
                    match b.get(i) {
                        None => return Err(unexpected(src, i)),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => {
                            if !matches!(
                                b.get(i + 1),
                                Some(b'"' | b'\\' | b'n' | b'r' | b't' | b'b' | b'f')
                            ) {
                                return Err(unexpected(src, i));
                            }
                            i += 2
                        }
                        _ => i += 1,
                    }
                }
                Class::String
            }
            Some(b'a'..=b'z' | b'A'..=b'Z') => {
                while name_char(&b[i..]) {
                    i += 1
                }
                match &src[start..i] {
                    "let" | "mut" | "if" | "else" | "match" | "return" | "break" | "true"
                    | "false" | "nil" | "import" => Class::Symbol,
                    _ => Class::Name,
                }
            }
            Some(b'0'..=b'9') => {
                digits(b, &mut i);
                if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                    digits(b, &mut i);
                }
                if name_char(&b[i..]) {
                    return Err(unexpected(src, i));
                }
                Class::Number
            }
            Some(b'_') => {
                i += 1;
                if name_char(&b[i..]) {
                    return Err(unexpected(src, start));
                }
                Class::Symbol
            }
            Some(c) => {
                if let Some(op) = [
                    "..=", "..", "#[", "#{", "??", "||", "&&", "|>", ">>", "<=", ">=", "==", "!=",
                ]
                .iter()
                .find(|s| src[i..].starts_with(**s))
                {
                    i += op.len()
                } else if b"+-*/%<>=!,:;|`@[]{}()".contains(&c) {
                    i += 1
                } else {
                    return Err(unexpected(src, i));
                }
                Class::Symbol
            }
        };
        let text = &src[start..i];
        let n = out.len();
        match text {
            "[" | "#[" | "(" | "{" | "#{" => delimiters.push((n, false)),
            "]" | ")" | "}" => {
                delimiters.pop();
            }
            // A single bar only ever delimits lambda parameters, whose commas
            // do not separate the items of the enclosing delimiter.
            "|" => {
                if let Some((_, params)) = delimiters.last_mut() {
                    *params = !*params
                }
            }
            "," => {
                if let Some((k, false)) = delimiters.last() {
                    out[*k].comma = true
                }
            }
            _ => {}
        }
        out.push(Token {
            text,
            offset: start,
            class,
            newline,
            blank: breaks > 1,
            comments,
            comma: false,
        });
        if class == Class::Eof {
            break;
        }
    }
    Ok(out)
}
