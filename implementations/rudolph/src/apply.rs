//! Uniform saturation, proper tail transfers, and the eleven public services.
use super::*;
use crate::value::{int, list, string};
use nested::Reach;
use V::*;

/// Nested calls of user functions. §7.2 requires 1,024. Library functions and
/// lazy stages in between do not count, but need room on the stack.
pub(super) const MAX_CALLS: usize = 4096;

pub struct Callable {
    pub min: usize,
    pub max: usize,
    pub(super) target: Target,
    pub(super) reach: Reach,
}
impl Drop for Callable {
    fn drop(&mut self) {
        nested::release(std::mem::replace(&mut self.target, Target::Builtin("")));
    }
}
pub enum Target {
    Builtin(&'static str),
    Closure {
        kernel: Option<native::Kernel>,
        module: Rc<Module>,
        id: usize,
        env: Env,
        forward: Env,
        slots: Option<Rc<[Option<Slot>]>>,
        name: Rc<str>,
        origin: Site,
    },
    Partial(V, Vec<V>),
    Compose(V, V),
    Memo(usize, V),
}
impl Slot {
    fn join(&self, reach: &mut Reach) {
        match self {
            Self::Cell(id, _) => reach.handle = reach.handle.max(*id),
            Self::Value(v) | Self::Service(v) => reach.join(v),
        }
    }
}
impl Target {
    fn reach(&self) -> Reach {
        let mut out = Reach::default();
        match self {
            Self::Builtin(_) => (),
            Self::Closure {
                env,
                forward,
                slots,
                ..
            } => {
                let slots = slots.iter().flat_map(|s| s.iter()).flatten();
                for slot in env.values().chain(forward.values()).chain(slots) {
                    slot.join(&mut out);
                }
            }
            Self::Partial(f, slots) => {
                out = Reach::of(slots);
                out.join(f);
            }
            Self::Compose(a, b) => out = Reach::of([a, b]),
            Self::Memo(id, f) => {
                out.handle = *id;
                out.join(f);
            }
        }
        out
    }
}
pub fn callable(min: usize, max: usize, target: Target) -> V {
    let reach = target.reach();
    Fun(Rc::new(Callable {
        min,
        max,
        target,
        reach,
    }))
}
pub fn services(externals: bool) -> Env {
    let mut env = HashMap::new();
    let mut bind = |n: &'static str, min, max| {
        env.insert(
            n.to_string(),
            Slot::Service(callable(min, max, Target::Builtin(n))),
        );
    };
    for n in ["int", "memoize", "breakable", "upper", "lower", "md5"] {
        bind(n, 1, 1)
    }
    for n in [
        "unfold",
        "require",
        "split",
        "regex_match",
        "regex_match_all",
        "+",
        "-",
        "*",
        "/",
        "%",
        "==",
        "!=",
        "<",
        "<=",
        ">",
        ">=",
    ] {
        bind(n, 2, 2)
    }
    if externals {
        bind("read", 1, 1);
        bind("puts", 0, usize::MAX);
    }
    Rc::new(env)
}
/// A library call whose Santa body is running, for the words of an error. Its
/// arguments may be gone by then.
struct Public {
    fun: Rc<Callable>,
    via: Option<Rc<Callable>>,
    given: report::Kinds,
}
/// What an error passes when it leaves a chain of tail calls.
#[derive(Default)]
struct Chain {
    public: Option<Public>,
    user: bool,
}
impl Context {
    /// Common saturated calls need no heap argument vector. Retain the
    /// same depth, diagnostics and reclamation region as normal dispatch.
    pub fn fixed<const N: usize>(&mut self, fun: V, args: [V; N], site: Site) -> R<V> {
        self.invoke(&fun, args, site)
    }
    pub(super) fn invoke<const N: usize>(&mut self, fun: &V, mut args: [V; N], site: Site) -> R<V> {
        self.descend(site)?;
        if self.row_fuel != 0 {
            self.charge(8)?;
        }
        if let Fun(f) = fun {
            if N >= f.min && N <= f.max && !args.iter().any(|v| matches!(v, Hole)) {
                match &f.target {
                    // Partial construction stores the original target and
                    // exactly f.min holes. Complete a short call in slot
                    // order, including any variadic suffix. Neither filling
                    // nor saturation creates another application boundary.
                    Target::Partial(target, slots) if slots.len() + N - f.min <= 3 => {
                        let arity = slots.len() + N - f.min;
                        let mut fresh = args.into_iter();
                        let mut old = slots.iter();
                        let mut next = || match old.next() {
                            Some(Hole) | None => fresh.next().unwrap(),
                            Some(v) => v.clone(),
                        };
                        return match arity {
                            1 => self.invoke(target, [next()], site),
                            2 => self.invoke(target, [next(), next()], site),
                            3 => self.invoke(target, [next(), next(), next()], site),
                            _ => unreachable!(),
                        }
                        .map_err(|e| self.relabel(e, f));
                    }
                    Target::Builtin(n) if !matches!(*n, "breakable" | "memoize") => {
                        return self.builtin(n, &args, site).map_err(|e| {
                            self.blame(self.anchor(e, site), f, None, report::Kinds::of(&args))
                        })
                    }
                    Target::Closure {
                        module,
                        id,
                        env,
                        forward,
                        slots,
                        name,
                        kernel,
                        origin,
                        ..
                    } => {
                        if kernel.is_some() {
                            if let Some(v) = self.specialized(fun, &args) {
                                return Ok(v);
                            }
                        }
                        if module.specialize_library && *origin == 0 {
                            match self.standard_fast(name, &mut args, site) {
                                Ok(Some(v)) => return Ok(v),
                                Err(e) => {
                                    let given = report::Kinds::of(&args);
                                    return Err(self.blame(self.anchor(e, site), f, None, given));
                                }
                                Ok(None) => {}
                            }
                        } else if !module.data.library && module.data.functions[*id].flat {
                            if self.depth >= MAX_CALLS {
                                return Err(self.exhausted(site));
                            }
                            self.depth += 1;
                            self.stack.push((name.clone(), self.caller_site));
                            let parent = self.gc.enter(self.next);
                            let public = self.public.is_some().then(|| self.public.take());
                            let mut frame = Frame::new(
                                self,
                                module.clone(),
                                env.clone(),
                                forward.clone(),
                                site,
                            );
                            frame.slots = slots.clone();
                            let result = frame
                                .callback(*id, args)
                                .map_err(|e| frame.ctx.anchor(e, site).seal());
                            if let Some(public) = public {
                                self.public = public;
                            }
                            self.gc.exit(parent, &mut self.store, &result, None);
                            self.stack.pop();
                            self.depth -= 1;
                            return result;
                        }
                    }
                    _ => {}
                }
            }
        }
        self.apply(fun.clone(), Vec::from(args), site)
    }
    pub fn apply(&mut self, fun: V, args: Vec<V>, site: Site) -> R<V> {
        self.descend(site)?;
        if let Some(result) = self.specialized(&fun, &args) {
            return Ok(result);
        }
        let depth = self.depth;
        let parent = self.gc.enter(self.next);
        let base = self.stack.len();
        let mut at = site;
        let caller = self.caller_site;
        let public = self.public.clone();
        let mut chain = Chain::default();
        let result = self
            .dispatch(fun, args, &mut at, base, &mut chain)
            .map_err(|e| self.leave(e, at, chain));
        if public.is_some() || self.public.is_some() {
            self.public = public;
        }
        self.gc.exit(parent, &mut self.store, &result, None);
        self.stack.truncate(base);
        self.caller_site = caller;
        self.depth = depth;
        result
    }
    #[cold]
    fn leave(&self, e: Flow, at: Site, chain: Chain) -> Flow {
        let mut e = self.anchor(e, at);
        if let Some(call) = chain.public {
            e = self.blame(e, &call.fun, call.via.as_ref(), call.given);
        }
        if chain.user {
            e.seal()
        } else {
            e
        }
    }
    fn dispatch(
        &mut self,
        fun: V,
        args: Vec<V>,
        at: &mut Site,
        base: usize,
        chain: &mut Chain,
    ) -> R<V> {
        let mut pending = Vec::new();
        let mut handler = None;
        let result = match self.transfer(fun, args, at, base, &mut pending, &mut handler, chain) {
            Err(Flow::Break(v, site)) => {
                let Some(outside) = handler else {
                    return Err(Flow::Break(v, site));
                };
                // Memo calls inside the handler did not complete.
                pending.truncate(outside);
                v
            }
            result => result?,
        };
        for (k, key) in pending.into_iter().rev() {
            // Keys are recursively hashable. Only the result can expose
            // a new handle to an older table. Avoid visiting every previous
            // entry at region exit when this write names no newer handle.
            if result.reach().handle > k {
                self.gc.write(k);
            }
            self.store
                .memo
                .entry(k)
                .or_default()
                .insert(key, result.clone());
        }
        Ok(result)
    }
    /// Run a chain of tail calls. `pending` lists the memo entries awaiting its
    /// result. `handler` is their number when the last `breakable` was entered.
    /// Every call after that one belongs to it, and an earlier `breakable`
    /// would only pass its result on.
    #[allow(clippy::too_many_arguments)]
    fn transfer(
        &mut self,
        mut fun: V,
        mut args: Vec<V>,
        at: &mut Site,
        base: usize,
        pending: &mut Vec<(usize, V)>,
        handler: &mut Option<usize>,
        chain: &mut Chain,
    ) -> R<V> {
        let caller = self.caller_site;
        // The partial that the current call applied.
        let mut via = None;
        loop {
            if self.row_fuel != 0 {
                self.charge(8)?;
            }
            let f = match fun {
                Fun(f) => f,
                other => return Err(report::not_callable(&other)),
            };
            if args.len() > f.max {
                return Err(self.arity(&f, args.len()));
            }
            if let Target::Partial(target, slots) = &f.target {
                let mut filled = slots.clone();
                let mut new = args.into_iter();
                for v in &mut filled {
                    if matches!(v, Hole) {
                        if let Some(x) = new.next() {
                            *v = x
                        } else {
                            break;
                        }
                    }
                }
                filled.extend(new);
                args = filled;
                fun = target.clone();
                via.get_or_insert(f);
                continue;
            }
            if args.len() < f.min {
                args.resize(f.min, Hole)
            }
            let h = args.iter().filter(|x| matches!(x, Hole)).count();
            if h != 0 {
                let max = f.max - args.len() + h;
                // A definition such as `list` that got no arguments keeps its name.
                let target = match via {
                    Some(p) if p.min == h => match &p.target {
                        Target::Partial(Fun(q), _) if self.label(q).is_some() => {
                            Target::Partial(Fun(q.clone()), vec![Hole; h])
                        }
                        _ if self.label(&p).is_some() => Target::Partial(Fun(p), vec![Hole; h]),
                        _ => Target::Partial(Fun(f), args),
                    },
                    _ => Target::Partial(Fun(f), args),
                };
                return Ok(callable(h, max, target));
            }
            match &f.target {
                Target::Partial(..) => unreachable!(),
                Target::Compose(a, b) => {
                    let given = report::Kinds::of(&args);
                    let v = self
                        .apply(a.clone(), args, *at)
                        .map_err(|e| self.blame(e, &f, None, given))?;
                    fun = b.clone();
                    args = vec![v];
                }
                Target::Memo(k, target) => {
                    if self.row_fuel != 0 {
                        self.charge(64)?;
                        for arg in &args {
                            rows::scalar(arg)?;
                        }
                    }
                    let key = list(args.iter().cloned());
                    key.hashable()?;
                    if let Some(v) = self.store.memo.get(k).and_then(|m| m.get(&key)) {
                        return Ok(v.clone());
                    }
                    pending.push((*k, key));
                    fun = target.clone();
                }
                Target::Builtin("breakable") if matches!(args[0], Fun(_)) => {
                    *handler = Some(pending.len());
                    fun = args.pop().unwrap();
                }
                Target::Builtin(n) => {
                    return self
                        .builtin(n, &args, *at)
                        .map_err(|e| self.failed(e, *at, &f, via.as_ref(), &args, chain))
                }
                Target::Closure {
                    module,
                    id,
                    env,
                    forward,
                    slots,
                    name,
                    origin,
                    ..
                } => {
                    // No source-name assumptions about user code or alternate
                    // libraries. Only canonical closures are eligible.
                    if module.specialize_library && *origin == 0 {
                        let fast = self
                            .standard_fast(name, &mut args, *at)
                            .map_err(|e| self.failed(e, *at, &f, via.as_ref(), &args, chain));
                        if let Some(v) = fast? {
                            return Ok(v);
                        }
                    }
                    if !module.data.library {
                        if !chain.user {
                            if self.depth >= MAX_CALLS {
                                return fail("Resource");
                            }
                            self.depth += 1;
                            chain.user = true;
                        }
                        self.stack.truncate(base);
                        self.stack.push((name.clone(), caller));
                        if self.public.is_some() {
                            self.public = None;
                        }
                        if chain.public.is_some() {
                            chain.public = None;
                        }
                    } else {
                        if *origin != 0 {
                            *at = *origin;
                        }
                        if self.public.is_none() {
                            self.public = Some(Rc::new(name.clone()));
                        }
                        if chain.public.is_none() {
                            chain.public = Some(Public {
                                fun: f.clone(),
                                via: via.take(),
                                given: report::Kinds::of(&args),
                            });
                        }
                    }
                    let mut frame =
                        Frame::new(self, module.clone(), env.clone(), forward.clone(), *at);
                    frame.slots = slots.clone();
                    frame.parameters(*id, args)?;
                    match frame.run(*id) {
                        Ok(v) | Err(Flow::Return(v, _)) => return Ok(v),
                        Err(Flow::Tail(next, xs, site)) => {
                            if !module.data.library {
                                self.caller_site = site;
                            }
                            if self.gc.due() {
                                self.gc.tail(&mut self.store, &next, &xs, pending);
                            }
                            fun = next;
                            args = xs;
                            *at = site;
                            via = None;
                        }
                        Err(f) => return Err(f),
                    }
                }
            }
        }
    }
    #[cold]
    fn failed(
        &self,
        e: Flow,
        at: Site,
        fun: &Rc<Callable>,
        via: Option<&Rc<Callable>>,
        args: &[V],
        chain: &Chain,
    ) -> Flow {
        let e = self.anchor(e, at);
        if chain.public.is_some() {
            return e;
        }
        self.blame(e, fun, via, report::Kinds::of(args))
    }
    fn builtin(&mut self, n: &str, args: &[V], site: Site) -> R<V> {
        if self.row_fuel != 0 {
            if let Some(value) = self.row_service(n, args, site)? {
                return Ok(value);
            }
        }
        if n == "puts" {
            if !args.is_empty() {
                self.output
                    .console(args.iter().map(V::text).collect::<Vec<_>>().join(" "));
            }
            return Ok(Nil);
        }
        let a = &args[0];
        match n {
            "int" => Ok(match a {
                Int(_) => a.clone(),
                Bool(b) => int(*b as u8),
                Dec(x) => Int(Integer::from_f64(x.round()).unwrap()),
                Str(s) => {
                    let t = s.trim_matches(unicode::space);
                    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
                    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                        Int(t.parse().unwrap())
                    } else {
                        Nil
                    }
                }
                _ => return fail("Type"),
            }),
            "breakable" => fail("Type"),
            "memoize" => {
                let f = a.fun()?;
                let id = self.fresh();
                self.store.memo.insert(id, HashMap::new());
                self.gc.register(id, &self.store);
                Ok(callable(f.min, f.max, Target::Memo(id, a.clone())))
            }
            "unfold" => {
                args[1].fun()?;
                Ok(self.stream(a.clone(), StreamStep::User(args[1].clone()), site))
            }
            "require" => {
                let Bool(ok) = a else { return fail("Type") };
                let code = args[1].string()?;
                let Some(code) = [
                    "Type",
                    "Arity",
                    "Pattern",
                    "Domain",
                    "Empty",
                    "Hash",
                    "Numeric",
                    "ZeroDivision",
                    "Regex",
                ]
                .into_iter()
                .find(|s| *s == code) else {
                    return fail("Domain");
                };
                if *ok {
                    Ok(Nil)
                } else {
                    Err(report::required(code))
                }
            }
            "upper" => Ok(string(unicode::upper(a.string()?))),
            "lower" => Ok(string(unicode::lower(a.string()?))),
            "md5" => {
                let bytes = native::md5_hex(a.string()?);
                Ok(string(std::str::from_utf8(&bytes).unwrap()))
            }
            "split" => {
                let sep = a.string()?;
                let s = args[1].string()?;
                if sep.is_empty() {
                    Ok(list(unicode::units(s).into_iter().map(string)))
                } else {
                    Ok(list(s.split(sep).map(string)))
                }
            }
            "regex_match" | "regex_match_all" => {
                self.regex
                    .search(a.string()?, args[1].string()?, n == "regex_match_all")
            }
            "read" => Ok(http::read(a.string()?, &self.output.base, self.output.mock)
                .map(string)
                .unwrap_or(Nil)),
            _ => binary(n, a, &args[1]).map_err(|e| e.operands(n, a, &args[1])),
        }
    }
}
