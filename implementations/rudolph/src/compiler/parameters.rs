//! Resolve a lambda before emitting it. A register binding requires unique,
//! local references. A mutable register additionally excludes nested
//! functions and complex scopes. Count binders even in dead arms.
use super::*;

#[derive(Default)]
pub(super) struct Plan {
    pub register_params: bool,
    pub locals: BTreeSet<usize>,
    pub indexed: bool,
    lambda: bool,
    invalid_sections: BTreeMap<usize, String>,
    bound: BTreeMap<String, usize>,
    escapes: BTreeSet<String>,
    assigned: BTreeSet<String>,
    complex: bool,
    reads: BTreeMap<String, usize>,
    pub linear: BTreeSet<String>,
}

fn misplaced(name: &str) -> String {
    format!("`{name}` cannot go here.")
}
impl Plan {
    // File-wide shadow checks must include destructuring, inner lambda
    // parameters and unexecuted suites. Traverse them without generating
    // or discarding a second copy of the entire program's IR.
    pub fn scan(items: &[Expr], emitter: &mut Emitter, core: bool) -> Result<(), ParseError> {
        // Check declarations before traversing import edges. Each test must
        // exercise at least one part, which can be declared after the test.
        fn unit(plan: &mut Plan, items: &[Expr], core: bool, test: bool) -> [Option<usize>; 2] {
            let mut seen = BTreeSet::new();
            let mut parts = [None; 2];
            let mut tests = Vec::new();
            for item in items {
                let Kind::Section(attr, name, suite) = &item.kind else {
                    plan.visit(item, false);
                    continue;
                };
                let known = match name.as_str() {
                    "test" => !test,
                    "input" | "part_one" | "part_two" => true,
                    _ => false,
                };
                if core || !known {
                    plan.reject(item.start, misplaced(name));
                } else if attr.as_ref().is_some_and(|a| a != "slow" || name != "test") {
                    let message = "Only `test` can be marked, and only as `@slow`.";
                    plan.reject(item.start, message.into());
                }
                if name == "test" && !test {
                    // Parentheses move the expression start, but not the
                    // diagnostic site of the opening brace.
                    if let (Kind::Block(xs), true) = (&suite.kind, suite.start == suite.at) {
                        tests.push((item.start, unit(plan, xs, false, true)));
                    } else {
                        plan.reject(item.start, "`test` needs a block in braces.".into());
                    }
                } else if matches!(name.as_str(), "input" | "part_one" | "part_two")
                    && seen.insert(name.as_str())
                {
                    match name.as_str() {
                        "part_one" => parts[0] = Some(item.start),
                        "part_two" => parts[1] = Some(item.start),
                        _ => {}
                    }
                    plan.visit(suite, false);
                } else {
                    plan.reject(item.start, format!("`{name}` appears twice."));
                }
            }
            for (at, targets) in tests {
                if targets == [None, None] {
                    plan.reject(at, "This test has nothing to check.".into());
                }
                // The earliest unmatched expectation wins in source order.
                let expected = targets.into_iter().zip(parts).zip(["part_one", "part_two"]);
                for ((target, defined), name) in expected {
                    if let (Some(site), None) = (target, defined) {
                        plan.reject(site, format!("There is no `{name}` to test."));
                    }
                }
            }
            parts
        }
        let mut plan = Self::default();
        unit(&mut plan, items, core, false);
        if let Some((at, message)) = plan.invalid_sections.pop_first() {
            return Err(ParseError {
                site: None,
                code: "Section",
                at,
                message,
            });
        }
        for (name, count) in plan.bound {
            if count > 1 {
                emitter.repeated.insert(name.clone());
            }
            emitter.shadows.insert(name);
        }
        Ok(())
    }
    // Several rules can reject one declaration. The first one explains it.
    fn reject(&mut self, at: usize, message: String) {
        self.invalid_sections.entry(at).or_insert(message);
    }
    pub fn free(&self, name: &str) -> bool {
        self.lambda && !self.bound.contains_key(name)
    }
    // Even a closure with dynamic locals can index a free variable
    // when no binder anywhere in this function can shadow it.
    pub fn capture(&self, name: &str) -> bool {
        self.indexed || (self.lambda && !self.bound.contains_key(name))
    }
    pub fn for_lambda(ps: &[Pattern], body: &Expr) -> Self {
        fn simple(p: &Pattern) -> bool {
            match &p.kind {
                Pat::Name(_) | Pat::Wild => true,
                Pat::List(items) => items.iter().all(simple),
                _ => false,
            }
        }
        let mut plan = Self {
            lambda: true,
            ..Self::default()
        };
        let mut params = Vec::new();
        for p in ps {
            binding_names(p, &mut params);
            plan.bind(p);
        }
        plan.visit(body, false);
        plan.register_params = ps.iter().all(simple) && params.iter().all(|n| plan.safe(n));
        // No captured or shadowed parameters qualify. A single lexical
        // read rules out aliases introduced by a local such as let copy=x.
        if plan.register_params {
            for n in &params {
                if plan.reads.get(n) == Some(&1) {
                    plan.linear.insert(n.clone());
                }
            }
        }
        if let Kind::Block(items) = &body.kind {
            for e in items {
                if let Kind::Let(mutable, p, initializer) = &e.kind {
                    // Named functions reserve a location and supply the diagnostic name.
                    if candidate(p, initializer) != 0 {
                        continue;
                    }
                    if matches!(&p.kind, Pat::Name(n) if plan.safe(n) ||
                        (*mutable && !plan.complex && plan.bound.get(n)==Some(&1)))
                    {
                        plan.locals.insert(p.start);
                        if let Pat::Name(n) = &p.kind {
                            // A fresh collection or call result passed once by
                            // value can move through a chain of named helpers.
                            // Exclude aliases such as let copy = xs.
                            if !mutable
                                && plan.reads.get(n) == Some(&1)
                                && matches!(
                                    initializer.kind,
                                    Kind::Call(..)
                                        | Kind::List(..)
                                        | Kind::Set(..)
                                        | Kind::Dict(..)
                                )
                            {
                                plan.linear.insert(n.clone());
                            }
                        }
                    }
                }
            }
        }
        // With no remaining lexical declarations all other lookups refer
        // to captures. Resolve their positions once when creating the closure.
        plan.indexed = plan.register_params
            && !plan.complex
            && plan.bound.len() == params.len() + plan.locals.len()
            && plan.bound.values().all(|&n| n == 1);
        plan
    }
    fn safe(&self, n: &str) -> bool {
        self.bound.get(n) == Some(&1) && !self.escapes.contains(n) && !self.assigned.contains(n)
    }
    fn bind(&mut self, p: &Pattern) {
        let mut names = Vec::new();
        binding_names(p, &mut names);
        for n in names {
            *self.bound.entry(n).or_default() += 1;
        }
    }
    fn visit(&mut self, e: &Expr, nested: bool) {
        use Kind::*;
        match &e.kind {
            Name(_) | Operator(_) if !self.lambda => (),
            Name(n) | Operator(n) => {
                *self.reads.entry(n.clone()).or_default() += 1;
                if nested {
                    self.escapes.insert(n.clone());
                }
            }
            Lit(_) | Import(_) | Hole => (),
            Section(_, name, _) if !self.lambda => self.reject(e.start, misplaced(name)),
            Unary(_, x) | Return(x) | Break(x) | Section(_, _, x) => self.visit(x, nested),
            Assign(n, x) => {
                self.assigned.insert(n.clone());
                self.visit(x, nested);
            }
            Binary(_, l, r) | Backtick(_, _, l, r) | Index(l, r) => {
                if let Backtick(n, ..) = &e.kind {
                    *self.reads.entry(n.clone()).or_default() += 1;
                    if nested {
                        self.escapes.insert(n.clone());
                    }
                }
                self.visit(l, nested);
                self.visit(r, nested);
            }
            Range(l, r, _) => {
                self.visit(l, nested);
                if let Some(r) = r {
                    self.visit(r, nested);
                }
            }
            If(p, t, y, n) => {
                if let Some(p) = p {
                    self.complex = true;
                    self.bind(p);
                }
                self.visit(t, nested);
                self.visit(y, nested);
                if let Some(n) = n {
                    self.visit(n, nested);
                }
            }
            Block(items) => {
                for item in items {
                    self.visit(item, nested);
                }
            }
            List(xs) | Set(xs) | Call(_, xs) => {
                if let Call(f, _) = &e.kind {
                    self.visit(f, nested);
                }
                for arg in xs {
                    self.visit(&arg.expr, nested);
                }
            }
            Dict(xs) => {
                for (k, v) in xs {
                    self.visit(k, nested);
                    self.visit(v, nested);
                }
            }
            Let(_, p, x) => {
                self.bind(p);
                self.visit(x, nested);
            }
            Lambda(params, x) => {
                if !self.lambda {
                    for p in params {
                        self.bind(p)
                    }
                }
                self.complex = true;
                self.visit(x, true);
            }
            Match(x, arms) => {
                self.complex = true;
                self.visit(x, nested);
                for arm in arms {
                    self.bind(&arm.pattern);
                    if let Some(g) = &arm.guard {
                        self.visit(g, nested);
                    }
                    self.visit(&arm.body, nested);
                }
            }
        }
    }
}
