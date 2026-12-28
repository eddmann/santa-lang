//! Interprocedural representation hints. Bottom means the producer hasn't
//! been seen yet. Dynamic is the join of incompatible observations. Hints
//! select guards, never justify removing them (functions are first-class).
use super::{binding_names, BTreeMap, BTreeSet, Expr, Kind, Literal, Pat, Pattern, Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shape {
    #[default]
    Bottom,
    Integer,
    Decimal,
    Boolean,
    String,
    Nil,
    Pair,
    List,
    Set,
    Dictionary,
    Sequence,
    Function(usize),
    Dynamic,
}
use Shape::*;
impl Shape {
    fn join(self, b: Self) -> Self {
        match (self, b) {
            (Bottom, x) | (x, Bottom) => x,
            (Pair, List) | (List, Pair) => List,
            (a, b) if a == b => a,
            _ => Dynamic,
        }
    }
}
#[derive(Default, Clone, PartialEq)]
pub(super) struct Signature {
    pub params: Vec<Shape>,
    pub result: Shape,
}
type Scope = BTreeMap<std::string::String, Shape>;
#[derive(Default)]
pub(super) struct Analysis {
    pub functions: BTreeMap<std::string::String, usize>,
    pub signatures: BTreeMap<usize, Signature>,
    shapes: BTreeMap<(usize, usize), Shape>,
}
impl Analysis {
    pub fn infer(ast: &[Expr], repeated: &BTreeSet<std::string::String>) -> Self {
        let mut a = Self::default();
        let mut globals = Scope::new();
        for e in ast {
            let Kind::Let(false, p, x) = &e.kind else {
                continue;
            };
            let (Pat::Name(n), Kind::Lambda(ps, _)) = (&p.kind, &x.kind) else {
                continue;
            };
            if repeated.contains(n) {
                continue;
            }
            a.functions.insert(n.clone(), p.start);
            a.signatures.insert(
                p.start,
                Signature {
                    params: vec![Bottom; ps.len()],
                    result: Bottom,
                },
            );
            globals.insert(n.clone(), Function(p.start));
        }
        // Bidirectional flow through call arguments, results and recursive
        // edges. The cap limits compiler time on adversarially long chains.
        for _ in 0..(a.functions.len() * 3 + 3).min(64) {
            let old = a.signatures.clone();
            let mut env = globals.clone();
            a.shapes.clear();
            for e in ast.iter().filter(|e| !matches!(e.kind, Kind::Section(..))) {
                a.visit(e, &mut env);
            }
            for e in ast.iter().filter(|e| matches!(e.kind, Kind::Section(..))) {
                a.visit(e, &mut env.clone());
            }
            if a.signatures == old {
                break;
            }
        }
        a
    }
    pub fn shape(&self, e: &Expr) -> Shape {
        self.shapes
            .get(&(e.start, e.end))
            .copied()
            .unwrap_or(Dynamic)
    }
    pub fn describe(&self, dump: &mut std::string::String) {
        for (name, id) in &self.functions {
            let s = &self.signatures[id];
            writeln!(dump, "; inferred {name} {:?} -> {:?}", s.params, s.result).unwrap();
        }
    }
    fn bind(scope: &mut Scope, p: &Pattern, v: Shape) {
        match &p.kind {
            Pat::Name(n) => {
                scope.insert(n.clone(), v);
            }
            Pat::List(xs) if v == Pair && xs.len() == 2 => {
                for child in xs {
                    Self::bind(scope, child, Integer)
                }
            }
            Pat::Tag(n, inner) => Self::bind(
                scope,
                inner,
                match n.as_str() {
                    "Integer" => Integer,
                    "Decimal" => Decimal,
                    "Boolean" => Boolean,
                    "String" => String,
                    "List" => List,
                    "Dictionary" => Dictionary,
                    "Set" => Set,
                    "Sequence" => Sequence,
                    _ => Dynamic,
                },
            ),
            _ => {
                let mut names = vec![];
                binding_names(p, &mut names);
                for n in names {
                    scope.insert(n, Dynamic);
                }
            }
        }
    }
    fn apply(&mut self, fun: Shape, args: &[Shape]) -> Shape {
        let Function(id) = fun else { return Dynamic };
        let s = self.signatures.get_mut(&id).unwrap();
        if args.len() != s.params.len() {
            return Dynamic;
        }
        for (slot, v) in s.params.iter_mut().zip(args) {
            *slot = slot.join(*v)
        }
        s.result
    }
    fn visit(&mut self, e: &Expr, scope: &mut Scope) -> Shape {
        use Kind as K;
        let t = match &e.kind {
            K::Lit(l) => match l {
                Literal::Int(_) => Integer,
                Literal::Decimal(_) => Decimal,
                Literal::Bool(_) => Boolean,
                Literal::Nil => Nil,
                Literal::Str(_) => String,
            },
            K::Name(n) => scope.get(n).copied().unwrap_or(Dynamic),
            K::Let(m, p, x) => {
                let v = if let (Some(sig), K::Lambda(ps, body)) =
                    (self.signatures.get(&p.start), &x.kind)
                {
                    let mut local = scope.clone();
                    for (p, t) in ps.iter().zip(&sig.params) {
                        Self::bind(&mut local, p, *t)
                    }
                    let output = self.visit(body, &mut local);
                    let s = self.signatures.get_mut(&p.start).unwrap();
                    s.result = s.result.join(output);
                    Function(p.start)
                } else {
                    self.visit(x, scope)
                };
                Self::bind(scope, p, if *m { Dynamic } else { v });
                v
            }
            K::Lambda(ps, b) => {
                let mut local = scope.clone();
                for p in ps {
                    Self::bind(&mut local, p, Dynamic)
                }
                self.visit(b, &mut local);
                Dynamic
            }
            K::Block(items) => {
                let mut local = scope.clone();
                let mut result = Nil;
                for item in items {
                    result = self.visit(item, &mut local)
                }
                result
            }
            K::Call(f, args) => {
                let fun = self.visit(f, scope);
                let types: Vec<_> = args.iter().map(|a| self.visit(&a.expr, scope)).collect();
                if args
                    .iter()
                    .any(|a| a.spread || matches!(a.expr.kind, K::Hole))
                {
                    Dynamic
                } else {
                    self.apply(fun, &types)
                }
            }
            K::Binary(op, l, r) => {
                let a = self.visit(l, scope);
                let b = self.visit(r, scope);
                match op.as_str() {
                    "|>" => self.apply(b, &[a]),
                    "==" | "!=" | ">" | "<" | "<=" | ">=" | "&&" | "||" => Boolean,
                    "??" => {
                        if a == Nil {
                            b
                        } else {
                            a.join(b)
                        }
                    }
                    "+" | "-" | "*" | "/" | "%" => match (a, b) {
                        (Bottom, _) | (_, Bottom) => Bottom,
                        (Integer, Integer) => Integer,
                        (Decimal | Integer, Decimal | Integer) => Decimal,
                        (List | Pair, List | Pair) if op == "+" => List,
                        (String, String) if op == "+" => String,
                        _ => Dynamic,
                    },
                    _ => Dynamic,
                }
            }
            K::Unary(op, x) => {
                let v = self.visit(x, scope);
                if op == "!" {
                    Boolean
                } else {
                    v
                }
            }
            K::Assign(_, x) | K::Return(x) | K::Break(x) | K::Section(_, _, x) => {
                self.visit(x, scope)
            }
            K::Index(x, y) => {
                let a = self.visit(x, scope);
                self.visit(y, scope);
                if a == Pair && matches!(&y.kind,K::Lit(Literal::Int(i)) if i=="0"||i=="1") {
                    Integer
                } else {
                    Dynamic
                }
            }
            K::Backtick(n, _, x, y) => {
                let a = self.visit(x, scope);
                let b = self.visit(y, scope);
                self.apply(scope.get(n).copied().unwrap_or(Dynamic), &[a, b])
            }
            K::Range(x, y, _) => {
                self.visit(x, scope);
                if let Some(end) = y {
                    self.visit(end, scope);
                }
                Sequence
            }
            K::If(p, x, y, n) => {
                let a = self.visit(x, scope);
                let mut local = scope.clone();
                if let Some(p) = p {
                    Self::bind(&mut local, p, a)
                }
                self.visit(y, &mut local).join(
                    n.as_ref()
                        .map_or(Nil, |x| self.visit(x, &mut scope.clone())),
                )
            }
            K::Match(x, arms) => {
                let value = self.visit(x, scope);
                let mut result = Bottom;
                for arm in arms {
                    let mut local = scope.clone();
                    Self::bind(&mut local, &arm.pattern, value);
                    if let Some(g) = &arm.guard {
                        self.visit(g, &mut local);
                    }
                    result = result.join(self.visit(&arm.body, &mut local));
                }
                result
            }
            K::List(xs) | K::Set(xs) => {
                let mut pair = xs.len() == 2;
                for a in xs {
                    let t = self.visit(&a.expr, scope);
                    pair &= !a.spread && t == Integer;
                }
                if matches!(e.kind, K::Set(_)) {
                    Set
                } else if pair {
                    Pair
                } else {
                    List
                }
            }
            K::Dict(xs) => {
                for (k, v) in xs {
                    self.visit(k, scope);
                    self.visit(v, scope);
                }
                Dictionary
            }
            K::Operator(_) | K::Import(_) | K::Hole => Dynamic,
        };
        self.shapes.insert((e.start, e.end), t);
        t
    }
}
