use super::*;
impl<'a> Analyzer<'a> {
    // Each argument, collection item, pipeline stage and composition operand
    // starts its own placeholder region (§7.1). A whole argument hole is special.
    pub(super) fn free(&self, n: &Node, out: &mut Vec<usize>) {
        match n.kind {
            Atom if self.word(n) == "_" => out.push(n.start),
            Group | Call | Index | Trailing | Prefix | Binary(PIPE) => self.free(&n.kids[0], out),
            Binary(COMPOSE) => {}
            Binary(_) | Range => {
                for x in &n.kids {
                    self.free(x, out)
                }
            }
            _ => {}
        }
    }
    pub(super) fn region(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let mut holes = vec![];
        self.free(n, &mut holes);
        if n.kind != Lambda && holes.is_empty() {
            return self.expr(n, env);
        }
        let (min, rest) = if n.kind == Lambda {
            self.signature(n, env).unwrap()
        } else {
            (holes.len(), false)
        };
        let captured = Rc::new(self.capture(env));
        if self.depth == 0 {
            // A body can be stored indefinitely or never called. Keep lexical
            // checks, but only diagnose runtime failures at a known invocation.
            let outer = std::mem::take(&mut self.diagnostics);
            let old = std::mem::replace(&mut self.preview, true);
            self.lambda(n, &captured, &vec![unknown(); min]);
            self.preview = old;
            self.diagnostics
                .retain(|(_, code), _| matches!(*code, "Name" | "Immutable" | "Import"));
            self.diagnostics.extend(outer);
        }
        callable(min, rest, Target::Lambda(n, captured))
    }
    pub(super) fn lambda(&mut self, n: &'a Node, captured: &Env<'a>, args: &[Ty<'a>]) -> Ty<'a> {
        let mut env = captured.clone();
        if n.kind == Lambda {
            for (i, p) in n.kids[0].kids.iter().enumerate() {
                if p.kind == Prefix {
                    let rest = if self.depth == 0 {
                        ty(LIST)
                    } else {
                        list(args[i..].to_vec())
                    };
                    self.bind(last(p), rest, &mut env, false, Mode::Required)
                } else {
                    self.bind(p, args[i].clone(), &mut env, false, Mode::Required)
                }
            }
            let body = last(n);
            let v = self.region(body, &mut env);
            // An early exit can bypass the final expression.
            if transfers(body) {
                unknown()
            } else {
                v
            }
        } else {
            let mut holes = vec![];
            self.free(n, &mut holes);
            let old = std::mem::replace(
                &mut self.holes,
                holes.into_iter().zip(args.iter().cloned()).collect(),
            );
            let result = self.expr(n, &mut env);
            self.holes = old;
            result
        }
    }
    fn declare(&mut self, n: &'a Node, env: &mut Env<'a>, required: bool) -> Ty<'a> {
        let pat = &n.kids[0];
        let name = self.word(pat);
        if self.word(n) != "let" {
            match env.get(name).filter(|b| !b.future) {
                Some(b) if self.uninitialized(n.start, b) || b.mutable => {}
                None if CATALOG.get(name).is_none()
                    && !(n.start < self.entry_end && matches!(name, "read" | "puts")) =>
                {
                    self.issue(
                        n.start,
                        "Name",
                        format!("unknown assignment target `{name}`"),
                    )
                }
                _ => self.issue(
                    n.start,
                    "Immutable",
                    format!("cannot assign to `{name}` without let mut"),
                ),
            }
            return self.region(last(n), env);
        }
        let mutable = self.tokens[n.start + 1].text == "mut";
        if pat.kind == Atom && name != "_" {
            if let Some((min, rest)) = self.signature(last(n), env) {
                if let Some(b) = env.get(name).filter(|b| b.future) {
                    if let Some(Target::Forward(ready)) = b.value.function().map(|f| &f.target) {
                        ready.set(true)
                    }
                }
                env.insert(
                    name,
                    BindingInfo {
                        mutable,
                        future: false,
                        value: callable(
                            min,
                            rest,
                            Target::Forward(Rc::new(std::cell::Cell::new(true))),
                        ),
                    },
                );
            }
        }
        let value = self.region(last(n), env);
        let mode = if required {
            Mode::Required
        } else {
            Mode::Optional
        };
        self.bind(pat, value.clone(), env, mutable, mode);
        value
    }
    fn refine(&self, n: &Node, env: &mut Env<'a>) {
        let n = ungroup(n);
        if n.kind != Call || n.kids[0].kind != Atom || n.kids[1].kids.len() != 1 {
            return;
        }
        let predicate = self.word(n);
        if env.contains_key(predicate) {
            return;
        }
        let tags = match predicate {
            "number?" => NUM,
            "collection?" => LIST | STR | SET | DICT,
            "sequence?" => SEQUENCE,
            "iterable?" => ITER,
            "positional?" => LIST | STREAM,
            "lazy?" => STREAM,
            _ => return,
        };
        self.narrow(&n.kids[1].kids[0], tags, env)
    }
    fn narrow(&self, n: &Node, tags: Tags, env: &mut Env<'a>) {
        if n.kind == Atom {
            if let Some(b) = env.get_mut(self.word(n)).filter(|b| !b.mutable) {
                b.value = b.value.narrow(tags)
            }
        }
    }
    fn expr(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let w = self.word(n);
        let kids = &n.kids;
        match n.kind {
            Block | AmbiguousBlock => {
                let mut local = env.clone();
                // Only a lambda creation site can capture a later declaration
                // in its own body. A nested block does not inherit reservations.
                local.retain(|_, b| !b.future);
                self.body(n, &mut local)
            }
            Import => {
                let Some(&id) = self.modules.targets.get(&n.start) else {
                    self.issue(n.start, "Import", "a file origin is required for imports");
                    return unknown();
                };
                if let Some(value) = self.values.get(&id) {
                    return value.clone();
                }
                let value = self.body(&self.modules.files[id].root, &mut Env::new());
                if !self.preview {
                    self.values.insert(id, value.clone());
                }
                value
            }
            Binding => self.declare(n, env, true),
            Transfer => self.region(last(n), env),
            Group => self.expr(&kids[0], env),
            Atom => match w {
                "true" | "false" => detail(BOOL, Detail::Boolean(w == "true")),
                "nil" => ty(NIL),
                "_" => self.holes.get(&n.start).cloned().unwrap_or_else(unknown),
                _ => match self.tokens[n.start].class {
                    Class::Name => self.lookup(n.start, env),
                    Class::String if !w.contains('\\') => {
                        detail(STR, Detail::Text(&w[1..w.len() - 1]))
                    }
                    Class::String => ty(STR),
                    Class::Number if w.contains('.') => ty(DEC),
                    Class::Number => w
                        .replace('_', "")
                        .parse()
                        .map(|x| detail(INT, Detail::Int(x)))
                        .unwrap_or(ty(INT)),
                    _ => callable(2, false, Target::Named(w)),
                },
            },
            Lambda => self.region(n, env),
            Call | Trailing => self.call_expr(n, env),
            List | Set => {
                let mut items = vec![];
                let mut exact = true;
                for node in kids {
                    if node.kind == Prefix && self.word(node) == ".." {
                        let v = self.region(last(node), env);
                        if let Some(xs) = v.items() {
                            items.extend_from_slice(xs)
                        } else {
                            exact = false
                        }
                    } else {
                        let v = self.region(node, env);
                        if n.kind == Set && !self.hashable(&v, node.start) {
                            return unknown();
                        }
                        items.push(v)
                    }
                }
                if !exact {
                    ty(if n.kind == Set { SET } else { LIST })
                } else if n.kind == Set {
                    element(SET, union(&items))
                } else {
                    list(items)
                }
            }
            Dictionary => self.dictionary(n, env),
            Index => {
                let xs = self.expr(&kids[0], env);
                let key = self.region(&kids[1], env);
                self.get(&key, &xs, kids[1].start)
            }
            Range => {
                for x in kids {
                    let v = self.expr(x, env);
                    if v.0 & INT == 0 {
                        self.issue(x.start, "Type", "range endpoint must be an Integer")
                    }
                }
                ty(if kids.len() == 1 { OPEN } else { BOUND })
            }
            Prefix => {
                let v = self.expr(last(n), env);
                if w == "!" {
                    ty(BOOL)
                } else {
                    if v.0 & NUM == 0 {
                        self.issue(n.start, "Type", "negation requires a number")
                    }
                    v.int()
                        .and_then(i64::checked_neg)
                        .map(|i| detail(INT, Detail::Int(i)))
                        .unwrap_or_else(|| v.narrow(NUM))
                }
            }
            Binary(level) => {
                let mut lhs = if level == COMPOSE {
                    self.region(&kids[0], env)
                } else {
                    self.expr(&kids[0], env)
                };
                for pair in kids.windows(2) {
                    let at = pair[0].end;
                    let op = self.tokens[at].text;
                    if op == "??" && lhs.0 & NIL == 0
                        || op == "&&" && lhs.truth() == Some(false)
                        || op == "||" && lhs.truth() == Some(true)
                    {
                        if op != "??" {
                            lhs = ty(BOOL)
                        }
                        break;
                    }
                    let stage = &pair[1];
                    let rhs = if matches!(level, PIPE | COMPOSE) {
                        self.region(stage, env)
                    } else {
                        self.expr(stage, env)
                    };
                    lhs = match op {
                        "|>" => self.apply(rhs, vec![Some(lhs)], stage.start),
                        ">>" => {
                            if lhs.0 & FUN == 0 || rhs.0 & FUN == 0 {
                                self.issue(at, "Type", "composition requires two functions")
                            }
                            if let Some(f) = lhs.function() {
                                callable(f.remaining(), f.variadic, Target::Compose(lhs, rhs))
                            } else {
                                ty(FUN)
                            }
                        }
                        "`" => {
                            let f = self.lookup(at + 1, env);
                            self.apply(f, vec![Some(lhs), Some(rhs)], at + 1)
                        }
                        "??" => ty((lhs.0 & !NIL) | rhs.0),
                        _ => self.operator(op, &lhs, &rhs, at),
                    };
                    if level == PIPE {
                        self.hint(stage.start, &lhs)
                    }
                }
                lhs
            }
            If => {
                let mut yes = env.clone();
                let cond = &kids[0];
                let truth = if cond.kind == Binding && self.word(cond) == "let" {
                    let v = self.declare(cond, &mut yes, false);
                    let p = &cond.kids[0];
                    if v.0 == NIL || p.kind == Tag && v.0 & tag(self.word(p)) == 0 {
                        Some(false)
                    } else if p.kind == Atom && v.0 & NIL == 0 {
                        Some(true)
                    } else {
                        None
                    }
                } else {
                    let v = self.region(cond, env);
                    yes = env.clone();
                    self.refine(cond, &mut yes);
                    v.truth()
                };
                if truth == Some(true) {
                    return self.region(&kids[1], &mut yes);
                }
                let no = kids
                    .get(2)
                    .map(|x| self.region(x, &mut env.clone()))
                    .unwrap_or(ty(NIL));
                if truth == Some(false) {
                    return no;
                }
                let v = self.region(&kids[1], &mut yes);
                ty(v.0 | no.0)
            }
            Match => {
                // What earlier unguarded arms have left for this one.
                let mut subject = self.region(&kids[0], env);
                let mut tags = 0;
                for arm in &kids[1..] {
                    let pat = &arm.kids[0];
                    let guarded = arm.kids.len() == 3;
                    let verdict = self.verdict(pat, &subject);
                    if verdict == Verdict::Never {
                        continue;
                    }
                    let mut local = env.clone();
                    let accepted = subject.narrow(subject.0 & self.accepts(pat));
                    if accepted.0 != ANY {
                        self.narrow(&kids[0], accepted.0, &mut local);
                    }
                    self.bind(pat, accepted, &mut local, false, Mode::Matching);
                    if guarded {
                        let guard = self.region(&arm.kids[1], &mut local);
                        if guard.truth() == Some(false) {
                            continue;
                        }
                        self.refine(&arm.kids[1], &mut local);
                    }
                    tags |= self.region(last(arm), &mut local).0;
                    if guarded {
                        continue;
                    }
                    let left = subject.0 & !self.covers(pat);
                    if verdict == Verdict::Always || left == 0 {
                        return ty(tags);
                    }
                    subject = subject.narrow(left);
                }
                ty(tags | NIL)
            }
            _ => unknown(),
        }
    }

    fn call_expr(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let base = &n.kids[0];
        // A trailing lambda appends the last argument of an existing call.
        let (callee, args) = if n.kind == Call {
            (base, n.kids[1].kids.as_slice())
        } else if base.kind == Call {
            (&base.kids[0], base.kids[1].kids.as_slice())
        } else {
            (base, &[][..])
        };
        let f = self.expr(callee, env);
        let mut slots = vec![];
        let mut exact = true;
        for x in args {
            let bare = ungroup(x);
            if bare.kind == Atom && self.word(bare) == "_" {
                slots.push(None)
            } else if x.kind == Prefix && self.word(x) == ".." {
                let v = self.region(last(x), env);
                if let Some(items) = v.items() {
                    slots.extend(items.iter().cloned().map(Some))
                } else {
                    exact = false
                }
            } else {
                slots.push(Some(self.region(x, env)))
            }
        }
        if n.kind == Trailing {
            slots.push(Some(self.region(last(n), env)))
        }
        if exact {
            self.apply(f, slots, n.start)
        } else {
            unknown()
        }
    }
}

// Return and break can cross expression boundaries, but never inspect a nested closure here.
fn transfers(n: &Node) -> bool {
    n.kind == Transfer || n.kind != Lambda && n.kids.iter().any(transfers)
}
