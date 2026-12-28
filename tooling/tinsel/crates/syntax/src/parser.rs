//! Concrete syntax, before any placeholder lifting or name resolution.
use crate::lexer::{Class, Token};
use crate::{Error, Result};
use std::collections::HashSet;
use Kind::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Root,
    Block,
    AmbiguousBlock,
    Section,
    Attribute,
    Transfer,
    Binding,
    Atom,
    Import,
    Group,
    Index,
    Call,
    Arguments,
    Trailing,
    Prefix,
    List,
    Set,
    Dictionary,
    Entry,
    Range,
    Binary(u8),
    Lambda,
    Params,
    If,
    Match,
    Arm,
    Tag,
}
#[derive(Debug)]
pub struct Node {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    pub kids: Vec<Node>,
}
impl Node {
    fn new(kind: Kind, start: usize, end: usize, kids: Vec<Node>) -> Self {
        Self {
            kind,
            start,
            end,
            kids,
        }
    }
    fn leaf(i: usize) -> Self {
        Self::new(Atom, i, i + 1, vec![])
    }
    fn hole(&self, t: &[Token]) -> bool {
        match self.kind {
            Group => self.kids[0].hole(t),
            Atom => t[self.start].text == "_",
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Context {
    // A Body ends a complete item at a significant newline. Expressions
    // nested in a collection or group do not inherit this flag.
    body: bool,
    before_block: bool,
    trailing: bool,
}
const BODY: Context = Context {
    body: true,
    before_block: false,
    trailing: false,
};
pub const COALESCE: u8 = 1;
pub const OR: u8 = 2;
pub const AND: u8 = 3;
pub const EQUALITY: u8 = 4;
pub const PIPE: u8 = 6;
pub const COMPOSE: u8 = 7;
const INTERVAL: u8 = 8;
const MAX_DEPTH: usize = 384;
fn prec(op: &str) -> u8 {
    match op {
        "??" => COALESCE,
        "||" => OR,
        "&&" => AND,
        "==" | "!=" => EQUALITY,
        "<" | ">" | "<=" | ">=" => 5,
        "|>" => PIPE,
        ">>" => COMPOSE,
        ".." | "..=" => INTERVAL,
        "+" | "-" => 9,
        "*" | "/" | "%" | "`" => 10,
        _ => 0,
    }
}
fn operator(op: &str) -> bool {
    matches!(
        op,
        "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | ">" | "<=" | ">="
    )
}
pub fn parse(src: &str, t: &[Token]) -> Result<Node> {
    let mut p = Parser {
        src,
        t,
        i: 0,
        depth: 0,
    };
    let kids = p.body("")?;
    Ok(Node::new(Root, 0, p.i, kids))
}
struct Parser<'a, 's> {
    src: &'s str,
    t: &'a [Token<'s>],
    i: usize,
    depth: usize,
}
impl<'s> Parser<'_, 's> {
    fn error(&self, msg: impl Into<String>) -> Error {
        Error::at(self.src, self.t[self.i].offset, msg)
    }
    fn text(&self) -> &'s str {
        self.t[self.i].text
    }
    fn next(&self) -> &'s str {
        self.t.get(self.i + 1).map_or("", |t| t.text)
    }
    /// Whether the name here introduces `=` or `:`. Where a line break ends an
    /// item, it also separates a complete name from either.
    fn introduces(&self, s: &str, c: Context) -> bool {
        self.t[self.i].class == Class::Name
            && self.next() == s
            && !(c.body && self.t[self.i + 1].newline)
    }
    fn take(&mut self, s: &str) -> bool {
        if self.text() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.take(s) {
            Ok(())
        } else {
            Err(self.error(format!("expected '{s}'")))
        }
    }
    fn leaf(&mut self) -> Node {
        let n = Node::leaf(self.i);
        self.i += 1;
        n
    }
    fn name(&mut self) -> Result<Node> {
        if self.t[self.i].class == Class::Name {
            Ok(self.leaf())
        } else {
            Err(self.error("expected a name"))
        }
    }
    fn node(&self, k: Kind, start: usize, kids: Vec<Node>) -> Node {
        Node::new(k, start, self.i, kids)
    }
    fn nested(&mut self, f: impl FnOnce(&mut Self) -> Result<Node>) -> Result<Node> {
        if self.depth >= MAX_DEPTH {
            return Err(self.error("nesting limit exceeded"));
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }
    fn body(&mut self, close: &str) -> Result<Vec<Node>> {
        let mut kids = vec![];
        loop {
            while self.take(";") {}
            if self.text() == close {
                break;
            }
            let start = self.i;
            let n = if self.text() == "@" || self.introduces(":", BODY) {
                let mut parts = vec![];
                if self.take("@") {
                    let attr = self.name()?;
                    parts.push(self.node(Attribute, start, vec![attr]));
                    while self.take(";") {}
                }
                parts.push(self.name()?);
                self.expect(":")?;
                parts.push(self.suite(BODY)?);
                self.node(Section, start, parts)
            } else if self.take("return") || self.take("break") {
                let val = self.expr(BODY)?;
                self.node(Transfer, start, vec![val])
            } else {
                self.expr(BODY)?
            };
            kids.push(n);
            if self.text() != close && self.text() != ";" && !self.t[self.i].newline {
                return Err(self.error("expected a newline or ';' between statements"));
            }
        }
        Ok(kids)
    }
    fn suite(&mut self, c: Context) -> Result<Node> {
        if self.text() == "{" {
            self.block()
        } else {
            self.expr(c)
        }
    }
    fn block(&mut self) -> Result<Node> {
        self.nested(|p| {
            let start = p.i;
            p.expect("{")?;
            let kids = p.body("}")?;
            p.expect("}")?;
            Ok(p.node(Block, start, kids))
        })
    }
    // Use Body line breaks even in the first potential set item.
    // Parsing an ambiguous prefix twice can make nested sets exponential.
    fn brace(&mut self) -> Result<Node> {
        let start = self.i;
        self.i += 1;
        let mut kids = vec![];
        if self.take("}") {
            return Ok(self.node(Set, start, kids));
        }
        if !self.is_body_only() {
            let spread = self.text() == "..";
            kids.push(self.set_element()?);
            if matches!(self.text(), "," | "}") {
                while self.take(",") && self.text() != "}" {
                    kids.push(self.set_element()?);
                }
                self.expect("}")?;
                return Ok(self.node(Set, start, kids));
            }
            if spread || (self.text() != ";" && !self.t[self.i].newline) {
                return Err(self.error("expected a comma or statement separator"));
            }
        }
        kids.extend(self.body("}")?);
        self.expect("}")?;
        Ok(self.node(AmbiguousBlock, start, kids))
    }
    fn is_body_only(&self) -> bool {
        matches!(self.text(), ";" | "return" | "break" | "@") || self.introduces(":", BODY)
    }
    fn set_element(&mut self) -> Result<Node> {
        let start = self.i;
        let spread = self.take("..");
        let value = self.expr(BODY)?;
        if spread {
            if value.hole(self.t) {
                return Err(self.error("cannot spread a placeholder"));
            }
            Ok(self.node(Prefix, start, vec![value]))
        } else {
            Ok(value)
        }
    }
    fn expr(&mut self, c: Context) -> Result<Node> {
        self.nested(|p| {
            let start = p.i;
            if p.take("let") || p.introduces("=", c) {
                let lhs = if start < p.i {
                    p.take("mut");
                    p.pattern(false, &mut HashSet::new())?
                } else {
                    p.name()?
                };
                p.expect("=")?;
                let rhs = p.expr(c)?;
                Ok(p.node(Binding, start, vec![lhs, rhs]))
            } else {
                p.binary(c, COALESCE)
            }
        })
    }
    fn ended(&self, c: Context) -> bool {
        c.body && self.t[self.i].newline && !matches!(self.text(), "|>" | ">>" | "??")
    }
    fn range_end(&self, c: Context) -> bool {
        !self.ended(c)
            && !(c.before_block && self.text() == "{")
            && !matches!(
                self.text(),
                "" | ","
                    | ")"
                    | "]"
                    | "}"
                    | ";"
                    | ":"
                    | "else"
                    | "|>"
                    | ">>"
                    | "??"
                    | "=="
                    | "!="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "&&"
                    | "||"
                    | ".."
                    | "..="
                    | "`"
            )
    }
    fn binary(&mut self, c: Context, min: u8) -> Result<Node> {
        let start = self.i;
        let mut lhs = self.prefix(c)?;
        let mut intervals = 0;
        loop {
            let op = self.text();
            let level = prec(op);
            if level < min || self.ended(c) || c.trailing && level == PIPE {
                break;
            }
            self.i += 1;
            if op == "`" {
                self.name()?;
                self.expect("`")?;
            }
            if level == INTERVAL {
                intervals += 1;
                if intervals >= MAX_DEPTH {
                    return Err(self.error("range nesting limit exceeded"));
                }
            }
            if op == ".." && !self.range_end(c) {
                lhs = self.node(Range, start, vec![lhs]);
                continue;
            }
            // Store a run of peers in order. The grammar fixes association
            // (right for ??, left for other peers). Groups remain explicit.
            let rhs = self.binary(c, level + 1)?;
            if level == INTERVAL {
                lhs = self.node(Range, start, vec![lhs, rhs])
            } else if lhs.kind == Binary(level) {
                lhs.kids.push(rhs);
                lhs.end = self.i;
            } else {
                lhs = self.node(Binary(level), start, vec![lhs, rhs])
            }
        }
        Ok(lhs)
    }
    fn unary_minus(&self, c: Context) -> bool {
        if self.t[self.i + 1].newline && c.body {
            return false;
        }
        let n = self.next();
        if n == "(" {
            let t = &self.t[self.i + 1];
            if t.close == self.i + 2 || t.comma || self.t[self.i + 2].text == ".." {
                return false;
            }
        }
        !matches!(
            n,
            "" | ")"
                | "]"
                | "}"
                | ","
                | ":"
                | ";"
                | "|>"
                | ">>"
                | "??"
                | "else"
                | "`"
                | ".."
                | "..="
                | "&&"
        ) && !(c.before_block && n == "{")
    }
    fn prefix(&mut self, c: Context) -> Result<Node> {
        let start = self.i;
        if self.text() == "!" || self.text() == "-" && self.unary_minus(c) {
            self.i += 1;
            let value = self.nested(|p| p.prefix(c))?;
            return Ok(self.node(Prefix, start, vec![value]));
        }
        let mut n = match self.text() {
            "(" => {
                self.i += 1;
                let inside = self.expr(Context::default())?;
                self.expect(")")?;
                self.node(Group, start, vec![inside])
            }
            "[" => self.items(List, "]")?,
            "#{" => self.items(Dictionary, "}")?,
            "{" => self.brace()?,
            "|" | "||" => self.lambda(c, false)?,
            "if" => self.conditional(c)?,
            "match" => self.match_expr(c)?,
            "import" => {
                self.i += 1;
                if self.t[self.i].class != Class::String {
                    return Err(self.error("expected a string literal after import"));
                }
                let path = self.leaf();
                self.node(Import, start, vec![path])
            }
            "true" | "false" | "nil" | "_" => self.leaf(),
            op if operator(op)
                || matches!(
                    self.t[self.i].class,
                    Class::Name | Class::String | Class::Number
                ) =>
            {
                self.leaf()
            }
            _ => return Err(self.error("expected an expression")),
        };
        let mut count = 0;
        while !self.ended(c) {
            n = match self.text() {
                "(" => {
                    let args = self.items(Call, ")")?;
                    self.node(Call, start, vec![n, args])
                }
                "[" => {
                    self.i += 1;
                    let inner = self.expr(Context::default())?;
                    self.expect("]")?;
                    self.node(Index, start, vec![n, inner])
                }
                "|" => {
                    let f = self.lambda(c, true)?;
                    self.node(Trailing, start, vec![n, f])
                }
                _ => break,
            };
            count += 1;
            if count >= MAX_DEPTH {
                return Err(self.error("postfix nesting limit exceeded"));
            }
        }
        Ok(n)
    }
    fn items(&mut self, kind: Kind, close: &str) -> Result<Node> {
        let start = self.i;
        self.i += 1;
        let mut entries = vec![];
        while self.text() != close {
            let at = self.i;
            let spread = kind != Dictionary && self.take("..");
            let x = self.expr(Context::default())?;
            entries.push(if spread {
                if x.hole(self.t) {
                    return Err(self.error("cannot spread a placeholder"));
                }
                self.node(Prefix, at, vec![x])
            } else if kind == Dictionary {
                if self.take(":") {
                    let value = self.expr(Context::default())?;
                    self.node(Entry, at, vec![x, value])
                } else if x.kind == Atom && self.t[at].class == Class::Name {
                    x
                } else {
                    return Err(self.error("expected dictionary key and value"));
                }
            } else {
                x
            });
            if !self.take(",") {
                break;
            }
        }
        self.expect(close)?;
        Ok(self.node(if kind == Call { Arguments } else { kind }, start, entries))
    }

    fn lambda(&mut self, c: Context, trailing: bool) -> Result<Node> {
        let start = self.i;
        let params = if self.take("||") {
            self.node(Params, start, vec![])
        } else {
            self.pattern_list(Params, false, &mut HashSet::new())?
        };
        let body = self.suite(Context {
            trailing: trailing || c.trailing,
            ..c
        })?;
        Ok(self.node(Lambda, start, vec![params, body]))
    }
    fn conditional(&mut self, c: Context) -> Result<Node> {
        let start = self.i;
        self.expect("if")?;
        if self.text() == "let" && self.next() == "mut" {
            return Err(self.error("expected an immutable if-let pattern"));
        }
        let condition = self.expr(Context {
            before_block: true,
            ..c
        })?;
        let mut kids = vec![condition, self.block()?];
        if self.take("else") {
            kids.push(if self.text() == "if" {
                self.nested(|p| p.conditional(c))?
            } else {
                self.block()?
            })
        }
        Ok(self.node(If, start, kids))
    }
    fn match_expr(&mut self, c: Context) -> Result<Node> {
        let start = self.i;
        self.expect("match")?;
        let mut kids = vec![self.expr(Context {
            before_block: true,
            ..c
        })?];
        self.expect("{")?;
        while self.text() != "}" {
            let arm = self.i;
            let mut pieces = vec![self.pattern(true, &mut HashSet::new())?];
            if self.take("if") {
                pieces.push(self.expr(Context {
                    before_block: true,
                    ..Context::default()
                })?);
            }
            pieces.push(self.block()?);
            kids.push(self.node(Arm, arm, pieces));
            self.take(",");
        }
        self.expect("}")?;
        Ok(self.node(Match, start, kids))
    }
    fn bind(&mut self, names: &mut HashSet<&'s str>) -> Result<Node> {
        if self.text() == "_" {
            return Ok(self.leaf());
        }
        if !names.insert(self.text()) {
            return Err(self.error("duplicate binding"));
        }
        self.name()
    }
    fn pattern_list(
        &mut self,
        kind: Kind,
        matching: bool,
        names: &mut HashSet<&'s str>,
    ) -> Result<Node> {
        let start = self.i;
        let close = match kind {
            Params => "|",
            List => "]",
            _ => "}",
        };
        self.i += 1;
        let mut kids = vec![];
        let mut rest = false;
        let mut keys = HashSet::new();
        while self.text() != close {
            let at = self.i;
            if rest && kind != List {
                return Err(self.error("rest must be last"));
            }
            let part = if self.take("..") {
                if rest {
                    return Err(self.error("repeated rest pattern"));
                }
                rest = true;
                let x = self.bind(names)?;
                self.node(Prefix, at, vec![x])
            } else if kind == Dictionary {
                let string = self.t[at].class == Class::String;
                // No escape produces a character permitted in an identifier.
                // For quoted keys each legal escape has a unique spelling
                // except for literal control characters.
                let key = if string {
                    decode_string(self.text())
                } else {
                    self.text().to_owned()
                };
                if !keys.insert(key) {
                    return Err(self.error("duplicate pattern key"));
                }
                if !string && self.next() != ":" {
                    // The field is a key too, so `_` cannot stand for it.
                    if self.t[at].class != Class::Name {
                        return Err(self.error("expected a field name"));
                    }
                    self.bind(names)?
                } else {
                    let k = if string { self.leaf() } else { self.name()? };
                    self.expect(":")?;
                    let value = self.pattern(matching, names)?;
                    self.node(Entry, at, vec![k, value])
                }
            } else {
                self.pattern(matching, names)?
            };
            kids.push(part);
            if !self.take(",") {
                break;
            }
        }
        self.expect(close)?;
        Ok(self.node(kind, start, kids))
    }
    fn signed(&mut self, decimal: bool) -> Result<Node> {
        let start = self.i;
        let neg = self.take("-");
        if self.t[self.i].class != Class::Number || !decimal && self.text().contains('.') {
            return Err(self.error("expected integer pattern"));
        }
        let n = self.leaf();
        Ok(if neg {
            self.node(Prefix, start, vec![n])
        } else {
            n
        })
    }
    fn pattern(&mut self, matching: bool, names: &mut HashSet<&'s str>) -> Result<Node> {
        self.nested(|p| {
            let start = p.i;
            match p.text() {
                "[" => p.pattern_list(List, matching, names),
                "#{" => p.pattern_list(Dictionary, matching, names),
                "true" | "false" | "nil" if matching => Ok(p.leaf()),
                _ if matching && p.t[start].class == Class::String => Ok(p.leaf()),
                _ if matching && (p.t[start].class == Class::Number || p.text() == "-") => {
                    let x = p.signed(true)?;
                    if p.t[p.i - 1].text.contains('.') || !matches!(p.text(), ".." | "..=") {
                        return Ok(x);
                    }
                    let end_required = p.text() == "..=";
                    p.i += 1;
                    let mut bounds = vec![x];
                    if end_required || p.text() == "-" || p.t[p.i].class == Class::Number {
                        bounds.push(p.signed(false)?)
                    }
                    Ok(p.node(Range, start, bounds))
                }
                tag if p.t[start].class == Class::Name && p.next() == "(" => {
                    if !matches!(
                        tag,
                        "Nil"
                            | "Boolean"
                            | "Integer"
                            | "Decimal"
                            | "String"
                            | "List"
                            | "Set"
                            | "Dictionary"
                            | "BoundedRange"
                            | "UnboundedRange"
                            | "LazySequence"
                            | "Function"
                    ) {
                        return Err(p.error("unknown pattern tag"));
                    }
                    p.i += 2;
                    let inner = p.pattern(matching, names)?;
                    p.expect(")")?;
                    Ok(p.node(Tag, start, vec![inner]))
                }
                _ => p.bind(names),
            }
        })
    }
}
/// Decode a complete, lexically validated String token.
pub fn decode_string(raw: &str) -> String {
    let mut chars = raw[1..raw.len() - 1].chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            match chars.next().unwrap() {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\x08',
                'f' => '\x0c',
                c => c,
            }
        } else {
            c
        });
    }
    out
}
