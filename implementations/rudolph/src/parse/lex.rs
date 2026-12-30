//! The scanner keeps each physical break on the token after it. Whether
//! that break ends a statement depends on the enclosing grammar production.
use super::{ParseError, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Class {
    Name,
    Int,
    Decimal,
    Str,
    Fixed,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Token<'s> {
    pub class: Class,
    pub raw: &'s str,
    pub start: usize,
    pub end: usize,
    pub newline: bool,
}

impl Token<'_> {
    // Scanning has already verified escape syntax.
    pub fn string(self) -> String {
        let mut out = String::new();
        let mut chars = self.raw[1..self.raw.len() - 1].chars();
        while let Some(ch) = chars.next() {
            out.push(if ch == '\\' {
                match chars.next().unwrap() {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    c => c,
                }
            } else {
                ch
            });
        }
        out
    }
}

fn continuation(input: &[u8]) -> bool {
    matches!(
        input.first(),
        Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'?')
    ) && !input.starts_with(b"??")
}

fn digits(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        if s.get(i) == Some(&b'_') && s.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    i
}

pub(super) fn scan(source: &str) -> Result<Vec<Token<'_>>> {
    let s = source.as_bytes();
    let mut i = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let mut newline = false;
    let mut tokens = Vec::new();
    while i < s.len() {
        let start = i;
        let class = match s[i] {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'\r' | b'\n' => {
                newline = true;
                i += 1;
                continue;
            }
            b'/' if s.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < s.len() && !matches!(s[i], b'\r' | b'\n') {
                    i += 1;
                }
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                i += 1;
                while continuation(&s[i..]) {
                    i += 1;
                }
                match &source[start..i] {
                    "let" | "import" | "mut" | "if" | "else" | "match" | "return" | "break"
                    | "true" | "false" | "nil" => Class::Fixed,
                    _ => Class::Name,
                }
            }
            b'_' => {
                i += 1;
                if continuation(&s[i..]) {
                    return Err(ParseError::syntax(start, "an underscore must stand alone"));
                }
                Class::Fixed
            }
            b'0'..=b'9' => {
                i = digits(s, i);
                let class =
                    if s.get(i) == Some(&b'.') && s.get(i + 1).is_some_and(u8::is_ascii_digit) {
                        i = digits(s, i + 1);
                        Class::Decimal
                    } else {
                        Class::Int
                    };
                if continuation(&s[i..]) {
                    return Err(ParseError::syntax(i, "invalid numeric literal"));
                }
                class
            }
            b'"' => {
                i += 1;
                loop {
                    match s.get(i) {
                        None => return Err(ParseError::syntax(i, "missing closing quote")),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => {
                            if !matches!(
                                s.get(i + 1),
                                Some(b'"' | b'\\' | b'n' | b'r' | b't' | b'b' | b'f')
                            ) {
                                return Err(ParseError::syntax(i, "invalid string escape"));
                            }
                            i += 2;
                        }
                        _ => i += 1,
                    }
                }
                Class::Str
            }
            _ => {
                let rest = &source[i..];
                if let Some(op) = [
                    "..=", "..", "??", "||", "|>", ">>", "&&", "==", "!=", "<=", ">=", "#[", "#{",
                ]
                .into_iter()
                .find(|op| rest.starts_with(op))
                {
                    i += op.len();
                } else if b"@,:;=()[]{}!|+-*/%<>`".contains(&s[i]) {
                    i += 1;
                } else {
                    return Err(ParseError::syntax(i, "unrecognized character"));
                }
                Class::Fixed
            }
        };
        tokens.push(Token {
            class,
            raw: &source[start..i],
            start,
            end: i,
            newline,
        });
        newline = false;
    }
    tokens.push(Token {
        class: Class::Fixed,
        raw: "",
        start: i,
        end: i,
        newline,
    });
    Ok(tokens)
}
