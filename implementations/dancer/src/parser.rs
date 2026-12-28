use super::{lexer::*, syntax::*, *};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Default)]
struct Mode {
    lines: bool,
    before_pipe: bool,
    block: bool,
}
const LINE: Mode = Mode {
    lines: true,
    before_pipe: false,
    block: false,
};
const NEST: Mode = Mode {
    lines: false,
    before_pipe: false,
    block: false,
};

fn precedence(s: &str) -> u8 {
    match s {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "==" | "!=" => 4,
        "<" | "<=" | ">" | ">=" => 5,
        "|>" => 6,
        ">>" => 7,
        ".." | "..=" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" | "\x60" => 10,
        _ => 0,
    }
}
fn operator(s: &str) -> bool {
    matches!(precedence(s), 4 | 5 | 9 | 10) && s != "\x60"
}
fn syntax(p: Pos) -> Error {
    Error::new("Syntax", p)
}

/// Operands and patterns may enclose each other this deep.
const MAX_NESTING: usize = 512;
/// The longest chain of operators, suffixes, declarations or alternatives.
/// Every later pass descends the syntax tree natively.
const MAX_CHAIN: u32 = if cfg!(target_family = "wasm") {
    1_000
} else {
    10_000
};

pub struct Parsed {
    pub body: Body,
    pub imports: Vec<(Pos, Name)>,
    pub has_sections: bool,
}

pub fn parse(bytes: &[u8], file: u32) -> Result<Parsed> {
    let tokens = lex(bytes, file)?;
    let mut parser = Parser {
        tokens,
        at: 0,
        numeric: None,
        imports: vec![],
        has_sections: false,
        depth: 0,
        links: 0,
        not_sets: HashMap::new(),
    };
    let body = parser.body("")?;
    if let Some(pos) = parser.numeric {
        return Err(Error::new("Numeric", pos));
    }
    Ok(Parsed {
        body,
        imports: parser.imports,
        has_sections: parser.has_sections,
    })
}

struct Parser {
    has_sections: bool,
    imports: Vec<(Pos, Name)>,
    tokens: Vec<Token>,
    at: usize,
    numeric: Option<Pos>,
    depth: usize,
    links: u32,
    // A brace that failed to parse as a Set, by the index of its first token.
    // Backtracking meets it again and must not repeat the attempt.
    not_sets: HashMap<usize, Error>,
}
impl Parser {
    fn now(&self) -> &Token {
        &self.tokens[self.at]
    }
    fn what(&self) -> &str {
        &self.now().text
    }
    fn pos(&self) -> Pos {
        self.now().pos
    }
    fn take(&mut self) -> Name {
        let t = Name::from(self.what());
        self.at += 1;
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.what() == s {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<()> {
        self.eat(s)
            .then_some(())
            .ok_or_else(|| syntax(self.pos()).because(format!("expected {s:?}")))
    }
    fn name(&mut self) -> Result<Name> {
        if self.now().name() {
            Ok(self.take())
        } else {
            Err(syntax(self.pos()))
        }
    }
    fn followed(&self, s: &str, m: Mode) -> bool {
        self.tokens
            .get(self.at + 1)
            .is_some_and(|t| t.text == s && !(m.lines && t.newline))
    }
    fn literal(&mut self) -> Result<Value> {
        let pos = self.pos();
        let t = self.take();
        Ok(match &*t {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "nil" => Value::Nil,
            x if x.starts_with('"') => Value::string(&x[1..]),
            x if x.contains('.') => {
                let n = x.replace('_', "").parse::<f64>().map_err(|_| syntax(pos))?;
                if !n.is_finite() {
                    self.numeric.get_or_insert(pos);
                }
                Value::Dec(n)
            }
            x => Value::Int(x.replace('_', "").parse().map_err(|_| syntax(pos))?),
        })
    }
    fn body(&mut self, end: &str) -> Result<Body> {
        let mut items = vec![];
        loop {
            while self.eat(";") {}
            if self.what() == end {
                if end != "" {
                    self.at += 1
                }
                return Ok(items);
            }
            let p = self.pos();
            let item = if matches!(self.what(), "return" | "break") {
                let ret = self.take().as_ref() == "return";
                Expr::at(p, Node::Transfer(ret, self.expr(LINE)?))
            } else if self.what() == "@" || (self.now().name() && self.followed(":", LINE)) {
                self.has_sections = true;
                let attr = if self.eat("@") {
                    let a = self.name()?;
                    while self.eat(";") {}
                    Some(a)
                } else {
                    None
                };
                let n = self.name()?;
                self.need(":")?;
                Expr::at(p, Node::Section(attr, n, self.suite(LINE)?))
            } else {
                self.expr(LINE)?
            };
            items.push(item);
            if self.what() != end && self.what() != ";" && !self.now().newline {
                return Err(syntax(self.pos()));
            }
        }
    }
    fn suite(&mut self, m: Mode) -> Result<E> {
        let p = self.pos();
        if self.eat("{") {
            Ok(Expr::at(p, Node::Block(self.body("}")?)))
        } else {
            self.expr(m)
        }
    }
    fn block(&mut self) -> Result<Body> {
        self.need("{")?;
        self.body("}")
    }
    fn expr(&mut self, m: Mode) -> Result<E> {
        Ok(self.raw(m)?.lift())
    }
    fn raw(&mut self, m: Mode) -> Result<E> {
        let p = self.pos();
        if self.eat("let") {
            let mutable = self.eat("mut");
            let pat = self.pat(false)?;
            self.need("=")?;
            let value = self.link(|s| s.expr(m))?;
            return Ok(Expr::at(p, Node::Let(mutable, pat, value)));
        }
        if self.now().name() && self.followed("=", m) {
            let n = self.take();
            self.at += 1;
            let value = self.link(|s| s.expr(m))?;
            return Ok(Expr::at(p, Node::Assign(n, value)));
        }
        self.binary(m, 1)
    }
    fn nest<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth == MAX_NESTING {
            return Err(Error::new("Resource", self.pos()));
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }
    // Count a step that nests the syntax tree without nesting an operand.
    fn link<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.links == MAX_CHAIN {
            return Err(Error::new("Resource", self.pos()));
        }
        self.links += 1;
        let result = parse(self);
        self.links -= 1;
        result
    }
    fn shallow(&self, e: E) -> Result<E> {
        if e.height() > MAX_CHAIN {
            return Err(Error::new("Resource", self.pos()));
        }
        Ok(e)
    }
    fn binary(&mut self, m: Mode, min: u8) -> Result<E> {
        let mut lhs = self.prefix(m)?;
        loop {
            lhs = self.shallow(lhs)?;
            let prec = precedence(self.what());
            if prec < min
                || (m.before_pipe && prec == 6)
                || (m.lines && self.now().newline && !matches!(prec, 1 | 6 | 7))
            {
                break;
            }
            let start = lhs.0;
            let p = self.pos();
            let op = self.take();
            if &*op == ".." && (!self.starts_prefix(m) || matches!(precedence(self.what()), 1..=7))
            {
                lhs = Expr::at(start, Node::Open(p, lhs));
                continue;
            }
            if &*op == "\x60" {
                let q = self.pos();
                let n = self.name()?;
                self.need("\x60")?;
                let rhs = self.binary(m, prec + 1)?;
                lhs = Expr::at(start, Node::Backtick(p, q, n, lhs, rhs));
            } else {
                let mut rhs = if prec == 1 {
                    self.link(|s| s.binary(m, 1))?
                } else {
                    self.binary(m, prec + 1)?
                };
                // The operands of an earlier composition are already lifted.
                if prec == 7 && !matches!(&lhs.1, Node::Binary(_, op, ..) if &**op == ">>") {
                    lhs = lhs.lift()
                }
                if matches!(prec, 6 | 7) {
                    rhs = rhs.lift()
                }
                lhs = Expr::at(start, Node::Binary(p, op, lhs, rhs));
            }
        }
        Ok(lhs)
    }
    fn starts_prefix(&self, m: Mode) -> bool {
        if (m.lines && self.now().newline) || (m.block && self.what() == "{") {
            return false;
        }
        self.now().literal()
            || self.now().name()
            || operator(self.what())
            || matches!(
                self.what(),
                "!" | "(" | "[" | "{" | "#{" | "_" | "|" | "||" | "if" | "match" | "import"
            )
    }
    fn paren_args(&self) -> bool {
        if self.what() != "(" {
            return false;
        }
        let mut depth = 0;
        // A single bar only ever delimits lambda parameters, whose commas do
        // not separate arguments.
        let mut params = false;
        for (i, t) in self.tokens[self.at..].iter().enumerate() {
            match t.text.as_str() {
                "(" | "[" | "{" | "#{" => depth += 1,
                ")" | "]" | "}" if depth == 1 => return i == 1,
                ")" | "]" | "}" => depth -= 1,
                ".." if i == 1 => return true,
                "|" if depth == 1 => params = !params,
                "," if depth == 1 && !params => return true,
                _ => (),
            }
        }
        false
    }
    fn prefix(&mut self, m: Mode) -> Result<E> {
        self.nest(|s| s.operand(m))
    }
    fn operand(&mut self, m: Mode) -> Result<E> {
        let p = self.pos();
        if self.what() == "!" || self.what() == "-" {
            let op = self.take();
            if &*op == "!" || self.starts_prefix(m) && !self.paren_args() {
                return Ok(Expr::at(p, Node::Unary(p, op, self.prefix(m)?)));
            }
            self.at -= 1;
        }
        let mut x = match self.what() {
            "(" => {
                self.at += 1;
                let e = self.raw(NEST)?;
                self.need(")")?;
                e
            }
            "[" => {
                self.at += 1;
                Expr::at(p, Node::List(false, self.items("]", false, NEST)?))
            }
            "{" => {
                self.at += 1;
                let old = self.at;
                let saved_imports = self.imports.len();
                let set = match self.not_sets.get(&old) {
                    Some(e) => Err(e.clone()),
                    None => self.items("}", false, LINE),
                };
                match set {
                    Ok(items) => Expr::at(p, Node::List(true, items)),
                    Err(set_error) => {
                        self.at = old;
                        self.imports.truncate(saved_imports);
                        self.not_sets.insert(old, set_error.clone());
                        // When both parses fail, keep the error from the one
                        // that consumed the longest valid prefix.
                        let body = self.body("}").map_err(|block_error| {
                            if set_error.pos > block_error.pos {
                                set_error
                            } else {
                                block_error
                            }
                        })?;
                        Expr::at(p, Node::Block(body))
                    }
                }
            }
            "#{" => {
                self.at += 1;
                let mut entries = vec![];
                while !self.eat("}") {
                    let pos = self.pos();
                    if self.now().name() && (self.followed(",", NEST) || self.followed("}", NEST)) {
                        let n = self.take();
                        entries.push((
                            pos,
                            Expr::at(pos, Node::Constant(Value::string(&*n))),
                            Expr::at(pos, Node::Name(n)),
                        ));
                    } else {
                        let key = self.expr(NEST)?;
                        self.need(":")?;
                        entries.push((pos, key, self.expr(NEST)?));
                    }
                    if !self.eat(",") {
                        self.need("}")?;
                        break;
                    }
                }
                Expr::at(p, Node::Dict(entries))
            }
            "import" => {
                self.at += 1;
                if !self.what().starts_with('"') {
                    return Err(syntax(self.pos()).because("expected a literal import path"));
                }
                let path = Name::from(&self.take()[1..]);
                let slot = self.imports.len();
                self.imports.push((p, path));
                Expr::at(p, Node::Import(slot))
            }
            "if" => self.conditional(m)?,
            "match" => {
                self.at += 1;
                let subject = self.expr(Mode { block: true, ..m })?;
                self.need("{")?;
                let mut arms = vec![];
                while !self.eat("}") {
                    let pat = self.pat(true)?;
                    let guard = if self.eat("if") {
                        Some(self.expr(Mode {
                            block: true,
                            ..NEST
                        })?)
                    } else {
                        None
                    };
                    arms.push((pat, guard, self.block()?));
                    self.eat(",");
                }
                Expr::at(p, Node::Match(subject, arms))
            }
            "|" | "||" => self.lambda(m)?,
            "_" => {
                self.at += 1;
                Expr::at(p, Node::Placeholder)
            }
            s if operator(s) || self.now().name() => Expr::at(p, Node::Name(self.take())),
            _ if self.now().literal() => Expr::at(p, Node::Constant(self.literal()?)),
            _ => return Err(syntax(p)),
        };
        let mut can_append = false;
        while !m.lines || !self.now().newline {
            x = self.shallow(x)?;
            let q = self.pos();
            // A direct call is located at its callee, and an operator at its
            // own token even inside parentheses.
            let site = match &x.1 {
                Node::Name(n) if operator(n) => x.0,
                _ => p,
            };
            if self.eat("(") {
                x = Expr::at(site, Node::Call(x, self.items(")", true, NEST)?));
                can_append = true;
            } else if self.eat("[") {
                let key = self.expr(NEST)?;
                self.need("]")?;
                x = Expr::at(p, Node::Index(q, x, key));
                can_append = false;
            } else if self.what() == "|" {
                let f = self.lambda(Mode {
                    before_pipe: true,
                    ..m
                })?;
                if let Node::Call(_, args) = &mut x.1 {
                    if can_append {
                        args.push((None, q, f));
                        can_append = false;
                        continue;
                    }
                }
                x = Expr::at(site, Node::Call(x, vec![(None, q, f)]));
                can_append = false;
            } else {
                break;
            }
        }
        Ok(x)
    }
    fn items(&mut self, end: &str, call: bool, m: Mode) -> Result<Items> {
        let mut items = vec![];
        while !self.eat(end) {
            let start = self.pos();
            let spread = self.eat("..").then_some(start);
            let start = self.pos();
            let mut x = self.raw(m)?;
            if matches!(x.1, Node::Placeholder) && spread.is_some() {
                return Err(syntax(x.0));
            }
            if !call || !matches!(x.1, Node::Placeholder) {
                x = x.lift()
            }
            items.push((spread, start, x));
            if !self.eat(",") {
                self.need(end)?;
                break;
            }
        }
        Ok(items)
    }
    fn conditional(&mut self, m: Mode) -> Result<E> {
        let p = self.pos();
        self.need("if")?;
        let pat = if self.eat("let") {
            let pat = self.pat(false)?;
            self.need("=")?;
            Some(pat)
        } else {
            None
        };
        let x = self.expr(Mode { block: true, ..m })?;
        let yes = self.block()?;
        let no = if self.eat("else") {
            let q = self.pos();
            Some(if self.what() == "if" {
                self.link(|s| s.conditional(m))?
            } else {
                Expr::at(q, Node::Block(self.block()?))
            })
        } else {
            None
        };
        Ok(Expr::at(p, Node::If(pat, x, yes, no)))
    }
    fn lambda(&mut self, m: Mode) -> Result<E> {
        let p = self.pos();
        let (ps, r) = if self.eat("||") {
            (vec![], None)
        } else {
            self.need("|")?;
            self.patterns(false, true, &mut HashSet::new())?
        };
        Ok(Expr::at(
            p,
            Node::Lambda(ps, r.map(|(_, n)| n), self.suite(m)?),
        ))
    }
    fn pat(&mut self, matching: bool) -> Result<Pattern> {
        self.pattern(matching, &mut HashSet::new())
    }
    fn unique(&mut self, names: &mut HashSet<Name>) -> Result<Name> {
        let p = self.pos();
        let n = self.name()?;
        if !names.insert(n.clone()) {
            return Err(syntax(p));
        }
        Ok(n)
    }
    fn rest(&mut self, names: &mut HashSet<Name>) -> Result<Name> {
        if self.eat("_") {
            Ok("_".into())
        } else {
            self.unique(names)
        }
    }
    fn patterns(
        &mut self,
        matching: bool,
        params: bool,
        names: &mut HashSet<Name>,
    ) -> Result<(Vec<Pattern>, Option<(usize, Name)>)> {
        let end = if params { "|" } else { "]" };
        let mut ps = vec![];
        let mut rest = None;
        while !self.eat(end) {
            if rest.is_some() && (params || self.what() == "..") {
                return Err(syntax(self.pos()));
            }
            if self.eat("..") {
                rest = Some((ps.len(), self.rest(names)?));
            } else {
                ps.push(self.pattern(matching, names)?)
            }
            if !self.eat(",") {
                self.need(end)?;
                break;
            }
        }
        Ok((ps, rest))
    }
    fn pattern(&mut self, matching: bool, names: &mut HashSet<Name>) -> Result<Pattern> {
        self.nest(|s| s.subpattern(matching, names))
    }
    fn subpattern(&mut self, matching: bool, names: &mut HashSet<Name>) -> Result<Pattern> {
        let p = self.pos();
        let pat = if self.eat("_") {
            P::Wild
        } else if self.eat("[") {
            let (xs, r) = self.patterns(matching, false, names)?;
            P::List(xs, r)
        } else if self.eat("#{") {
            let mut keys = HashSet::new();
            let mut fields = vec![];
            let mut rest = None;
            while !self.eat("}") {
                let pos = self.pos();
                if rest.is_some() {
                    return Err(syntax(pos));
                }
                if self.eat("..") {
                    rest = Some(self.rest(names)?)
                } else {
                    let quoted = self.what().starts_with('"');
                    let n = if quoted {
                        Name::from(&self.take()[1..])
                    } else {
                        self.name()?
                    };
                    if !keys.insert(n.clone()) {
                        return Err(syntax(pos));
                    }
                    let sub = if self.eat(":") {
                        self.pattern(matching, names)?
                    } else {
                        if quoted {
                            return Err(syntax(self.pos()));
                        }
                        if !names.insert(n.clone()) {
                            return Err(syntax(pos));
                        }
                        Pattern(pos, P::Name(n.clone()))
                    };
                    fields.push((n, sub))
                }
                if !self.eat(",") {
                    self.need("}")?;
                    break;
                }
            }
            P::Dict(fields, rest)
        } else if self.now().name() {
            if self.followed("(", NEST) {
                let tag = self.take();
                self.at += 1;
                if !matches!(
                    &*tag,
                    "Integer"
                        | "Decimal"
                        | "Nil"
                        | "Boolean"
                        | "String"
                        | "List"
                        | "Dictionary"
                        | "Set"
                        | "Function"
                        | "LazySequence"
                        | "BoundedRange"
                        | "UnboundedRange"
                ) {
                    return Err(syntax(p));
                }
                let sub = self.pattern(matching, names)?;
                self.need(")")?;
                P::Tag(tag, Box::new(sub))
            } else {
                P::Name(self.unique(names)?)
            }
        } else if matching {
            let neg = self.eat("-");
            let q = self.pos();
            if !self.now().literal() {
                return Err(syntax(q));
            }
            match self.literal()? {
                Value::Int(x) => {
                    let x = if neg { -x } else { x };
                    if matches!(self.what(), ".." | "..=") {
                        let inc = self.take().as_ref() == "..=";
                        let y = if inc
                            || self.what() == "-"
                            || self.what().starts_with(|c: char| c.is_ascii_digit())
                        {
                            let neg = self.eat("-");
                            let q = self.pos();
                            if !self.now().literal() {
                                return Err(syntax(q));
                            }
                            let Value::Int(y) = self.literal()? else {
                                return Err(syntax(q));
                            };
                            Some(if neg { -y } else { y })
                        } else {
                            None
                        };
                        P::Interval(x, y, inc)
                    } else {
                        P::Lit(Value::Int(x))
                    }
                }
                Value::Dec(d) => P::Lit(Value::Dec(if neg { -d } else { d })),
                v if !neg => P::Lit(v),
                _ => return Err(syntax(q)),
            }
        } else {
            return Err(syntax(p));
        };
        Ok(Pattern(p, pat))
    }
}
