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
}
impl<'a> Lexer<'a> {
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
pub fn lex(bytes: &[u8], file: u32) -> Result<Vec<Token>> {
    let mut lex = Lexer {
        rest: "",
        pos: Pos::start(file),
        cr: false,
    };
    let decoded = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
    lex.rest = match decoded {
        Ok(s) => s,
        Err(e) => {
            let start = if bytes.starts_with(b"\xef\xbb\xbf") {
                3
            } else {
                0
            };
            lex.rest = std::str::from_utf8(&bytes[start..start + e.valid_up_to()]).unwrap();
            while lex.advance().is_some() {}
            return Err(Error::new("Syntax", lex.pos));
        }
    };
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
