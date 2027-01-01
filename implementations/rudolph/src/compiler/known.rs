//! Facts for the guarded integer emitter. Record a declaration only after
//! its initializer, and only until the end of the declaring block. A second
//! binding anywhere in the program disqualifies a name, even in dead code.
use super::*;
use std::rc::Rc;

pub(super) enum Binding {
    Integer(Reg),
    Function(Callback),
}

#[derive(Clone)]
pub(super) struct Callback {
    // The declaration's lexical horizon. No later binding can supply a free
    // name in this function, even if visible where the function is called.
    horizon: usize,
    remaining: Vec<String>,
    bound: Vars,
    body: Rc<Expr>,
}

impl Callback {
    fn new(ps: &[Pattern], body: &Expr, horizon: usize, bound: Vars) -> Option<Self> {
        let mut remaining = Vec::new();
        for p in ps {
            let Pat::Name(n) = &p.kind else { return None };
            remaining.push(n.clone());
        }
        let body = match &body.kind {
            Kind::Block(items) if items.len() == 1 => match &items[0].kind {
                Kind::Return(v) => v,
                _ => &items[0],
            },
            _ => body,
        };
        Some(Self {
            horizon,
            remaining,
            bound,
            body: Rc::new(body.clone()),
        })
    }
}

impl Emitter<'_> {
    fn known(&self, name: &str) -> Option<&Binding> {
        let end = self.inline_scope.unwrap_or(self.bindings.len());
        self.bindings[..end]
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
    }

    pub(super) fn constant(&self, n: &str) -> Option<Reg> {
        match self.known(n)? {
            Binding::Integer(value) => Some(value.clone()),
            _ => None,
        }
    }

    pub(super) fn integer(&self, e: &Expr) -> Option<Reg> {
        match &e.kind {
            Kind::Lit(Literal::Int(s)) => Some(s.parse::<i64>().ok()?.to_string()),
            Kind::Name(n) => self.constant(n),
            Kind::Unary(op, x) if op == "-" => Some(
                self.integer(x)?
                    .parse::<i64>()
                    .ok()?
                    .checked_neg()?
                    .to_string(),
            ),
            _ => None,
        }
    }

    // In a partial, each explicit hole consumes a position, just as in
    // Context::dispatch. Missing trailing arguments remain open as well.
    fn callback(&self, e: &Expr) -> Option<Callback> {
        if self.inline_scope.is_some() {
            return None;
        } // bound code growth
        match &e.kind {
            Kind::Lambda(ps, b) => Callback::new(ps, b, self.bindings.len(), Vars::new()),
            Kind::Name(n) => match self.known(n)? {
                Binding::Function(f) => Some(f.clone()),
                _ => None,
            },
            Kind::Call(fun, args) => {
                let mut f = self.callback(fun)?;
                if args.len() > f.remaining.len() {
                    return None;
                }
                let params = std::mem::take(&mut f.remaining);
                for (i, n) in params.into_iter().enumerate() {
                    match args.get(i) {
                        Some(a) if a.spread => return None,
                        Some(a) if !matches!(a.expr.kind, Kind::Hole) => {
                            f.bound.insert(n, self.integer(&a.expr)?);
                        }
                        _ => f.remaining.push(n),
                    }
                }
                if !f.remaining.is_empty() {
                    return Some(f);
                }
                // Saturation can produce another function, as in |k| |x| x*k.
                let Kind::Lambda(ps, b) = &f.body.kind else {
                    return None;
                };
                Callback::new(ps, b, f.horizon, f.bound)
            }
            _ => None,
        }
    }

    pub(super) fn remember(&mut self, p: &Pattern, e: &Expr) {
        let Pat::Name(n) = &p.kind else { return };
        if self.repeated.contains(n) {
            return;
        }
        let binding = if let Some(value) = self.integer(e) {
            Binding::Integer(value)
        } else if let Some(f) = self.callback(e) {
            Binding::Function(f)
        } else {
            return;
        };
        self.bindings.push((n.clone(), binding));
    }

    /// The target and arguments are evaluated in source order before any
    /// guards. On failure pass those same handles to the ordinary dispatcher.
    pub(super) fn guarded_call(&mut self, target: &Expr, words: &[Reg]) -> Option<(Reg, usize)> {
        let Kind::Name(n) = &target.kind else {
            return None;
        };
        if !matches!(self.known(n), Some(Binding::Function(_))) {
            return None;
        }
        let save = self.save();
        let slow = self.fresh();
        writeln!(self.current.buf, "  ; inline integer call").unwrap();
        let values = words.iter().map(|word| self.untag(word, slow)).collect();
        if let Some(value) = self.inline(target, values, false, slow) {
            Some((self.tagged(&value, slow), slow))
        } else {
            self.restore(save);
            None
        }
    }

    pub(super) fn inline(
        &mut self,
        fun: &Expr,
        values: Vec<Reg>,
        predicate: bool,
        slow: usize,
    ) -> Option<Reg> {
        let mut f = self.callback(fun)?;
        if values.len() != f.remaining.len() {
            return None;
        }
        f.bound.extend(f.remaining.into_iter().zip(values));
        self.inline_scope = Some(f.horizon);
        let result = if predicate {
            self.condition(&f.body, &f.bound, slow)
        } else {
            self.math(&f.body, &f.bound, slow)
        };
        self.inline_scope = None;
        result
    }
}
