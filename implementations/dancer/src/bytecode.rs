//! Each prototype owns one register file layout. The compiler emits linear,
//! branch-addressed instructions. Patterns are data for the binding engine.
use super::{syntax::*, *};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};

pub type Reg = usize;
pub type Pc = usize;
pub type Forward = BTreeMap<Name, Option<Reg>>;
#[derive(Debug)]
pub enum Arg {
    One(Reg),
    Many(Reg),
    Hole,
}
#[derive(Debug)]
pub struct SelfRef {
    pub name: Name,
    pub slot: Reg,
    pub mutable: bool,
    pub memo: bool,
}

#[derive(Debug)]
pub enum Op {
    Import(Reg, usize),
    Const(Reg, Value),
    Copy(Reg, Reg),
    Read(Reg, Name),
    CheckWrite(Reg, Name),
    Store(Reg, Reg),
    Unary(Reg, Name, Reg),
    Truth(Reg, Reg),
    Binary(Reg, Name, Reg, Reg),
    Open(Reg, Reg),
    Index(Reg, Reg, Reg),
    Hash(Reg),
    List(Reg, bool),
    Append(Reg, Reg, bool),
    Dict(Reg),
    Put(Reg, Reg, Reg),
    Expand(Reg, Reg),
    Enter,
    Clear(Reg),
    Leave,
    Reserve(Reg, bool),
    Closure(Reg, usize, Option<Rc<SelfRef>>, Forward),
    Define(Rc<SelfRef>, Reg),
    Bind(Pattern, Reg, bool),
    Try(Pattern, Reg, bool, Pc),
    Jump(Pc),
    Branch(Reg, bool, Pc),
    Present(Reg, Pc),
    Call(Reg, Reg, Vec<Arg>),
    Tail(Reg, Vec<Arg>),
    Return(Reg),
    Control(bool, Reg),
}

pub struct Proto {
    pub name: Name,
    pub regs: usize,
    pub code: Vec<(Pos, Op)>,
    pub nested: Vec<Rc<Proto>>,
    pub params: Vec<Pattern>,
    pub rest: Option<Name>,
    pub needs: BTreeSet<Name>,
    pub library: bool,
    pub(crate) cache: crate::vm::Quickening,
}
impl Proto {
    fn new(name: Name, library: bool) -> Self {
        Self {
            name,
            regs: 0,
            code: vec![],
            nested: vec![],
            params: vec![],
            rest: None,
            needs: BTreeSet::new(),
            library,
            cache: Default::default(),
        }
    }
    pub fn disassemble(&self, out: &mut String, indent: &str) -> fmt::Result {
        writeln!(
            out,
            "{indent}{} ({} parameters, {} registers)",
            self.name,
            self.params.len(),
            self.regs
        )?;
        for (i, (pos, op)) in self.code.iter().enumerate() {
            writeln!(
                out,
                "{indent}  {i:04}   {:3}:{:<3}  {op:?}",
                pos.line, pos.column
            )?
        }
        for (i, child) in self.nested.iter().enumerate() {
            writeln!(out, "{indent}  prototype {i}")?;
            child.disassemble(out, &format!("{indent}    "))?
        }
        Ok(())
    }
}

pub fn compile(body: &Body, library: bool, imports: &[usize]) -> Result<Rc<Proto>> {
    let mut compiler = Compiler::new("<top-level>".into(), library, false, imports);
    let out = compiler.reg();
    compiler.body(body, out, false)?;
    compiler.emit(Pos::START, Op::Return(out));
    Ok(Rc::new(compiler.proto))
}

struct Compiler<'a> {
    imports: &'a [usize],
    proto: Proto,
    forward: Forward,
    function: bool,
}
impl<'a> Compiler<'a> {
    fn new(name: Name, library: bool, function: bool, imports: &'a [usize]) -> Self {
        Self {
            imports,
            proto: Proto::new(name, library),
            forward: Forward::new(),
            function,
        }
    }
    fn reg(&mut self) -> Reg {
        let r = self.proto.regs;
        self.proto.regs += 1;
        r
    }
    fn here(&self) -> Pc {
        self.proto.code.len()
    }
    fn emit(&mut self, p: Pos, op: Op) -> Pc {
        let at = self.here();
        self.proto.code.push((p, op));
        at
    }
    fn patch(&mut self, at: Pc) {
        let here = self.here();
        match &mut self.proto.code[at].1 {
            Op::Jump(addr)
            | Op::Try(_, _, _, addr)
            | Op::Branch(_, _, addr)
            | Op::Present(_, addr) => *addr = here,
            _ => unreachable!(),
        }
    }
    fn read(&mut self, p: Pos, n: &Name, dst: Reg) {
        self.proto.needs.insert(n.clone());
        self.emit(p, Op::Read(dst, n.clone()));
    }
    fn value(&mut self, e: &Expr) -> Result<Reg> {
        let d = self.reg();
        self.expr(e, d, false, None)?;
        Ok(d)
    }
    // Only direct lambda and syntactic memoize(lambda) declarations
    // qualify. The latter is confirmed against the live environment.
    fn candidate(&mut self, e: &Expr) -> Option<Rc<SelfRef>> {
        let Node::Let(mutable, Pattern(_, P::Name(n)), x) = &e.1 else {
            return None;
        };
        let memo = match &x.1 {
            Node::Lambda(..) => false,
            Node::Call(f, args)
                if matches!(&f.1,Node::Name(n) if &**n=="memoize")
                    && args.len() == 1
                    && args[0].0.is_none()
                    && matches!(args[0].2 .1, Node::Lambda(..)) =>
            {
                true
            }
            _ => return None,
        };
        let slot = self.reg();
        self.emit(e.0, Op::Reserve(slot, *mutable));
        Some(Rc::new(SelfRef {
            name: n.clone(),
            slot,
            mutable: *mutable,
            memo,
        }))
    }
    fn body(&mut self, body: &Body, dst: Reg, tail: bool) -> Result<()> {
        let outer = std::mem::take(&mut self.forward);
        if body.is_empty() {
            self.emit(Pos::START, Op::Const(dst, Value::Nil));
        }
        let candidates: Vec<_> = body.iter().map(|e| self.candidate(e)).collect();
        // Walk backwards to find the nearest eligible binding for each
        // name. Record only the deltas that must be undone on the forward
        // pass so bodies with many unrelated declarations stay linear in space.
        let mut undo = Vec::with_capacity(body.len());
        for (e, candidate) in body.iter().zip(&candidates).rev() {
            let mut changes = vec![];
            if let Node::Let(_, pat, _) = &e.1 {
                let mut names = vec![];
                pat.names(&mut names);
                for n in names {
                    let previous = self
                        .forward
                        .insert(n.clone(), candidate.as_ref().map(|c| c.slot));
                    changes.push((n, previous));
                }
            }
            undo.push(changes);
        }
        for (i, (e, c)) in body.iter().zip(candidates).enumerate() {
            for (name, previous) in undo.pop().unwrap() {
                if let Some(prior) = previous {
                    self.forward.insert(name, prior);
                } else {
                    self.forward.remove(&name);
                }
            }
            self.expr(e, dst, tail && i + 1 == body.len(), c)?;
            if i + 1 < body.len() {
                self.emit(e.0, Op::Clear(dst));
            }
        }
        self.forward = outer;
        Ok(())
    }
    fn block(&mut self, p: Pos, body: &Body, dst: Reg, tail: bool) -> Result<()> {
        self.emit(p, Op::Enter);
        self.body(body, dst, tail)?;
        self.emit(p, Op::Leave);
        Ok(())
    }
    fn closure(&mut self, e: &Expr, dst: Reg, binding: Option<Rc<SelfRef>>) -> Result<()> {
        let Node::Lambda(params, rest, body) = &e.1 else {
            unreachable!()
        };
        let name = binding
            .as_ref()
            .map_or_else(|| "<lambda>".into(), |b| b.name.clone());
        let mut child = Compiler::new(name, self.proto.library, true, self.imports);
        child.proto.params = params.clone();
        child.proto.rest = rest.clone();
        let output = child.reg();
        child.expr(body, output, true, None)?;
        child.emit(e.0, Op::Return(output));
        for param in params {
            let mut names = Vec::new();
            param.names(&mut names);
            for n in names {
                child.proto.needs.remove(&n);
            }
        }
        if let Some(n) = rest {
            child.proto.needs.remove(n);
        }
        let mut forward = Forward::new();
        for n in &child.proto.needs {
            if let Some(loc) = self.forward.get(n) {
                forward.insert(n.clone(), *loc);
            }
            self.proto.needs.insert(n.clone());
        }
        let id = self.proto.nested.len();
        self.proto.nested.push(Rc::new(child.proto));
        self.emit(e.0, Op::Closure(dst, id, binding, forward));
        Ok(())
    }
    fn dispatch(&mut self, p: Pos, dst: Reg, callee: Reg, args: Vec<Arg>, tail: bool) {
        self.emit(
            p,
            if tail {
                Op::Tail(callee, args)
            } else {
                Op::Call(dst, callee, args)
            },
        );
    }
    fn expr(&mut self, e: &Expr, d: Reg, tail: bool, candidate: Option<Rc<SelfRef>>) -> Result<()> {
        use Node::*;
        let p = e.0;
        match &e.1 {
            Import(slot) => {
                let id = self.imports[*slot];
                self.emit(p, Op::Import(d, id));
            }
            Constant(x) => {
                self.emit(p, Op::Const(d, x.clone()));
            }
            Name(n) => self.read(p, n, d),
            Placeholder => unreachable!("unexpanded placeholder"),
            Unary(q, op, x) => {
                let r = self.value(x)?;
                self.emit(*q, Op::Unary(d, op.clone(), r));
            }
            Open(q, x) => {
                let r = self.value(x)?;
                self.emit(*q, Op::Open(d, r));
            }
            Binary(q, op, a, b) => {
                let l = self.value(a)?;
                match &**op {
                    "??" => {
                        self.emit(*q, Op::Copy(d, l));
                        let branch = self.emit(*q, Op::Present(l, 0));
                        self.expr(b, d, tail, None)?;
                        self.patch(branch)
                    }
                    "&&" | "||" => {
                        self.emit(*q, Op::Truth(d, l));
                        let branch = self.emit(*q, Op::Branch(d, &**op == "||", 0));
                        let r = self.value(b)?;
                        self.emit(*q, Op::Truth(d, r));
                        self.patch(branch)
                    }
                    "|>" => {
                        let f = self.value(b)?;
                        self.dispatch(*q, d, f, vec![Arg::One(l)], tail)
                    }
                    _ => {
                        let r = self.value(b)?;
                        self.emit(*q, Op::Binary(d, op.clone(), l, r));
                    }
                }
            }
            Backtick(q, site, n, a, b) => {
                let l = self.value(a)?;
                let f = self.reg();
                self.read(*site, n, f);
                let r = self.value(b)?;
                self.dispatch(*q, d, f, vec![Arg::One(l), Arg::One(r)], tail)
            }
            Call(callee, items) => {
                let f = self.value(callee)?;
                let mut args = vec![];
                for (spread, _, x) in items {
                    if matches!(x.1, Placeholder) {
                        args.push(Arg::Hole)
                    } else {
                        let r = self.value(x)?;
                        if let Some(at) = spread {
                            let t = self.reg();
                            self.emit(*at, Op::Expand(t, r));
                            args.push(Arg::Many(t))
                        } else {
                            args.push(Arg::One(r))
                        }
                    }
                }
                self.dispatch(p, d, f, args, tail)
            }
            Index(q, x, k) => {
                let a = self.value(x)?;
                let b = self.value(k)?;
                self.emit(*q, Op::Index(d, a, b));
            }
            List(set, items) => {
                self.emit(p, Op::List(d, *set));
                for (spread, start, x) in items {
                    let r = self.value(x)?;
                    self.emit(spread.unwrap_or(*start), Op::Append(d, r, spread.is_some()));
                }
            }
            Dict(entries) => {
                self.emit(p, Op::Dict(d));
                for (start, key, v) in entries {
                    let k = self.value(key)?;
                    self.emit(*start, Op::Hash(k));
                    let val = self.value(v)?;
                    self.emit(*start, Op::Put(d, k, val));
                }
            }
            Lambda(..) => self.closure(e, d, None)?,
            Let(mutable, pat, x) => {
                if let Some(binding) = candidate.or_else(|| self.candidate(e)) {
                    if let Call(callee, args) = &x.1 {
                        let f = self.value(callee)?;
                        let r = self.reg();
                        self.closure(&args[0].2, r, Some(binding.clone()))?;
                        self.dispatch(x.0, d, f, vec![Arg::One(r)], false)
                    } else {
                        self.closure(x, d, Some(binding.clone()))?
                    }
                    self.emit(p, Op::Define(binding, d));
                } else {
                    self.expr(x, d, false, None)?;
                    self.emit(pat.0, Op::Bind(pat.clone(), d, *mutable));
                }
            }
            Assign(n, x) => {
                self.proto.needs.insert(n.clone());
                let slot = self.reg();
                self.emit(p, Op::CheckWrite(slot, n.clone()));
                self.expr(x, d, false, None)?;
                self.emit(p, Op::Store(slot, d));
            }
            Block(body) => self.block(p, body, d, tail)?,
            If(pat, x, yes, no) => {
                let test = self.value(x)?;
                let branch = self.emit(
                    pat.as_ref().map_or(p, |pat| pat.0),
                    if let Some(pat) = pat {
                        Op::Try(pat.clone(), test, false, 0)
                    } else {
                        Op::Branch(test, false, 0)
                    },
                );
                self.block(p, yes, d, tail)?;
                if pat.is_some() {
                    self.emit(p, Op::Leave);
                }
                let end = self.emit(p, Op::Jump(0));
                self.patch(branch);
                if let Some(alt) = no {
                    self.expr(alt, d, tail, None)?
                } else {
                    self.emit(p, Op::Const(d, Value::Nil));
                }
                self.patch(end);
            }
            Match(subject, arms) => {
                let test = self.value(subject)?;
                let mut ends = vec![];
                for (pat, guard, body) in arms {
                    let next = self.emit(pat.0, Op::Try(pat.clone(), test, true, 0));
                    let fail = if let Some(g) = guard {
                        let r = self.value(g)?;
                        Some(self.emit(g.0, Op::Branch(r, false, 0)))
                    } else {
                        None
                    };
                    self.block(p, body, d, tail)?;
                    self.emit(p, Op::Leave);
                    ends.push(self.emit(p, Op::Jump(0)));
                    if let Some(fail) = fail {
                        self.patch(fail);
                        self.emit(p, Op::Leave);
                    }
                    self.patch(next)
                }
                self.emit(p, Op::Const(d, Value::Nil));
                for end in ends {
                    self.patch(end)
                }
                self.emit(p, Op::Clear(test));
            }
            Transfer(ret, x) => {
                if *ret && self.function {
                    self.expr(x, d, true, None)?;
                    self.emit(p, Op::Return(d));
                } else {
                    let r = self.value(x)?;
                    self.emit(p, Op::Control(*ret, r));
                }
            }
            Section(_, name, _, _) => {
                let text = format!("`{name}` cannot go here.");
                return Err(Error::new("Section", p).because(text));
            }
        }
        Ok(())
    }
}
