//! Uniform saturation, proper tail transfers, and the thirteen public services.
use super::*;
use crate::value::{int, list, string};
use V::*;

/// Active applications, library callbacks included. One user call can hold up
/// to three (sort calls a merge, which calls the comparator), so this keeps
/// the 1,024 nested user calls that §12 requires.
pub(super) const MAX_CALLS: usize = 4096;

pub struct Callable {
    pub min: usize,
    pub max: usize,
    pub(super) target: Target,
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
pub fn callable(min: usize, max: usize, target: Target) -> V {
    Fun(Rc::new(Callable { min, max, target }))
}
pub fn services(externals: bool) -> Env {
    let mut env = HashMap::new();
    let mut bind = |n: &'static str, min, max| {
        env.insert(
            n.to_string(),
            Slot::Service(callable(min, max, Target::Builtin(n))),
        );
    };
    for n in [
        "int",
        "type",
        "memoize",
        "uncons",
        "breakable",
        "upper",
        "lower",
        "md5",
    ] {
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
impl Context {
    /// Common saturated calls need no heap argument vector. Retain the
    /// same depth, diagnostics and reclamation region as normal dispatch.
    pub fn fixed<const N: usize>(&mut self, fun: V, args: [V; N], site: Site) -> R<V> {
        self.invoke(&fun, args, site)
    }
    pub(super) fn invoke<const N: usize>(&mut self, fun: &V, mut args: [V; N], site: Site) -> R<V> {
        if self.depth >= MAX_CALLS {
            return Err(self.anchor(Flow::Code("Resource"), site));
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
                        };
                    }
                    Target::Builtin(n) if !matches!(*n, "breakable" | "uncons" | "memoize") => {
                        return self
                            .builtin(n, &args, site)
                            .map_err(|e| self.anchor(e, site))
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
                            self.depth += 1;
                            let result = self.standard_fast(name, &mut args, site);
                            self.depth -= 1;
                            match result {
                                Ok(Some(v)) => return Ok(v),
                                Err(e) => return Err(self.anchor(e, site)),
                                Ok(None) => {}
                            }
                        } else if !module.data.library && module.data.functions[*id].flat {
                            self.depth += 1;
                            self.stack.push((name.clone(), self.caller_site));
                            let parent = self.gc.enter(self.next);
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
                                .map_err(|e| frame.ctx.anchor(e, site));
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
        if self.depth >= MAX_CALLS {
            return Err(self.anchor(Flow::Code("Resource"), site));
        }
        if let Some(result) = self.specialized(&fun, &args) {
            return Ok(result);
        }
        self.depth += 1;
        let parent = self.gc.enter(self.next);
        let base = self.stack.len();
        let mut at = site;
        let caller = self.caller_site;
        let result = self
            .dispatch(fun, args, &mut at, base)
            .map_err(|e| self.anchor(e, at));
        self.gc.exit(parent, &mut self.store, &result, None);
        self.stack.truncate(base);
        self.caller_site = caller;
        self.depth -= 1;
        result
    }
    fn dispatch(&mut self, mut fun: V, mut args: Vec<V>, at: &mut Site, base: usize) -> R<V> {
        let mut pending = Vec::new();
        let caller = self.caller_site;
        let result = loop {
            let f = fun.fun()?.clone();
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
                continue;
            }
            if args.len() > f.max {
                return fail("Arity");
            }
            if args.len() < f.min {
                args.resize(f.min, Hole)
            }
            let h = args.iter().filter(|x| matches!(x, Hole)).count();
            if h != 0 {
                break callable(h, f.max - args.len() + h, Target::Partial(fun, args));
            }
            match &f.target {
                Target::Partial(..) => unreachable!(),
                Target::Compose(a, b) => {
                    let v = self.apply(a.clone(), args, *at)?;
                    fun = b.clone();
                    args = vec![v];
                }
                Target::Memo(k, target) => {
                    let key = list(args.iter().cloned());
                    key.hashable()?;
                    if let Some(v) = self.store.memo.get(k).and_then(|m| m.get(&key)) {
                        break v.clone();
                    }
                    pending.push((*k, key));
                    fun = target.clone();
                }
                Target::Builtin(n) => break self.builtin(n, &args, *at)?,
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
                        if let Some(v) = self.standard_fast(name, &mut args, *at)? {
                            break v;
                        }
                    }
                    if !module.data.library {
                        self.stack.truncate(base);
                        self.stack.push((name.clone(), caller));
                    } else if *origin != 0 {
                        *at = *origin;
                    }
                    let mut frame =
                        Frame::new(self, module.clone(), env.clone(), forward.clone(), *at);
                    frame.slots = slots.clone();
                    frame.parameters(*id, args)?;
                    match frame.run(*id) {
                        Ok(v) | Err(Flow::Return(v, _)) => break v,
                        Err(Flow::Tail(next, xs, site)) => {
                            if !module.data.library {
                                self.caller_site = site;
                            }
                            if self.gc.due() {
                                self.gc.tail(&mut self.store, &next, &xs, &pending);
                            }
                            fun = next;
                            args = xs;
                            *at = site;
                        }
                        Err(f) => return Err(f),
                    }
                }
            }
        };
        for (k, key) in pending.into_iter().rev() {
            // Keys are recursively hashable. Only the result can expose
            // a new handle to an older table. Avoid tracing every previous
            // entry at region exit when this write contains no references.
            if result.may_trace() {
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
    fn builtin(&mut self, n: &str, args: &[V], site: Site) -> R<V> {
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
            "type" => Ok(string(a.tag())),
            "memoize" => {
                let f = a.fun()?;
                let id = self.fresh();
                self.store.memo.insert(id, HashMap::new());
                self.gc.register(id, &self.store);
                Ok(callable(f.min, f.max, Target::Memo(id, a.clone())))
            }
            "uncons" => Ok(self.probe(a)?.map(|(x, xs)| list([x, xs])).unwrap_or(Nil)),
            "breakable" => match self.apply(a.clone(), vec![], site) {
                Err(Flow::Break(v, _)) => Ok(v),
                r => r,
            },
            "unfold" => {
                args[1].fun()?;
                Ok(Lazy(Rc::new(Stream {
                    ended: false,
                    site,
                    seed: a.clone(),
                    step: StreamStep::User(args[1].clone()),
                    prefix: Default::default(),
                })))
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
                    fail(code)
                }
            }
            "upper" => Ok(string(unicode::upper(a.string()?))),
            "lower" => Ok(string(unicode::lower(a.string()?))),
            "md5" => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let mut bytes = [0; 32];
                for (pair, byte) in bytes
                    .chunks_exact_mut(2)
                    .zip(md5::compute(a.string()?.as_bytes()).0)
                {
                    pair[0] = HEX[(byte >> 4) as usize];
                    pair[1] = HEX[(byte & 15) as usize];
                }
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
            _ => binary(n, a, &args[1]),
        }
    }
}
