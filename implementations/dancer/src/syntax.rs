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

#[derive(Clone)]
pub struct Expr(pub Pos, pub Node);
pub type E = Box<Expr>;
// Keep the spread operator separate from the operand's own diagnostic site.
pub type Items = Vec<(Option<Pos>, E)>;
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
    Dict(Vec<(E, E)>),
    Lambda(Vec<Pattern>, Option<Name>, E),
    Let(bool, Pattern, E),
    Assign(Name, E),
    Block(Body),
    If(Option<Pattern>, E, Body, Option<E>),
    Match(E, Vec<Arm>),
    Transfer(bool, E),
    Section(Option<Name>, Name, E),
}
impl Expr {
    pub fn at(p: Pos, node: Node) -> E {
        Box::new(Self(p, node))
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
