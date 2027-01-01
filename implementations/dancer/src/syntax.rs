use super::*;
use num_bigint::BigInt;

#[derive(Clone, Debug)]
pub struct Pattern(pub Pos, pub P);
#[derive(Clone, Debug)]
pub enum P {
    Name(Name),
    Wild,
    Lit(Value),
    Interval(BigInt, Option<BigInt>, bool),
    Tag(Name, Box<Pattern>),
    List(Vec<Pattern>, Option<(usize, Name)>),
    Dict(Vec<(Name, Pattern)>, Option<Name>),
}
impl Pattern {
    pub fn names(&self, v: &mut Vec<Name>) {
        match &self.1 {
            P::Name(n) => v.push(n.clone()),
            P::Tag(_, p) => p.names(v),
            P::List(items, r) => {
                for p in items {
                    p.names(v)
                }
                if let Some((_, n)) = r {
                    v.push(n.clone())
                }
            }
            P::Dict(items, r) => {
                for (_, p) in items {
                    p.names(v)
                }
                if let Some(n) = r {
                    v.push(n.clone())
                }
            }
            _ => (),
        }
    }
}

/// The last field is the height of the tree below.
#[derive(Clone)]
pub struct Expr(pub Pos, pub Node, u32);
pub type E = Box<Expr>;
// The spread operator, the first token of the operand and the operand itself.
// A parenthesised operand starts before its own diagnostic site.
pub type Items = Vec<(Option<Pos>, Pos, E)>;
pub type Body = Vec<E>;
pub type Arm = (Pattern, Option<E>, Body);

#[derive(Clone)]
pub enum Node {
    Import(usize),
    Constant(Value),
    Name(Name),
    Placeholder,
    Unary(Pos, Name, E),
    Binary(Pos, Name, E, E),
    Open(Pos, E),
    Backtick(Pos, Pos, Name, E, E),
    Call(E, Items),
    Index(Pos, E, E),
    List(bool, Items),
    Dict(Vec<(Pos, E, E)>),
    Lambda(Vec<Pattern>, Option<Name>, E),
    Let(bool, Pattern, E),
    Assign(Name, E),
    Block(Body),
    If(Option<Pattern>, E, Body, Option<E>),
    Match(E, Vec<Arm>),
    Transfer(bool, E),
    // Keep whether the suite starts with a brace. Grouping erases this
    // distinction in an expression, but the runner requires it for tests.
    Section(Option<Name>, Name, bool, E),
}
impl Node {
    fn height(&self) -> u32 {
        use Node::*;
        let all = |body: &Body| body.iter().map(|e| e.2).max().unwrap_or(0);
        let items = |xs: &Items| xs.iter().map(|x| x.2 .2).max().unwrap_or(0);
        match self {
            Import(_) | Constant(_) | Name(_) | Placeholder => 0,
            Unary(_, _, x) | Open(_, x) | Lambda(_, _, x) | Let(_, _, x) | Assign(_, x) => x.2,
            Transfer(_, x) | Section(_, _, _, x) => x.2,
            Binary(_, _, a, b) | Backtick(_, _, _, a, b) | Index(_, a, b) => a.2.max(b.2),
            Call(f, xs) => f.2.max(items(xs)),
            List(_, xs) => items(xs),
            Dict(xs) => xs.iter().map(|(_, k, v)| k.2.max(v.2)).max().unwrap_or(0),
            Block(body) => all(body),
            If(_, x, yes, no) => x.2.max(all(yes)).max(no.as_ref().map_or(0, |e| e.2)),
            Match(x, arms) => arms.iter().fold(x.2, |n, (_, guard, body)| {
                n.max(guard.as_ref().map_or(0, |g| g.2)).max(all(body))
            }),
        }
    }
}
impl Expr {
    pub fn at(p: Pos, node: Node) -> E {
        let height = 1 + node.height();
        Box::new(Self(p, node, height))
    }
    pub fn height(&self) -> u32 {
        self.2
    }
    fn holes(&mut self, args: &mut Vec<Pattern>) {
        use Node::*;
        match &mut self.1 {
            Placeholder => {
                let fresh: crate::Name = format!("_{}", args.len()).into();
                args.push(Pattern(self.0, P::Name(fresh.clone())));
                self.1 = Name(fresh);
            }
            Unary(_, _, x) | Open(_, x) | Call(x, _) | Index(_, x, _) => x.holes(args),
            Binary(_, op, x, _) if &**op == "|>" => x.holes(args),
            Binary(_, _, x, y) | Backtick(_, _, _, x, y) => {
                x.holes(args);
                y.holes(args);
            }
            _ => (),
        }
    }
    pub fn lift(mut self: Box<Self>) -> E {
        let mut args = vec![];
        self.holes(&mut args);
        if args.is_empty() {
            self
        } else {
            Self::at(self.0, Node::Lambda(args, None, self))
        }
    }
}
