//! Santa 2.0 syntax. Offsets are UTF-8 byte offsets into the original
//! source (including the optional initial BOM). End offsets are exclusive.

pub type Program = Vec<Expr>;

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub start: usize,
    pub end: usize,
    /// Diagnostic token, e.g. the operator in a binary expression.
    pub at: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Lit(Literal),
    Import(String),
    Name(String),
    Operator(String),
    Hole,
    List(Vec<Arg>),
    Set(Vec<Arg>),
    Dict(Vec<(Expr, Expr)>),
    Block(Program),
    Let(bool, Pattern, Box<Expr>), // mutable, pattern, initializer
    Assign(String, Box<Expr>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>), // includes |>, >>, &&, ||, ??
    Range(Box<Expr>, Option<Box<Expr>>, bool), // inclusive
    Backtick(String, usize, Box<Expr>, Box<Expr>), // name and its offset
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Arg>),
    Lambda(Vec<Pattern>, Box<Expr>),
    If(Option<Pattern>, Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    Match(Box<Expr>, Vec<Arm>),
    Return(Box<Expr>),
    Break(Box<Expr>),
    Section(Option<String>, String, Box<Expr>), // attribute, name, suite
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    // This includes the spread token. The expression starts after it.
    pub start: usize,
    pub spread: bool,
    pub expr: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Literal {
    Nil,
    Bool(bool),
    Int(String),
    Decimal(f64),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pattern {
    pub start: usize,
    pub end: usize,
    pub kind: Pat,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Pat {
    Name(String),
    Wild,
    Rest(Option<String>),
    Tag(String, Box<Pattern>),
    Lit(Literal),
    Range(String, Option<String>, bool),
    List(Vec<Pattern>),
    Dict(Vec<(String, Pattern)>, Option<Box<Pattern>>), // fields, rest
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub code: &'static str,
    pub at: usize,
    /// File-local location and relative path of a dependency with an error.
    pub site: Option<(u64, String)>,
    pub message: String,
}

#[path = "parse/expand.rs"]
mod expand;
#[path = "parse/lex.rs"]
mod lex;
#[path = "parse/pattern.rs"]
mod pattern;

use self::lex::{Class, Token};
type Result<T> = std::result::Result<T, ParseError>;

impl ParseError {
    // Only the position matters here. [`explain`] finds the words.
    fn syntax(at: usize) -> Self {
        Self {
            site: None,
            code: "Syntax",
            at,
            message: String::new(),
        }
    }
    pub(crate) fn encoding(at: usize) -> Self {
        Self {
            message: "The program is not valid UTF-8.".into(),
            ..Self::syntax(at)
        }
    }
}

/// Name the token at a syntax error, or the single scalar where scanning
/// stopped. Only the first line of a longer token appears.
fn explain(mut error: ParseError, source: &str, tokens: &[Token]) -> ParseError {
    if error.code == "Syntax" {
        let token = tokens.iter().find(|token| token.start == error.at);
        let scalar = source[error.at..].chars().next().map(String::from);
        let raw = token.map_or(scalar.as_deref().unwrap_or(""), |token| token.raw);
        error.message = match raw.lines().next() {
            Some(line) => format!("Did not expect `{line}` here."),
            None => "The program ends too early.".into(),
        };
    }
    error
}

/// A token as a diagnostic quotes it. An unreadable source has none.
#[allow(dead_code)] // The build script never reports a program's errors.
pub(crate) struct Word<'s> {
    pub raw: &'s str,
    pub start: usize,
    pub name: bool,
}
#[allow(dead_code)]
pub(crate) fn tokens(source: &str) -> Vec<Word<'_>> {
    let word = |token: Token<'_>| Word {
        raw: &source[token.start..token.end],
        start: token.start,
        name: token.class == Class::Name,
    };
    let tokens = lex::scan(source).unwrap_or_default();
    tokens.into_iter().map(word).collect()
}

/// Parsing (including pattern validation) must succeed before reporting an
/// overflowing literal. The scanner likewise runs to completion before parsing.
#[allow(dead_code)] // The compiler build script consumes parse_unit directly.
pub fn parse(source: &str) -> Result<Program> {
    Ok(parse_unit(source, 0)?.0)
}

/// An import site, the decoded path and the path as written.
pub(crate) type Import = (usize, String, String);

pub(crate) fn parse_unit(source: &str, base: usize) -> Result<(Program, Vec<Import>)> {
    let shift = |mut e: ParseError| {
        e.at += base;
        e
    };
    let mut tokens = lex::scan(source).map_err(|e| shift(explain(e, source, &[])))?;
    if base != 0 {
        for token in &mut tokens {
            token.start += base;
            token.end += base;
        }
    }
    let mut parser = Parser {
        tokens,
        imports: vec![],
        i: 0,
        overflow: None,
        depth: 0,
    };
    let mut program = match parser.body("") {
        Ok(program) => program,
        Err(mut e) => {
            // Name the token in the file's own offsets.
            e.at -= base;
            for token in &mut parser.tokens {
                token.start -= base;
            }
            return Err(shift(explain(e, source, &parser.tokens)));
        }
    };
    if let Some(at) = parser.overflow {
        return Err(ParseError {
            site: None,
            code: "Numeric",
            at,
            message: "This number is out of range.".into(),
        });
    }
    expand::program(&mut program);
    Ok((program, parser.imports))
}

struct Parser<'s> {
    imports: Vec<Import>,
    tokens: Vec<Token<'s>>,
    i: usize,
    overflow: Option<usize>,
    depth: usize,
}

/// Boundaries belong to the current delimiter depth. Entering another
/// delimiter resets them, and a nested Body restores significant newlines.
#[derive(Clone, Copy, Default)]
struct Context {
    lines: bool,
    before_block: bool,
    trailing: bool,
}

const NESTED: Context = Context {
    lines: false,
    before_block: false,
    trailing: false,
};
const BODY: Context = Context {
    lines: true,
    ..NESTED
};

impl Context {
    fn stops(self, next: Token<'_>) -> bool {
        (self.lines && next.newline && !matches!(next.raw, "|>" | ">>" | "??" | "else"))
            || (self.trailing && next.raw == "|>")
            || (self.before_block && next.raw == "{")
    }
}

fn operator(raw: &str) -> bool {
    matches!(
        raw,
        "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | "<=" | ">" | ">="
    )
}

fn starts_prefix(t: Token<'_>) -> bool {
    t.class != Class::Fixed
        || operator(t.raw)
        || matches!(
            t.raw,
            "!" | "nil"
                | "true"
                | "false"
                | "_"
                | "("
                | "["
                | "{"
                | "#["
                | "#{"
                | "|"
                | "||"
                | "if"
                | "match"
                | "import"
        )
}

fn precedence(op: &str) -> u8 {
    match op {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "==" | "!=" => 4,
        "<" | "<=" | ">" | ">=" => 5,
        "|>" => 6,
        ">>" => 7,
        ".." | "..=" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" | "`" => 10,
        _ => 0,
    }
}

impl<'s> Parser<'s> {
    fn cur(&self) -> Token<'s> {
        self.tokens[self.i]
    }

    fn next(&self) -> Token<'s> {
        self.tokens
            .get(self.i + 1)
            .copied()
            .unwrap_or_else(|| self.cur())
    }

    fn end(&self) -> usize {
        self.tokens[self.i - 1].end
    }

    fn error(&self) -> ParseError {
        ParseError::syntax(self.cur().start)
    }

    fn bump(&mut self) -> Token<'s> {
        let token = self.cur();
        debug_assert!(!token.raw.is_empty());
        self.i += 1;
        token
    }

    fn eat(&mut self, raw: &str) -> bool {
        if self.cur().raw == raw {
            self.bump();
            true
        } else {
            false
        }
    }

    fn require(&mut self, raw: &str) -> Result<()> {
        if self.eat(raw) {
            Ok(())
        } else {
            Err(self.error())
        }
    }

    fn name(&mut self) -> Result<Token<'s>> {
        if self.cur().class == Class::Name {
            Ok(self.bump())
        } else {
            Err(self.error())
        }
    }

    fn node(&self, start: usize, kind: Kind) -> Expr {
        Expr {
            start,
            end: self.end(),
            at: start,
            kind,
        }
    }

    fn literal(&mut self, negative: bool) -> Result<Literal> {
        let token = self.cur();
        let value = match token.class {
            Class::Int | Class::Decimal => {
                let mut text = token.raw.replace('_', "");
                if negative {
                    text.insert(0, '-');
                }
                if token.class == Class::Int {
                    Literal::Int(text)
                } else {
                    let n: f64 = text.parse().expect("scanned decimal");
                    if !n.is_finite() {
                        self.overflow.get_or_insert(token.start);
                    }
                    Literal::Decimal(if n == 0.0 { 0.0 } else { n })
                }
            }
            _ if negative => return Err(self.error()),
            Class::Str => Literal::Str(token.string()),
            _ => match token.raw {
                "nil" => Literal::Nil,
                "true" => Literal::Bool(true),
                "false" => Literal::Bool(false),
                _ => return Err(self.error()),
            },
        };
        self.bump();
        Ok(value)
    }

    fn body(&mut self, close: &str) -> Result<Program> {
        let mut body = Program::new();
        loop {
            let separator = self.cur().newline || self.cur().raw == ";";
            while self.eat(";") {}
            if self.cur().raw == close {
                if !close.is_empty() {
                    self.bump();
                }
                return Ok(body);
            }
            if self.cur().raw.is_empty() {
                return Err(self.error());
            }
            if !body.is_empty() && !separator {
                return Err(self.error());
            }
            body.push(self.item()?);
        }
    }

    fn is_section(&self) -> bool {
        self.cur().raw == "@"
            || (self.cur().class == Class::Name && self.next().raw == ":" && !self.next().newline)
    }

    fn item(&mut self) -> Result<Expr> {
        let first = self.cur();
        let kind = if self.is_section() {
            let attribute = if self.eat("@") {
                let attr = self.name()?.raw.to_owned();
                while self.eat(";") {}
                Some(attr)
            } else {
                None
            };
            let name = self.name()?.raw.to_owned();
            self.require(":")?;
            Kind::Section(attribute, name, Box::new(self.suite(BODY)?))
        } else if self.eat("return") {
            Kind::Return(Box::new(self.expr(BODY)?))
        } else if self.eat("break") {
            Kind::Break(Box::new(self.expr(BODY)?))
        } else {
            return self.expr(BODY);
        };
        Ok(self.node(first.start, kind))
    }

    fn suite(&mut self, context: Context) -> Result<Expr> {
        if self.cur().raw == "{" {
            self.block()
        } else {
            self.expr(context)
        }
    }

    fn block(&mut self) -> Result<Expr> {
        let start = self.cur().start;
        self.require("{")?;
        let body = self.body("}")?;
        Ok(self.node(start, Kind::Block(body)))
    }

    fn check_depth(&self, extra: usize) -> Result<()> {
        if self.depth + extra > 256 {
            return Err(ParseError {
                site: None,
                code: "Resource",
                at: self.cur().start,
                message: "The program is nested too deeply.".into(),
            });
        }
        Ok(())
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.check_depth(1)?;
        self.depth += 1;
        let value = parse(self);
        self.depth -= 1;
        value
    }

    fn expr(&mut self, context: Context) -> Result<Expr> {
        self.nested(|parser| parser.expression(context))
    }

    fn expression(&mut self, context: Context) -> Result<Expr> {
        let first = self.cur();
        let kind = if self.eat("let") {
            let mutable = self.eat("mut");
            let binding = self.binding()?;
            self.require("=")?;
            Kind::Let(mutable, binding, Box::new(self.expr(context)?))
        } else if first.class == Class::Name
            && self.next().raw == "="
            && !context.stops(self.next())
        {
            self.bump();
            self.bump();
            Kind::Assign(first.raw.to_owned(), Box::new(self.expr(context)?))
        } else {
            return self.binary(context, 1);
        };
        Ok(self.node(first.start, kind))
    }

    fn binary(&mut self, context: Context, minimum: u8) -> Result<Expr> {
        let mut left = self.prefix(context)?;
        let mut chain = 0;
        loop {
            let op = self.cur();
            let priority = precedence(op.raw);
            if priority < minimum || context.stops(op) {
                return Ok(left);
            }
            chain += 1;
            self.check_depth(chain)?;
            self.bump();
            let start = left.start;
            let kind = match op.raw {
                ".." | "..=" => {
                    let next = self.cur();
                    let open = op.raw == ".."
                        && (!starts_prefix(next)
                            || context.stops(next)
                            || matches!(next.raw, "<" | "<=" | ">" | ">=" | "==" | "!=" | "||"));
                    let end = if open {
                        None
                    } else {
                        Some(Box::new(self.nested(|p| p.binary(context, priority + 1))?))
                    };
                    Kind::Range(Box::new(left), end, op.raw == "..=")
                }
                "`" => {
                    let name = self.name()?;
                    self.require("`")?;
                    let right = self.nested(|p| p.binary(context, priority + 1))?;
                    Kind::Backtick(
                        name.raw.to_owned(),
                        name.start,
                        Box::new(left),
                        Box::new(right),
                    )
                }
                _ => {
                    let right =
                        self.nested(|p| p.binary(context, priority + u8::from(op.raw != "??")))?;
                    Kind::Binary(op.raw.to_owned(), Box::new(left), Box::new(right))
                }
            };
            left = Expr {
                start,
                end: self.end(),
                at: op.start,
                kind,
            };
        }
    }

    fn prefix(&mut self, context: Context) -> Result<Expr> {
        let first = self.cur();
        if first.raw == "!"
            || (first.raw == "-" && starts_prefix(self.next()) && !context.stops(self.next()))
        {
            self.bump();
            let operand = if first.raw == "-" && self.cur().raw == "(" {
                // Parse once, deciding between a grouped unary operand and
                // a subtraction call when the argument list is complete.
                let open = self.bump();
                let (mut args, comma) = self.items(")")?;
                if comma || args.len() != 1 || args[0].spread {
                    let op = Expr {
                        start: first.start,
                        end: first.end,
                        at: first.start,
                        kind: Kind::Operator("-".into()),
                    };
                    let call = self.call(op, args);
                    return self.postfix(call, context, true);
                }
                let mut inner = args.pop().unwrap().expr;
                inner.start = open.start;
                inner.end = self.end();
                self.postfix(inner, context, false)?
            } else {
                self.nested(|p| p.prefix(context))?
            };
            return Ok(self.node(
                first.start,
                Kind::Unary(first.raw.into(), Box::new(operand)),
            ));
        }
        let primary = self.primary(context)?;
        self.postfix(primary, context, false)
    }

    fn primary(&mut self, context: Context) -> Result<Expr> {
        let first = self.cur();
        let kind = match first.raw {
            "_" => {
                self.bump();
                Kind::Hole
            }
            "(" => {
                self.bump();
                let mut expr = self.expr(NESTED)?;
                self.require(")")?;
                expr.start = first.start;
                expr.end = self.end();
                return Ok(expr);
            }
            "[" => {
                self.bump();
                Kind::List(self.items("]")?.0)
            }
            "#[" => {
                self.bump();
                Kind::Set(self.items("]")?.0)
            }
            "#{" => {
                self.bump();
                self.dictionary()?
            }
            "{" => return self.block(),
            "import" => {
                self.bump();
                if self.cur().class != Class::Str {
                    return Err(self.error());
                }
                let written = self.bump();
                let path = written.string();
                self.imports
                    .push((first.start, path.clone(), written.raw.to_owned()));
                Kind::Import(path)
            }
            "if" => return self.conditional(context),
            "match" => return self.match_expr(context),
            "|" | "||" => return self.lambda(context),
            _ if first.class == Class::Name => Kind::Name(self.bump().raw.to_owned()),
            _ if operator(first.raw) => Kind::Operator(self.bump().raw.to_owned()),
            "true" | "false" | "nil" => Kind::Lit(self.literal(false)?),
            _ if first.class != Class::Fixed => Kind::Lit(self.literal(false)?),
            _ => return Err(self.error()),
        };
        Ok(self.node(first.start, kind))
    }

    fn call(&self, callee: Expr, args: Vec<Arg>) -> Expr {
        let at = if matches!(callee.kind, Kind::Operator(_)) {
            callee.at
        } else {
            callee.start
        };
        Expr {
            start: callee.start,
            end: self.end(),
            at,
            kind: Kind::Call(Box::new(callee), args),
        }
    }

    fn postfix(&mut self, mut left: Expr, context: Context, mut append: bool) -> Result<Expr> {
        let mut chain = 0;
        while !context.stops(self.cur()) && matches!(self.cur().raw, "(" | "[" | "|") {
            chain += 1;
            self.check_depth(chain)?;
            if self.eat("(") {
                let (args, _) = self.items(")")?;
                left = self.call(left, args);
                append = true;
                continue;
            }
            if self.eat("[") {
                let at = self.tokens[self.i - 1].start;
                let index = self.expr(NESTED)?;
                self.require("]")?;
                left = Expr {
                    start: left.start,
                    at,
                    end: self.end(),
                    kind: Kind::Index(Box::new(left), Box::new(index)),
                };
            } else if self.cur().raw == "|" {
                let expr = self.lambda(Context {
                    trailing: true,
                    ..context
                })?;
                let arg = Arg {
                    start: expr.start,
                    spread: false,
                    expr,
                };
                if append {
                    let Kind::Call(_, args) = &mut left.kind else {
                        unreachable!()
                    };
                    args.push(arg);
                    left.end = self.end();
                } else {
                    left = self.call(left, vec![arg]);
                }
            } else {
                break;
            }
            append = false;
        }
        Ok(left)
    }

    fn lambda(&mut self, context: Context) -> Result<Expr> {
        let first = self.bump();
        let params = if first.raw == "||" {
            Vec::new()
        } else {
            self.parameters()?
        };
        let body = self.suite(context)?;
        Ok(self.node(first.start, Kind::Lambda(params, Box::new(body))))
    }

    fn conditional(&mut self, context: Context) -> Result<Expr> {
        let start = self.bump().start;
        let binding = if self.eat("let") {
            let pattern = self.binding()?;
            self.require("=")?;
            Some(pattern)
        } else {
            None
        };
        let condition = self.expr(Context {
            before_block: true,
            ..context
        })?;
        let then_branch = self.block()?;
        let alternative = if self.eat("else") {
            Some(Box::new(if self.cur().raw == "if" {
                self.nested(|p| p.conditional(context))?
            } else {
                self.block()?
            }))
        } else {
            None
        };
        Ok(self.node(
            start,
            Kind::If(
                binding,
                Box::new(condition),
                Box::new(then_branch),
                alternative,
            ),
        ))
    }

    fn match_expr(&mut self, context: Context) -> Result<Expr> {
        let start = self.bump().start;
        let subject = self.expr(Context {
            before_block: true,
            ..context
        })?;
        self.require("{")?;
        let mut arms = Vec::new();
        while !self.eat("}") {
            let pattern = self.arm_pattern()?;
            let guard = if self.eat("if") {
                Some(self.expr(Context {
                    before_block: true,
                    ..NESTED
                })?)
            } else {
                None
            };
            let body = self.block()?;
            arms.push(Arm {
                pattern,
                guard,
                body,
            });
            self.eat(",");
        }
        Ok(self.node(start, Kind::Match(Box::new(subject), arms)))
    }

    fn spreadable(&mut self) -> Result<Arg> {
        let start = self.cur().start;
        let spread = self.eat("..");
        let expr = self.expr(NESTED)?;
        if spread && matches!(expr.kind, Kind::Hole) {
            return Err(ParseError::syntax(expr.at));
        }
        Ok(Arg {
            start,
            spread,
            expr,
        })
    }

    fn items(&mut self, close: &str) -> Result<(Vec<Arg>, bool)> {
        let mut args = Vec::new();
        let mut comma = false;
        while !self.eat(close) {
            args.push(self.spreadable()?);
            if !self.eat(",") {
                self.require(close)?;
                break;
            }
            comma = true;
        }
        Ok((args, comma))
    }

    fn dictionary(&mut self) -> Result<Kind> {
        let mut entries = Vec::new();
        while !self.eat("}") {
            let first = self.cur();
            let key = self.expr(NESTED)?;
            let pair = if self.eat(":") {
                (key, self.expr(NESTED)?)
            } else if first.class == Class::Name && key.end == first.end {
                (
                    self.node(first.start, Kind::Lit(Literal::Str(first.raw.to_owned()))),
                    key,
                )
            } else {
                return Err(self.error());
            };
            entries.push(pair);
            if !self.eat(",") {
                self.require("}")?;
                break;
            }
        }
        Ok(Kind::Dict(entries))
    }
}

#[cfg(test)]
#[path = "parse/tests.rs"]
mod tests;
