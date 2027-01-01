//! Branches, and what taking one says about the variables its condition tests.
use super::*;

/// Variables with the values they are left with on one side of a condition.
type Facts<'a> = BTreeMap<&'a str, Ty<'a>>;
/// The facts when a condition is truthy and when it is falsy. A side that
/// cannot happen has none.
type Split<'a> = (Option<Facts<'a>>, Option<Facts<'a>>);

fn refine<'a>(env: &mut Env<'a>, facts: &Facts<'a>) {
    for (name, value) in facts {
        if let Some(b) = env.get(name).cloned() {
            let value = value.clone();
            env.insert(name, BindingInfo { value, ..b })
        }
    }
}
fn fact<'a>(name: &'a str, value: Option<Ty<'a>>) -> Option<Facts<'a>> {
    value.map(|v| Facts::from([(name, v)]))
}

impl<'a> Analyzer<'a> {
    pub(super) fn variable(&self, n: &Node, env: &Env<'a>) -> Option<(&'a str, Ty<'a>)> {
        let n = ungroup(n);
        let name = self.word(n);
        if n.kind != Atom || self.tokens[n.start].class != Class::Name {
            return None;
        }
        let b = env.get(name).filter(|b| !b.mutable)?;
        Some((name, b.value.clone()))
    }
    pub(super) fn same(&self, a: &Node, b: &Node, env: &Env<'a>) -> bool {
        let name = |n| self.variable(n, env).map(|(name, _)| name);
        name(a).is_some_and(|x| name(b) == Some(x))
    }
    /// A library function applied to one argument, as f(x) or x |> f.
    fn library<'n>(&self, n: &'n Node, env: &Env<'a>) -> Option<(&'a str, &'n Node)> {
        let n = ungroup(n);
        let (f, x) = match n.kind {
            Call if n.kids[1].kids.len() == 1 => (&n.kids[0], &n.kids[1].kids[0]),
            Binary(PIPE) if n.kids.len() == 2 => (&n.kids[1], &n.kids[0]),
            _ => return None,
        };
        let name = self.word(f);
        (f.kind == Atom && env.get(name).is_none()).then_some((name, x))
    }
    fn limit(&self, n: &Node, tags: Tags, env: &Env<'a>) -> Option<Facts<'a>> {
        match self.variable(n, env) {
            Some((name, v)) => fact(name, v.keep(tags)),
            None => Some(Facts::new()),
        }
    }
    /// What `n == value`, or its negation, says about n.
    fn compare(&self, n: &Node, value: &Ty<'a>, env: &Env<'a>, equal: bool) -> Option<Facts<'a>> {
        let detail = value.1.as_deref();
        if let Some((name, v)) = self.variable(n, env) {
            return fact(
                name,
                match detail {
                    _ if v.equals(value) == Some(!equal) => None,
                    Some(
                        Detail::Int(_) | Detail::Decimal(_) | Detail::Text(_) | Detail::Boolean(_),
                    ) if equal => Some(value.clone()),
                    _ if equal => v.keep(value.0),
                    _ if value.0 == NIL => v.keep(!NIL),
                    Some(Detail::Boolean(b)) if v.0 == BOOL => v.assume(!b),
                    _ => return Some(Facts::new()),
                },
            );
        }
        Some(Facts::new())
    }
    fn split(&self, n: &Node, env: &Env<'a>) -> Split<'a> {
        let n = ungroup(n);
        match n.kind {
            Prefix if self.word(n) == "!" => {
                let (yes, no) = self.split(last(n), env);
                return (no, yes);
            }
            Binary(level @ (AND | OR)) => return self.split_chain(&n.kids, level == AND, env),
            Binary(EQUALITY) if n.kids.len() == 2 => {
                let (a, b) = (&n.kids[0], &n.kids[1]);
                let side = |equal| {
                    let mut facts = Facts::new();
                    for (x, y) in [(a, b), (b, a)] {
                        if let Some(v) = self.known(y, env) {
                            facts.extend(self.compare(x, &v, env, equal)?)
                        }
                    }
                    Some(facts)
                };
                let sides = (side(true), side(false));
                return if self.tokens[a.end].text == "==" {
                    sides
                } else {
                    (sides.1, sides.0)
                };
            }
            _ => {}
        }
        if let Some((name, v)) = self.variable(n, env) {
            return (fact(name, v.assume(true)), fact(name, v.assume(false)));
        }
        if let Some((tags, x)) = self
            .library(n, env)
            .and_then(|(name, x)| Some((predicate(name)?, x)))
        {
            return (self.limit(x, tags, env), self.limit(x, !tags, env));
        }
        (Some(Facts::new()), Some(Facts::new()))
    }
    /// A chain of && ends at the first falsy operand and || at the first
    /// truthy one. Several operands can end it, so only what all of them
    /// agree on is known then.
    fn split_chain(&self, kids: &[Node], all: bool, env: &Env<'a>) -> Split<'a> {
        let mut scope = env.clone();
        let mut kept = Some(Facts::new());
        let mut ended: Option<Facts> = None;
        for x in kids {
            let (yes, no) = self.split(x, &scope);
            let (on, end) = if all { (yes, no) } else { (no, yes) };
            let before = kept.take().unwrap();
            if let Some(end) = end {
                match &mut ended {
                    Some(facts) => facts.retain(|name, v| {
                        let other = end.get(name).or_else(|| before.get(name));
                        *v = union(&[v.clone(), other.cloned().unwrap_or_else(unknown)]);
                        other.is_some()
                    }),
                    None => {
                        let mut facts = before.clone();
                        facts.extend(end);
                        ended = Some(facts)
                    }
                }
            }
            let Some(on) = on else { break };
            refine(&mut scope, &on);
            let mut facts = before;
            facts.extend(on);
            kept = Some(facts);
        }
        if all {
            (kept, ended)
        } else {
            (ended, kept)
        }
    }
    /// What a chain of operands says once it has been evaluated. A test of a
    /// name that they also declare can be about either variable, so nothing
    /// is known of that name.
    fn facts(&self, kids: &[Node], all: bool, env: &Env<'a>) -> Split<'a> {
        let mut env = env.clone();
        let mut names = vec![];
        kids.iter().for_each(|n| declared(n, &mut names));
        for x in names {
            let info = BindingInfo {
                value: unknown(),
                mutable: true,
                future: None,
            };
            env.insert(self.word(x), info)
        }
        self.split_chain(kids, all, &env)
    }
    /// The sides of an evaluated condition.
    fn sides(&self, n: &Node, v: &Ty<'a>, env: &Env<'a>) -> Split<'a> {
        let mut holes = vec![];
        self.free(n, &mut holes);
        // With a placeholder the condition is a function, not a test.
        let (yes, no) = if holes.is_empty() {
            self.facts(std::slice::from_ref(n), true, env)
        } else {
            Default::default()
        };
        match v.truth() {
            Some(true) => (Some(yes.unwrap_or_default()), None),
            Some(false) => (None, Some(no.unwrap_or_default())),
            None => (yes, no),
        }
    }
    /// The value of a branch that control can get past.
    fn branch(&mut self, n: &'a Node, env: &mut Env<'a>) -> Option<Ty<'a>> {
        let v = self.region(n, env);
        (!std::mem::take(&mut self.dead)).then_some(v)
    }
    fn join(&mut self, values: &[Ty<'a>]) -> Ty<'a> {
        self.dead = values.is_empty();
        union(values)
    }

    pub(super) fn conditional(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let cond = &n.kids[0];
        let mut inner = env.clone();
        let (yes, no) = if cond.kind == Binding && self.word(cond) == "let" {
            let (pat, init) = (&cond.kids[0], last(cond));
            let v = self.initializer(cond, &mut inner);
            self.adopt(init, &inner, env);
            let name = self.variable(init, env).map(|(name, _)| name);
            let fact = |v| Some(name.map(|name| (name, v)).into_iter().collect());
            // Nil selects the alternative whatever the pattern.
            let present = v.keep(!NIL);
            let verdict = present
                .as_ref()
                .map_or(Verdict::Never, |v| self.verdict(pat, v, Mode::Optional));
            let mut yes = None;
            if let (Some(v), true) = (present, verdict != Verdict::Never) {
                let accepted = v.narrow(v.0 & self.accepts(pat));
                yes = fact(accepted.clone());
                refine(&mut inner, yes.as_ref().unwrap());
                self.bind(pat, accepted, &mut inner, false, Mode::Optional);
            }
            let covered = self.covers(pat, Mode::Optional) & !NIL;
            let no = (verdict != Verdict::Always || v.0 & NIL != 0)
                .then(|| fact(v.narrow(v.0 & !covered)))
                .flatten();
            (yes, no)
        } else {
            let v = self.region(cond, env);
            let (yes, no) = self.sides(cond, &v, env);
            inner = env.clone();
            refine(&mut inner, yes.as_ref().unwrap_or(&Facts::new()));
            (yes, no)
        };
        if self.dead {
            return unknown();
        }
        let first = yes
            .is_some()
            .then(|| self.branch(&n.kids[1], &mut inner))
            .flatten();
        let mut other = env.clone();
        let second = no.as_ref().and_then(|facts| {
            let Some(x) = n.kids.get(2) else {
                return Some(ty(NIL));
            };
            refine(&mut other, facts);
            self.branch(x, &mut other)
        });
        // Past an early exit the other side of the condition holds.
        match (&first, &second) {
            (Some(_), None) => refine(env, &yes.unwrap()),
            (None, Some(_)) => refine(env, &no.unwrap()),
            _ => {}
        }
        // The condition of an else if belongs to the scope around it.
        if let (Some(_), Some(x)) = (&second, n.kids.get(2)) {
            self.adopt(x, &other, env)
        }
        let values: Vec<_> = first.into_iter().chain(second).collect();
        self.join(&values)
    }

    pub(super) fn logical(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let all = n.kind == Binary(AND);
        // Whether every operand so far is known to lead to the next.
        let mut certain = true;
        let mut scope = Env::default();
        for (i, x) in n.kids.iter().enumerate() {
            let v = if i == 0 {
                let v = self.expr(x, env);
                scope = env.clone();
                v
            } else {
                self.optional(x, &mut scope, env)
            };
            if self.dead {
                if certain {
                    return unknown();
                }
                self.dead = false;
                let (yes, no) = self.facts(&n.kids[..i], all, env);
                refine(env, &(if all { no } else { yes }).unwrap_or_default());
                return boolean(!all);
            }
            match v.truth() {
                Some(t) if t != all => return boolean(!all),
                Some(_) => {}
                None => certain = false,
            }
            let (yes, no) = self.facts(std::slice::from_ref(x), true, &scope);
            let Some(facts) = (if all { yes } else { no }) else {
                return boolean(!all);
            };
            refine(&mut scope, &facts);
        }
        if certain {
            boolean(all)
        } else {
            ty(BOOL)
        }
    }
    pub(super) fn coalesce(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let mut v = self.expr(&n.kids[0], env);
        let mut scope = env.clone();
        for (i, pair) in n.kids.windows(2).enumerate() {
            if self.dead || v.0 & NIL == 0 {
                return v;
            }
            let name = self.variable(&pair[0], env).map(|(name, _)| name);
            if let Some(name) = name {
                refine(&mut scope, &Facts::from([(name, ty(NIL))]))
            }
            let other = self.optional(&pair[1], &mut scope, env);
            let Some(present) = v.keep(!NIL) else {
                v = other;
                continue;
            };
            v = if std::mem::take(&mut self.dead) {
                if let Some(name) = name.filter(|_| i == 0) {
                    refine(env, &Facts::from([(name, present.clone())]))
                }
                present
            } else {
                union(&[present, other])
            };
        }
        v
    }
    /// Evaluate an operand that may be skipped. Its declarations still belong
    /// to the enclosing scope, but what its own conditions imply does not.
    fn optional(&mut self, n: &'a Node, scope: &mut Env<'a>, env: &mut Env<'a>) -> Ty<'a> {
        let v = self.expr(n, scope);
        if !self.dead {
            self.adopt(n, scope, env)
        }
        v
    }
    /// Take over what an expression declared in a scope of its own. It may
    /// not have run, so each name can also mean what it did before.
    fn adopt(&self, n: &'a Node, scope: &Env<'a>, env: &mut Env<'a>) {
        let mut names = vec![];
        declared(n, &mut names);
        for x in names {
            let name = self.word(x);
            let Some(mut b) = scope.get(name).cloned() else {
                continue;
            };
            if let Some(old) = env.get(name) {
                b.value = union(&[old.value.clone(), b.value]);
                b.mutable |= old.mutable
            } else if self.builtin(x.start) {
                b.value = ty(b.value.0 | FUN)
            }
            env.insert(name, b)
        }
    }

    pub(super) fn matching(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let (source, arms) = n.kids.split_first().unwrap();
        // What earlier arms have left for the next one.
        let mut subject = self.region(source, env);
        if self.dead {
            return unknown();
        }
        let mut scope = env.clone();
        let mut cover = Cover::default();
        let mut values = vec![];
        let mut done = false;
        for arm in arms {
            let pat = &arm.kids[0];
            let verdict = self.verdict(pat, &subject, Mode::Matching);
            if verdict == Verdict::Never {
                continue;
            }
            let literal = self.constant(pat);
            let accepted = subject.narrow(subject.0 & self.accepts(pat));
            let hit = match &literal {
                Some(v) => self.compare(source, v, &scope, true),
                None => self.limit(source, accepted.0, &scope),
            };
            let Some(hit) = hit else { continue };
            let mut local = scope.clone();
            refine(&mut local, &hit);
            self.bind(pat, accepted, &mut local, false, Mode::Matching);
            let mut guarded = false;
            if let [_, guard, _] = &arm.kids[..] {
                let v = self.region(guard, &mut local);
                if std::mem::take(&mut self.dead) {
                    // Control leaves from here, if the pattern matches at all.
                    if verdict == Verdict::Always {
                        done = true;
                        break;
                    }
                    continue;
                }
                let (yes, no) = self.sides(guard, &v, &local);
                if let Some(facts) = no {
                    guarded = true;
                    if verdict == Verdict::Always {
                        subject = self.unguarded(source, pat, facts, subject, &mut scope)
                    }
                }
                let Some(yes) = yes else { continue };
                refine(&mut local, &yes);
            }
            values.extend(self.branch(last(arm), &mut local));
            if guarded {
                continue;
            }
            let covered = self.covers(pat, Mode::Matching) | cover.add(self, pat);
            let miss = match &literal {
                Some(v) => self.compare(source, v, &scope, false),
                None => self.limit(source, !covered, &scope),
            };
            let (Some(left), Some(miss), false) =
                (subject.keep(!covered), miss, verdict == Verdict::Always)
            else {
                done = true;
                break;
            };
            subject = left;
            refine(&mut scope, &miss);
        }
        if !done {
            values.push(ty(NIL))
        }
        self.join(&values)
    }
    /// A pattern that always matches adds nothing to a guard that failed, so
    /// later arms can rely on what the guard says about outer variables.
    fn unguarded(
        &self,
        source: &Node,
        pat: &'a Node,
        mut facts: Facts<'a>,
        mut subject: Ty<'a>,
        scope: &mut Env<'a>,
    ) -> Ty<'a> {
        let variable = self.variable(source, scope).map(|(name, _)| name);
        let mut names = vec![];
        bound(pat, &mut names);
        for x in names {
            if let Some(v) = facts.remove(self.word(x)).filter(|_| pat.kind == Atom) {
                subject = v;
            }
        }
        if let Some(name) = variable {
            let v = facts.entry(name).or_insert(subject);
            subject = v.clone();
        }
        refine(scope, &facts);
        subject
    }
}

/// The names a pattern binds, with literals and wildcards among them.
fn bound<'n>(p: &'n Node, out: &mut Vec<&'n Node>) {
    match p.kind {
        Atom => out.push(p),
        Entry => bound(last(p), out),
        _ => p.kids.iter().for_each(|x| bound(x, out)),
    }
}
/// Collects the names an expression declares in the scope it stands in.
fn declared<'n>(n: &'n Node, out: &mut Vec<&'n Node>) {
    match n.kind {
        Lambda | Block => {}
        // Arms and an if let have scopes of their own.
        Match => declared(&n.kids[0], out),
        If if n.kids[0].kind == Binding => {
            declared(last(&n.kids[0]), out);
            n.kids[1..].iter().for_each(|x| declared(x, out))
        }
        Binding => {
            bound(&n.kids[0], out);
            declared(last(n), out)
        }
        _ => n.kids.iter().for_each(|x| declared(x, out)),
    }
}
