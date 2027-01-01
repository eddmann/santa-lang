use super::*;

#[derive(Debug, Clone)]
pub struct Token {
    pub pos: Pos,
    pub text: String,
    pub newline: bool,
}

impl Token {
    pub fn name(&self) -> bool {
        self.text.starts_with(|c: char| c.is_ascii_alphabetic())
            && !matches!(
                &*self.text,
                "let"
                    | "import"
                    | "mut"
                    | "if"
                    | "else"
                    | "match"
                    | "return"
                    | "break"
                    | "true"
                    | "false"
                    | "nil"
            )
    }
    pub fn literal(&self) -> bool {
        self.text
            .starts_with(|c: char| c == '"' || c.is_ascii_digit())
            || matches!(&*self.text, "true" | "false" | "nil")
    }
}
struct Lexer<'a> {
    rest: &'a str,
    pos: Pos,
    cr: bool,
    // What was left before the latest token.
    start: &'a str,
}
impl<'a> Lexer<'a> {
    fn new(text: &'a str, file: u32) -> Self {
        Self {
            rest: text,
            pos: Pos::start(file),
            cr: false,
            start: text,
        }
    }
    fn advance(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        match c {
            '\n' if self.cr => (),
            '\n' | '\r' => {
                self.pos.line += 1;
                self.pos.column = 1
            }
            _ => self.pos.column += 1,
        }
        self.cr = c == '\r';
        Some(c)
    }
    fn continuation(&self) -> bool {
        !self.rest.starts_with("??")
            && self
                .rest
                .starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '?'))
    }
    fn digits(&mut self) {
        while self.rest.starts_with(|c: char| c.is_ascii_digit())
            || (self.rest.starts_with('_')
                && self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
        {
            self.advance();
        }
    }
    fn string(&mut self) -> Result<String> {
        let mut value = String::from("\"");
        loop {
            let pos = self.pos;
            let Some(c) = self.advance() else {
                return Err(Error::new("Syntax", pos));
            };
            match c {
                '"' => return Ok(value),
                '\\' => value.push(match self.advance() {
                    Some(ch @ ('"' | '\\')) => ch,
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('b') => '\x08',
                    Some('f') => '\x0c',
                    _ => return Err(Error::new("Syntax", pos)),
                }),
                _ => value.push(c),
            }
        }
    }
    fn next(&mut self) -> Result<Token> {
        let mut newline = false;
        loop {
            let pos = self.pos;
            let source = self.rest;
            self.start = source;
            match self.advance() {
                None => {
                    return Ok(Token {
                        pos,
                        text: String::new(),
                        newline,
                    })
                }
                Some(' ' | '\t') => continue,
                Some('\n' | '\r') => {
                    newline = true;
                    continue;
                }
                Some('/') if self.rest.starts_with('/') => {
                    while !self.rest.is_empty() && !self.rest.starts_with(['\n', '\r']) {
                        self.advance();
                    }
                    continue;
                }
                Some('"') => {
                    return Ok(Token {
                        pos,
                        text: self.string()?,
                        newline,
                    })
                }
                Some('a'..='z' | 'A'..='Z') => {
                    while self.continuation() {
                        self.advance();
                    }
                }
                Some(c @ ('0'..='9' | '_')) => {
                    if c != '_' {
                        self.digits();
                        if self.rest.starts_with('.')
                            && self.rest.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
                        {
                            self.advance();
                            self.digits();
                        }
                    }
                    if self.continuation() {
                        return Err(Error::new("Syntax", if c == '_' { pos } else { self.pos }));
                    }
                }
                Some(c) => {
                    if let Some(op) = [
                        "..=", "..", "||", "|>", ">>", "&&", "==", "!=", "<=", ">=", "??", "#{",
                        "#[",
                    ]
                    .iter()
                    .find(|s| source.starts_with(**s))
                    {
                        for _ in 1..op.len() {
                            self.advance();
                        }
                    } else if !"()[]{}@|;:,+-*/%!=<>\x60".contains(c) {
                        return Err(Error::new("Syntax", pos));
                    }
                }
            }
            return Ok(Token {
                pos,
                text: source[..source.len() - self.rest.len()].to_owned(),
                newline,
            });
        }
    }
}
fn strip(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}
pub fn lex(bytes: &[u8], file: u32) -> Result<Vec<Token>> {
    let bytes = strip(bytes);
    let text = std::str::from_utf8(bytes).map_err(|e| {
        let valid = std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap();
        let mut lex = Lexer::new(valid, file);
        while lex.advance().is_some() {}
        Error::new("Syntax", lex.pos)
    })?;
    let mut lex = Lexer::new(text, file);
    let mut tokens = Vec::new();
    loop {
        let token = lex.next()?;
        let end = token.text.is_empty();
        tokens.push(token);
        if end {
            return Ok(tokens);
        }
    }
}

/// Every token with its spelling, for a diagnostic. A source that cannot be
/// split has none.
fn spell(source: &[u8]) -> Option<Vec<(Token, &str)>> {
    let mut lex = Lexer::new(std::str::from_utf8(strip(source)).ok()?, 0);
    let mut tokens = vec![];
    loop {
        let token = lex.next().ok()?;
        if token.text.is_empty() {
            return Some(tokens);
        }
        let raw = &lex.start[..lex.start.len() - lex.rest.len()];
        tokens.push((token, raw));
    }
}
/// The token at a position, as written. Without tokens it is one scalar.
/// Empty at the end.
pub fn spelling(source: &[u8], p: Pos) -> &str {
    let at = |pos: Pos| (pos.line, pos.column) == (p.line, p.column);
    if let Some(tokens) = spell(source) {
        let token = tokens.into_iter().find(|(token, _)| at(token.pos));
        return token.map_or("", |(_, raw)| raw);
    }
    let mut lex = Lexer::new(std::str::from_utf8(strip(source)).unwrap_or(""), 0);
    while !at(lex.pos) && lex.advance().is_some() {}
    if lex.cr && lex.rest.starts_with('\n') {
        lex.advance();
    }
    &lex.rest[..lex.rest.chars().next().map_or(0, char::len_utf8)]
}
/// The token after the one at a position, as written.
pub fn following(source: &[u8], p: Pos) -> &str {
    let mut tokens = spell(source).unwrap_or_default().into_iter();
    tokens.find(|(token, _)| (token.pos.line, token.pos.column) == (p.line, p.column));
    tokens.next().map_or("", |(_, raw)| raw)
}
/// The names in a source, in order. A colon follows a section label too, but
/// inside "#{" it follows a key. An attribute is not a name to suggest.
pub fn names(source: &[u8]) -> Vec<String> {
    let tokens = spell(source).unwrap_or_default();
    let mut open = vec![];
    let mut names = vec![];
    for (i, (token, _)) in tokens.iter().enumerate() {
        let near = |i: usize| tokens.get(i).map_or("", |(t, _)| &*t.text);
        match &*token.text {
            t @ ("{" | "#{" | "(" | "[" | "#[") => open.push(t),
            "}" | ")" | "]" => {
                open.pop();
            }
            t if token.name()
                && near(i.wrapping_sub(1)) != "@"
                && (near(i + 1) != ":" || open.last() == Some(&"#{")) =>
            {
                names.push(t.to_owned())
            }
            _ => (),
        }
    }
    names
}
