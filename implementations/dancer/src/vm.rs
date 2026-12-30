mod collections;
mod heap;
mod numeric;
pub(crate) use numeric::Quickening;
mod pipeline;
use super::{
    bytecode::*,
    pattern::{Observations, PatternMode},
    value::*,
    *,
};
use heap::{Id, MemoId, MemoKey, Store};
pub(crate) use heap::{Marker, Trace};
use num_bigint::BigInt;
use num_traits::FromPrimitive;
use std::cell::Cell;
use std::collections::HashMap;
use Value::*;

/// Active applications, library callbacks included. One user call can hold up
/// to three (sort calls a merge, which calls the comparator), so this keeps
/// the 1,024 nested user calls that §7.2 requires. A browser gives a worker
/// about 1 MiB of native stack that nothing can enlarge. Chromium fits 500 of
/// the smallest applications in it, and running out would end the instance.
pub(crate) const MAX_CALLS: usize = if cfg!(target_family = "wasm") {
    320
} else {
    4096
};

pub trait Host {
    fn event(&mut self, _: runner::Event) {}
    fn puts(&mut self, _: String) {}
    fn read(&mut self, _: &str) -> Option<String> {
        None
    }
}
impl Host for () {}

#[derive(Clone)]
enum Place {
    Frozen(Value),
    Cell(Id, bool),
    Service(Value),
}
#[derive(Clone, Default)]
pub struct Env {
    visible: Vec<(Name, Place)>,
    // While executing a function, borrow its immutable closure environment
    // through a shared owner. Captures themselves are always flat.
    captured: Option<Rc<Env>>,
    // A forward capture can satisfy a read in this function, but must yield
    // to a closer reservation at a nested closure creation site.
    pending: Vec<(Name, Place)>,
}
impl Env {
    fn visible(&self, n: &str) -> Option<&Place> {
        self.visible
            .iter()
            .rev()
            .find(|(k, _)| &**k == n)
            .map(|(_, v)| v)
            .or_else(|| self.captured.as_ref()?.visible(n))
    }
    fn lookup(&self, n: &str) -> Option<&Place> {
        self.visible(n).or_else(|| {
            let env = self.captured.as_deref().unwrap_or(self);
            env.pending.iter().find(|(k, _)| &**k == n).map(|(_, v)| v)
        })
    }
    fn service(&self, n: &str) -> bool {
        matches!(self.lookup(n), Some(Place::Service(_)))
    }
    pub fn bind(&mut self, n: Name, v: Value) {
        self.visible.push((n, Place::Frozen(v)))
    }
    pub fn services() -> Self {
        let mut env = Self::default();
        for (n, arity) in [
            ("+", 2),
            ("-", 2),
            ("*", 2),
            ("/", 2),
            ("%", 2),
            ("==", 2),
            ("!=", 2),
            ("<", 2),
            ("<=", 2),
            (">", 2),
            (">=", 2),
            ("int", 1),
            ("type", 1),
            ("memoize", 1),
            ("uncons", 1),
            ("unfold", 2),
            ("breakable", 1),
            ("require", 2),
            ("split", 2),
            ("upper", 1),
            ("lower", 1),
            ("md5", 1),
            ("regex_match", 2),
            ("regex_match_all", 2),
        ] {
            env.visible
                .push((n.into(), Place::Service(Function::native(n, arity, false))));
        }
        env
    }
    pub fn add_io(&mut self) {
        self.bind("puts".into(), Function::native("puts", 0, true));
        self.bind("read".into(), Function::native("read", 1, false));
    }
}

impl Store {
    fn fetch(&self, env: &Env, n: &str, p: Pos) -> Result<Value> {
        match env.lookup(n) {
            Some(Place::Frozen(v) | Place::Service(v)) => Some(v.clone()),
            Some(Place::Cell(id, _)) => self.cells[*id].clone(),
            None => None,
        }
        .ok_or_else(|| {
            Error::new("Name", p).because(format!("unknown or uninitialized binding {n}"))
        })
    }
}

type Slots = Vec<Option<Value>>;
#[derive(Clone, Copy)]
struct Limits {
    min: usize,
    max: Option<usize>,
}
pub struct Function {
    limits: Limits,
    target: Target,
}
enum Target {
    Code(Rc<Proto>, Rc<Env>, Name),
    Service(&'static str),
    Partial(Rc<Function>, Slots),
    Compose(Value, Value),
    Memo(MemoId, Value),
}
impl Drop for Function {
    fn drop(&mut self) {
        let limits = self.limits;
        let target = std::mem::replace(&mut self.target, Target::Service(""));
        if !matches!(target, Target::Service(_)) {
            discard(target, |target| Self::create(limits, target));
        }
    }
}
impl Function {
    fn create(limits: Limits, target: Target) -> Value {
        Func(Rc::new(Self { limits, target }))
    }
    fn native(n: &'static str, k: usize, rest: bool) -> Value {
        Self::create(
            Limits {
                min: k,
                max: (!rest).then_some(k),
            },
            Target::Service(n),
        )
    }
}
struct Activation {
    regs: Vec<Value>,
    cells: HashMap<Reg, Id>,
    scopes: Vec<usize>,
    observations: HashMap<Reg, Observations>,
    current: Cell<Pos>,
}
impl Activation {
    fn new(code: &Proto, p: Pos) -> Self {
        Self {
            regs: vec![Nil; code.regs],
            cells: HashMap::new(),
            scopes: vec![],
            observations: HashMap::new(),
            current: Cell::new(p),
        }
    }
}
enum Exit {
    Done(Value),
    Tail(Value, Slots, Pos),
}
pub struct Vm<'a> {
    modules: Vec<Rc<Proto>>,
    standard: Env,
    pub store: Store,
    pub host: &'a mut dyn Host,
    depth: usize,
    fast: bool,
    collect: bool,
    stress: bool,
    stats: bool,
    library_shortcuts: usize,
    quick_calls: usize,
    frames: Vec<(Activation, Env)>,
    // Memory in use after the latest collection.
    settled: isize,
    pub(crate) passes: usize,
    peak: usize,
    reclaimed: usize,
}
impl Drop for Vm<'_> {
    fn drop(&mut self) {
        if self.stats {
            eprintln!(
                "{} gc passes={} peak_slots={} live_slots={} reclaimed={} library_shortcuts={} quick_calls={}",
                env!("CARGO_PKG_NAME"),
                self.passes,
                self.peak.max(self.store.capacity()),
                self.store.live(),
                self.reclaimed,
                self.library_shortcuts,
                self.quick_calls
            );
        }
    }
}
impl<'a> Vm<'a> {
    pub fn new(host: &'a mut dyn Host, fast: bool) -> Self {
        let mode = std::env::var("SANTA_DANCER_GC").unwrap_or_default();
        Self {
            modules: vec![],
            standard: Env::default(),
            store: Store::default(),
            host,
            depth: 0,
            fast: fast && std::env::var("SANTA_DANCER_FAST").as_deref() != Ok("0"),
            collect: mode != "off",
            stress: mode == "stress",
            stats: std::env::var("SANTA_DANCER_STATS").as_deref() == Ok("1"),
            library_shortcuts: 0,
            quick_calls: 0,
            frames: vec![],
            settled: 0,
            passes: 0,
            peak: 0,
            reclaimed: 0,
        }
    }
    #[inline]
    fn safepoint(&mut self, p: Pos, roots: &dyn Trace) -> Result<()> {
        if self.collect && (self.stress || self.store.due()) {
            self.sweep(roots);
        }
        if memory::due() {
            self.reclaim(p, roots)?;
        }
        Ok(())
    }
    /// Raises Resource if the program holds too much memory. Every value that
    /// is still needed must be reachable from the roots. Call it when
    /// memory::due says so, after each step of a loop that keeps its results.
    #[cold]
    pub(crate) fn reclaim(&mut self, p: Pos, roots: &dyn Trace) -> Result<()> {
        // Most memory is counted by reference. Only slots need a collection,
        // and only a growing program is worth another one.
        let grown = memory::used() - self.settled >= memory::step();
        if self.collect && (self.stress || self.store.live() > 0 && grown) {
            self.sweep(roots);
        }
        memory::proceed(p)?;
        if self.stress {
            memory::watch();
        }
        Ok(())
    }
    #[cold]
    fn sweep(&mut self, roots: &dyn Trace) {
        let before = self.store.live();
        self.peak = self.peak.max(self.store.capacity());
        self.store.collect(&(roots, &self.standard));
        self.reclaimed += before - self.store.live();
        self.settled = memory::used();
        self.passes += 1;
    }
    pub fn install(&mut self, modules: &[Rc<Proto>], standard: &Env) {
        if !modules.is_empty() {
            self.standard = standard.clone();
            self.modules = modules.to_vec();
            self.store.imports.resize(modules.len(), None);
        }
    }
    pub fn run(&mut self, code: &Proto, env: &mut Env) -> Result<Value> {
        let mut frame = Activation::new(code, Pos::START);
        let result = self.execute(code, env, &mut frame, None, &());
        let site = frame.current.get();
        result
            .and_then(|exit| {
                let Exit::Done(v) = exit else { unreachable!() };
                if self.collect && self.stats {
                    self.sweep(&(&*env, &v))
                }
                self.safepoint(site, &(&*env, &v))?;
                Ok(v)
            })
            .map_err(|mut e| {
                e.payload = None;
                e.frame("<top-level>".into(), site)
            })
    }
    fn close(
        &mut self,
        code: Rc<Proto>,
        env: &Env,
        self_ref: &Option<Rc<SelfRef>>,
        forward: &Forward,
        frame: &mut Activation,
    ) -> Value {
        let mut captured = Env::default();
        let eligible = self_ref
            .as_ref()
            .filter(|b| !b.memo || env.service("memoize"));
        for n in &code.needs {
            if let Some(b) = eligible.filter(|b| b.name == *n) {
                captured.visible.push((
                    n.clone(),
                    Place::Cell(
                        *frame
                            .cells
                            .entry(b.slot)
                            .or_insert_with(|| self.store.alloc(None)),
                        b.mutable,
                    ),
                ));
            } else if let Some(place) = env.visible(n) {
                captured.visible.push((n.clone(), place.clone()));
            } else if let Some(candidate) = forward.get(n) {
                if let Some(slot) = candidate {
                    let slot_id = *frame
                        .cells
                        .entry(*slot)
                        .or_insert_with(|| self.store.alloc(None));
                    // Forward writes use the mutability of the actual declaration.
                    captured
                        .pending
                        .push((n.clone(), Place::Cell(slot_id, frame.regs[*slot].truth())));
                }
            } else if let Some(place) = env.lookup(n) {
                captured.pending.push((n.clone(), place.clone()));
            }
        }
        let name = if eligible.is_some() {
            code.name.clone()
        } else {
            "<lambda>".into()
        };
        let min = code.params.len();
        Function::create(
            Limits {
                min,
                max: code.rest.is_none().then_some(min),
            },
            Target::Code(code, Rc::new(captured), name),
        )
    }
    fn execute(
        &mut self,
        code: &Proto,
        env: &mut Env,
        frame: &mut Activation,
        origin: Option<Pos>,
        roots: &dyn Trace,
    ) -> Result<Exit> {
        let mut pc = 0;
        loop {
            let (pos, op) = &code.code[pc];
            pc += 1;
            let p = origin.unwrap_or(*pos);
            frame.current.set(p);
            if let Op::Closure(d, i, b, forward) = op {
                frame.regs[*d] = self.close(code.nested[*i].clone(), env, b, forward, frame);
                continue;
            }
            let r = &mut frame.regs;
            match op {
                Op::Closure(..) => unreachable!(),
                Op::Import(d, id) => {
                    if self.store.imports[*id].is_none() {
                        let code = self.modules[*id].clone();
                        let mut local = self.standard.clone();
                        let mut child = Activation::new(&code, p);
                        // A module is a control boundary, not an extra user call.
                        match self.execute(
                            &code,
                            &mut local,
                            &mut child,
                            None,
                            &(roots, &*env, &*frame),
                        ) {
                            Ok(Exit::Done(value)) => self.store.imports[*id] = Some(value),
                            Ok(Exit::Tail(..)) => unreachable!(),
                            Err(mut error) => {
                                error.payload = None;
                                // The top level of a module belongs to the
                                // frame of the function that imports it.
                                frame.current.set(child.current.get());
                                return Err(error);
                            }
                        }
                    }
                    frame.regs[*d] = self.store.imports[*id].as_ref().unwrap().clone();
                }
                Op::Const(d, v) => r[*d] = v.clone(),
                Op::Copy(d, s) => r[*d] = r[*s].clone(),
                Op::Read(d, n) => r[*d] = self.store.fetch(env, n, p)?,
                Op::CheckWrite(d, n) => {
                    self.store.fetch(env, n, p)?;
                    let Some(Place::Cell(id, true)) = env.lookup(n) else {
                        return Err(Error::new("Immutable", p)
                            .because(format!("cannot assign to immutable binding {n}")));
                    };
                    frame.cells.insert(*d, *id);
                }
                Op::Store(d, s) => {
                    self.store.cells[frame.cells.remove(d).unwrap()] = Some(r[*s].clone())
                }
                Op::Unary(d, op, s) => r[*d] = std::mem::take(&mut r[*s]).unary(op, p)?,
                Op::Truth(d, s) => r[*d] = Bool(std::mem::take(&mut r[*s]).truth()),
                Op::Binary(d, op, a, b) => {
                    let left = std::mem::take(&mut r[*a]);
                    let right = std::mem::take(&mut r[*b]);
                    r[*d] = if &**op == ">>" {
                        let shape = left.function(p)?.limits;
                        right.function(p)?;
                        Function::create(shape, Target::Compose(left, right))
                    } else if &**op == "+" {
                        left.plus(right, p)?
                    } else {
                        left.binary(op, &right, p)?
                    };
                    if memory::due() {
                        self.reclaim(p, &(roots, &*env, &*frame))?;
                    }
                }
                Op::Open(d, s) => {
                    let Int(a) = std::mem::take(&mut r[*s]) else {
                        return Err(Error::new("Type", p));
                    };
                    r[*d] = Range(Rc::new(value::RangeDesc {
                        start: a,
                        end: None,
                        inclusive: false,
                    }))
                }
                Op::Index(d, x, key) => {
                    let v = self.index(
                        &frame.regs[*x],
                        &frame.regs[*key],
                        p,
                        &(roots, &*env, &*frame),
                    )?;
                    frame.regs[*x] = Nil;
                    frame.regs[*key] = Nil;
                    frame.regs[*d] = v;
                }
                Op::Hash(k) => r[*k].check_hash(p)?,
                Op::List(d, set) => {
                    r[*d] = if *set {
                        Set(Rc::default())
                    } else {
                        List(Rc::default())
                    }
                }
                Op::Append(d, s, spread) => {
                    let value = std::mem::take(&mut r[*s]);
                    if *spread {
                        let mut builder = std::mem::take(&mut r[*d]);
                        self.expand(&mut builder, value, p, &(roots, &*env, &*frame))?;
                        frame.regs[*d] = builder;
                    } else {
                        Self::append(&mut r[*d], value, p)?
                    }
                    if memory::due() {
                        self.reclaim(p, &(roots, &*env, &*frame))?;
                    }
                }
                Op::Dict(d) => r[*d] = Dict(Rc::default()),
                Op::Put(d, k, v) => {
                    let (key, v) = (std::mem::take(&mut r[*k]), std::mem::take(&mut r[*v]));
                    let Dict(t) = &mut r[*d] else { unreachable!() };
                    Rc::make_mut(t).insert(key, v);
                    if memory::due() {
                        self.reclaim(p, &(roots, &*env, &*frame))?;
                    }
                }
                Op::Expand(d, s) => {
                    let mut items = List(Rc::default());
                    let source = std::mem::take(&mut r[*s]);
                    self.expand(&mut items, source, p, &(roots, &*env, &*frame))?;
                    // The call will store each argument on its own.
                    if let List(xs) = &items {
                        memory::need(xs.len() * size_of::<Value>(), p)?;
                    }
                    frame.regs[*d] = items;
                }
                Op::Enter => frame.scopes.push(env.visible.len()),
                Op::Leave => env.visible.truncate(frame.scopes.pop().unwrap()),
                Op::Reserve(slot, mutable) => {
                    // Delay allocation until self-reference, forward capture or mutation actually needs it.
                    r[*slot] = Bool(*mutable)
                }
                Op::Define(b, s) => {
                    let reserved = frame.cells.remove(&b.slot);
                    let place =
                        if let Some(id) = reserved.filter(|_| !b.memo || env.service("memoize")) {
                            self.store.cells[id] = Some(r[*s].clone());
                            Place::Cell(id, b.mutable)
                        } else {
                            self.place(r[*s].clone(), b.mutable)
                        };
                    env.visible.push((b.name.clone(), place));
                }
                Op::Bind(pat, s, mutable) => self.bind(
                    pat,
                    &frame.regs[*s],
                    *mutable,
                    env,
                    origin,
                    &frame.current,
                    &(roots, &*frame),
                )?,
                Op::Try(pat, s, matching, fail) => {
                    if !*matching && matches!(r[*s], Nil) {
                        pc = *fail;
                        continue;
                    }
                    let mut obs = frame.observations.remove(s).unwrap_or_default();
                    let bindings = self.decompose(
                        pat,
                        &frame.regs[*s],
                        &mut obs,
                        if *matching {
                            PatternMode::Match
                        } else {
                            PatternMode::IfLet
                        },
                        &frame.current,
                        &(roots, &*env, &*frame),
                    )?;
                    if *matching && obs.has_data() {
                        frame.observations.insert(*s, obs);
                    }
                    if !*matching {
                        frame.regs[*s] = Nil
                    }
                    if let Some(bindings) = bindings {
                        frame.scopes.push(env.visible.len());
                        for (k, v) in bindings {
                            env.bind(k, v)
                        }
                    } else {
                        pc = *fail
                    }
                }
                Op::Jump(target) => pc = *target,
                Op::Branch(s, test, target) => {
                    if r[*s].truth() == *test {
                        pc = *target
                    }
                }
                Op::Present(s, target) => {
                    if !matches!(std::mem::take(&mut r[*s]), Nil) {
                        pc = *target
                    }
                }
                Op::Clear(s) => {
                    r[*s] = Nil;
                    frame.observations.remove(s);
                }
                Op::Call(d, f, args) => {
                    let callee = std::mem::take(&mut r[*f]);
                    let mut slots = arguments(args, r);
                    if self.fast && !self.stress && self.depth < MAX_CALLS && slots.len() == 3 {
                        if let Some((_, Op::Store(slot, src))) = code.code.get(pc) {
                            if src == d {
                                let id = frame.cells[slot];
                                if let Some(value) = self.assign_assoc(&callee, &mut slots, id, p) {
                                    r[*d] = value?;
                                    frame.cells.remove(slot);
                                    pc += 1;
                                    continue;
                                }
                            }
                        }
                    }
                    frame.regs[*d] = self.apply(callee, slots, p, &(roots, &*env, &*frame))?;
                    if memory::due() {
                        self.reclaim(p, &(roots, &*env, &*frame))?;
                    }
                }
                Op::Tail(f, args) => {
                    return Ok(Exit::Tail(
                        std::mem::take(&mut r[*f]),
                        arguments(args, r),
                        p,
                    ))
                }
                Op::Return(s) => return Ok(Exit::Done(std::mem::take(&mut r[*s]))),
                Op::Control(ret, s) => {
                    let mut err = Error::new("Control", p);
                    if !*ret {
                        err.payload = Some(r[*s].clone())
                    }
                    return Err(err);
                }
            }
        }
    }
    fn place(&mut self, v: Value, mutable: bool) -> Place {
        if mutable {
            Place::Cell(self.store.alloc(Some(v)), true)
        } else {
            Place::Frozen(v)
        }
    }
    fn bind(
        &mut self,
        pat: &syntax::Pattern,
        value: &Value,
        mutable: bool,
        env: &mut Env,
        origin: Option<Pos>,
        current: &Cell<Pos>,
        roots: &dyn Trace,
    ) -> Result<()> {
        if let syntax::P::Name(n) = &pat.1 {
            env.visible
                .push((n.clone(), self.place(value.clone(), mutable)));
            return Ok(());
        }
        // Binding a concrete list to plain names never probes a stream or
        // fails on length. Missing items are nil and excess items ignored.
        if let (syntax::P::List(parts, None), List(xs)) = (&pat.1, value) {
            if parts
                .iter()
                .all(|part| matches!(part.1, syntax::P::Name(_) | syntax::P::Wild))
            {
                for (i, part) in parts.iter().enumerate() {
                    if let syntax::P::Name(name) = &part.1 {
                        let v = xs.get(i).cloned().unwrap_or(Nil);
                        env.visible.push((name.clone(), self.place(v, mutable)));
                    }
                }
                return Ok(());
            }
        }
        let site = origin.unwrap_or(pat.0);
        let bindings = self
            .decompose(
                pat,
                value,
                &mut Observations::default(),
                PatternMode::Bind { origin },
                current,
                &(roots, &*env),
            )?
            .ok_or_else(|| Error::new("Pattern", site))?;
        for (k, v) in bindings {
            env.visible.push((k, self.place(v, mutable)))
        }
        Ok(())
    }
    fn append(dst: &mut Value, item: Value, p: Pos) -> Result<()> {
        match dst {
            Set(set) => {
                item.check_hash(p)?;
                Rc::make_mut(set).insert(item, Nil)
            }
            List(xs) => Rc::make_mut(xs).push_back(item),
            _ => unreachable!(),
        }
        Ok(())
    }
    fn expand(&mut self, dst: &mut Value, mut src: Value, p: Pos, roots: &dyn Trace) -> Result<()> {
        // A stored List has no effects to interleave. Share or copy it whole.
        if let List(xs) = &src {
            match dst {
                List(out) if out.is_empty() => *dst = src,
                List(out) => Rc::make_mut(out).extend_from(xs, p)?,
                _ => {
                    for x in xs.iter() {
                        Self::append(dst, x.clone(), p)?
                    }
                }
            }
            return Ok(());
        }
        while let Some((item, tail)) = self.probe(&src, p, &(roots, &*dst))? {
            Self::append(dst, item, p)?;
            src = tail;
            if memory::due() {
                self.reclaim(p, &(roots, &src, &*dst))?;
            }
        }
        Ok(())
    }
    pub(crate) fn apply(
        &mut self,
        f: Value,
        args: Slots,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Value> {
        if self.depth >= MAX_CALLS {
            return Err(Error::new("Resource", p));
        }
        self.depth += 1;
        let answer = self.trampoline(f, args, p, roots);
        self.depth -= 1;
        answer
    }

    // Tail transfers replace (callee, arguments, site). Memo fills and
    // dynamic break boundaries need no caller register file.
    fn trampoline(
        &mut self,
        mut f: Value,
        mut args: Slots,
        mut p: Pos,
        roots: &dyn Trace,
    ) -> Result<Value> {
        let mut writes: Vec<(MemoId, MemoKey)> = vec![];
        let mut boundary = None;
        // The user function that left through the latest tail call. It is still
        // responsible for a library call or an application that fails there.
        let mut left = None;
        let answer = (|| -> Result<Value> {
            loop {
                self.safepoint(p, &(roots, &writes, (&f, &args)))?;
                let fun = f.function(p)?.clone();
                if let Target::Partial(target, slots) = &fun.target {
                    let mut supplied = args.into_iter();
                    args = slots.clone();
                    for slot in &mut args {
                        if slot.is_none() {
                            if let Some(x) = supplied.next() {
                                *slot = x
                            } else {
                                break;
                            }
                        }
                    }
                    args.extend(supplied);
                    f = Func(target.clone());
                    continue;
                }
                let Limits { min, max } = fun.limits;
                if max.is_some_and(|m| args.len() > m) {
                    return Err(Error::new("Arity", p));
                }
                if args.len() < min {
                    args.resize(min, None)
                }
                let holes = args.iter().filter(|x| x.is_none()).count();
                if holes != 0 {
                    return Ok(Function::create(
                        Limits {
                            min: holes,
                            max: max.map(|m| m - args.len() + holes),
                        },
                        Target::Partial(fun, args),
                    ));
                }
                match &fun.target {
                    Target::Partial(..) => unreachable!(),
                    Target::Memo(id, callee) => {
                        let key = MemoKey::new(&args, p)?;
                        if let Some(v) = self.store.memo[id.0].get(&key) {
                            return Ok(v.clone());
                        }
                        writes.push((*id, key));
                        f = callee.clone();
                    }
                    Target::Compose(a, b) => {
                        let v = self.apply(a.clone(), args, p, &(roots, &writes, b))?;
                        f = b.clone();
                        args = vec![Some(v)];
                    }
                    Target::Service("breakable") => {
                        boundary = Some(writes.len());
                        f = args.pop().unwrap().unwrap();
                    }
                    Target::Service(name) => {
                        return self.service(
                            name,
                            args.into_iter().flatten().collect(),
                            p,
                            &(roots, &writes),
                        )
                    }
                    Target::Code(proto, captured, name) => {
                        if self.fast && proto.library {
                            if let Some(answer) =
                                self.specialized(name, &mut args, p, &(roots, &writes))
                            {
                                if self.stats {
                                    self.library_shortcuts += 1;
                                }
                                return answer;
                            }
                        }
                        if self.fast && !proto.library && !self.stress {
                            if let Some(value) =
                                proto.cache.invoke(proto, captured, &self.store, &args)
                            {
                                if self.stats {
                                    self.quick_calls += 1;
                                }
                                return Ok(value);
                            }
                        }
                        let (mut frame, mut env) = self
                            .frames
                            .pop()
                            .unwrap_or_else(|| (Activation::new(proto, p), Env::default()));
                        env.visible.reserve(min + 1);
                        env.captured = Some(captured.clone());
                        frame.current.set(p);
                        frame.regs.resize(proto.regs, Nil);
                        let origin = proto.library.then_some(p);
                        let result = (|| {
                            for (i, pat) in proto.params.iter().enumerate() {
                                if let syntax::P::Name(n) = &pat.1 {
                                    env.bind(n.clone(), args[i].take().unwrap());
                                    continue;
                                }
                                if matches!(pat.1, syntax::P::Wild) {
                                    continue;
                                }
                                frame.current.set(origin.unwrap_or(pat.0));
                                self.bind(
                                    pat,
                                    args[i].as_ref().unwrap(),
                                    false,
                                    &mut env,
                                    origin,
                                    &frame.current,
                                    &(roots, &writes, &args),
                                )?;
                            }
                            if let Some(n) = &proto.rest {
                                if &**n != "_" {
                                    env.bind(n.clone(), Value::list(args.drain(min..).flatten()));
                                }
                            }
                            self.execute(proto, &mut env, &mut frame, origin, &(roots, &writes))
                        })();
                        let site = frame.current.get();
                        // Borrow the allocations across independent callbacks.
                        // A parked frame must never keep GC handles or values.
                        if self.frames.len() < 32
                            && frame.regs.capacity() <= 4096
                            && env.visible.capacity() <= 4096
                        {
                            frame.regs.clear();
                            frame.cells.clear();
                            frame.scopes.clear();
                            frame.observations.clear();
                            env.visible.clear();
                            env.captured = None;
                            self.frames.push((frame, env));
                        }
                        match result {
                            Ok(Exit::Done(v)) => return Ok(v),
                            Ok(Exit::Tail(next, params, site)) => {
                                if !proto.library {
                                    left = Some((name.clone(), site));
                                }
                                f = next;
                                args = params;
                                p = site;
                            }
                            Err(e) if proto.library => return Err(e),
                            Err(e) => {
                                left = None;
                                return Err(e.frame(name.clone(), site));
                            }
                        }
                    }
                }
            }
        })();
        let result = match answer {
            Ok(v) => v,
            Err(e) => {
                if let (Some(i), Some(payload)) = (boundary, e.payload.as_ref()) {
                    writes.truncate(i);
                    payload.clone()
                } else if let Some((name, site)) = left {
                    return Err(e.frame(name, site));
                } else {
                    return Err(e);
                }
            }
        };
        for (id, key) in writes.into_iter().rev() {
            memory::need(0, p)?;
            Rc::make_mut(&mut self.store.memo[id.0]).insert(key, result.clone());
        }
        Ok(result)
    }
    fn service(&mut self, n: &str, args: Vec<Value>, p: Pos, roots: &dyn Trace) -> Result<Value> {
        Ok(match n {
            "puts" => {
                if !args.is_empty() {
                    let mut line = String::new();
                    for (i, x) in args.iter().enumerate() {
                        if i != 0 {
                            line.push(' ')
                        }
                        x.append_to(&mut line, p)?
                    }
                    self.host.puts(line)
                }
                Nil
            }
            "read" => self
                .host
                .read(args[0].as_string(p)?)
                .map_or(Nil, Value::string),
            "type" => Value::string(args[0].tag()),
            "int" => match &args[0] {
                Int(x) => Int(x.clone()),
                Bool(b) => Int(u8::from(*b).into()),
                Dec(d) => Int(BigInt::from_f64(d.round()).unwrap()),
                Str(s) => {
                    let digits = s.trim_matches(|c| text::flags(c) & 512 != 0);
                    let tail = digits.strip_prefix(['+', '-']).unwrap_or(digits);
                    if !tail.is_empty() && tail.bytes().all(|c| c.is_ascii_digit()) {
                        Int(digits.parse().unwrap())
                    } else {
                        Nil
                    }
                }
                _ => return Err(Error::new("Type", p)),
            },
            "memoize" => {
                let limits = args[0].function(p)?.limits;
                let id = self.store.cache();
                Function::create(limits, Target::Memo(id, args[0].clone()))
            }
            "uncons" => match self.probe(&args[0], p, roots)? {
                None => Nil,
                Some((x, xs)) => Value::list([x, xs]),
            },
            "unfold" => {
                args[1].function(p)?;
                Lazy(Rc::new(Stream::Unfold(args[0].clone(), args[1].clone(), p)))
            }
            "require" => {
                let Bool(b) = args[0] else {
                    return Err(Error::new("Type", p));
                };
                let code = args[1].as_string(p)?;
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
                .find(|s| *s == &**code) else {
                    return Err(Error::new("Domain", p));
                };
                if !b {
                    return Err(Error::new(code, p));
                }
                Nil
            }
            "split" => {
                let sep = args[0].as_string(p)?;
                let s = args[1].as_string(p)?;
                if sep.is_empty() {
                    memory::need(s.count() * size_of::<Value>(), p)?;
                    Value::list((0..s.count()).map(|i| Str(s.slice(i, i + 1))))
                } else {
                    Value::list(s.split(&**sep).map(Value::string))
                }
            }
            "upper" | "lower" => Value::string(text::case(args[0].as_string(p)?, n == "upper")),
            "md5" => Value::string(format!(
                "{:x}",
                md5::compute(args[0].as_string(p)?.as_bytes())
            )),
            "regex_match" | "regex_match_all" => regex::search(
                args[0].as_string(p)?,
                args[1].as_string(p)?,
                n == "regex_match_all",
                p,
            )?,
            _ => args[0].binary(n, &args[1], p)?,
        })
    }
}
fn arguments(args: &[Arg], regs: &mut [Value]) -> Slots {
    let mut result = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            Arg::One(r) => result.push(Some(std::mem::take(&mut regs[*r]))),
            Arg::Many(r) => {
                let List(xs) = std::mem::take(&mut regs[*r]) else {
                    unreachable!()
                };
                result.extend(xs.iter().cloned().map(Some))
            }
            Arg::Hole => result.push(None),
        }
    }
    result
}
fn stored_length(v: &Value) -> Option<BigInt> {
    match v {
        List(xs) => Some(xs.len().into()),
        Set(t) | Dict(t) => Some(t.order.len().into()),
        Str(s) => Some(s.count().into()),
        Range(r) => r.len(),
        _ => None,
    }
}
