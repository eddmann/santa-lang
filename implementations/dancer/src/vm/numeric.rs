//! Speculative lowering of closed callbacks over finite ranges. We only
//! execute pure, guarded instructions and write private copies of tables.
//! A failed guard can restart the whole call without replaying effects.
use super::*;
use crate::items::{Blocks, Items, Numbers};
use num_traits::ToPrimitive;

#[derive(Clone, Copy)]
enum Word {
    Null,
    B(bool),
    N(i64),
    Get,
    At(i64),
    Assoc,
    Edit(i64, i64),
    Iterate,
    Lookup(Reg),
    Chain(Reg, i64),
    // Which binding, which committed version, length of pending edits.
    Map(usize, u64, u16),
}
use Word::*;
impl Word {
    fn number(self) -> Option<i64> {
        if let N(i) = self {
            Some(i)
        } else {
            None
        }
    }
    fn truth(self) -> Option<bool> {
        Some(match self {
            B(x) => x,
            N(i) => i != 0,
            Null => false,
            _ => return None,
        })
    }
    fn value(self) -> Option<Value> {
        Some(match self {
            Null => Nil,
            B(x) => Bool(x),
            N(i) => Int(i.into()),
            _ => return None,
        })
    }
    fn from_value(x: &Value) -> Option<Self> {
        Some(match x {
            Int(i) => N(i.to_i64()?),
            Bool(b) => B(*b),
            Nil => Null,
            Func(f) => match &f.target {
                Target::Code(proto, _, name) if proto.library => match &**name {
                    "get" => Get,
                    "assoc" => Assoc,
                    "iterate" => Iterate,
                    _ => return None,
                },
                _ => return None,
            },
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Access {
    Read,
    Write,
    Fold,
}
#[derive(Default)]
struct Work {
    list: bool,
    // Borrow packed storage until the first write. The original can also
    // be published unchanged when a mutable capture was only read.
    original: Option<Rc<Items>>,
    // A table that costs more to convert than the loop could ever save. It
    // is read in place and the loop never writes to it.
    shared: Option<Value>,
    data: Vec<i32>,
    sparse: bool,
    blocks: Option<Blocks>,
    // Large scores can be exceptional in an otherwise compact vector.
    wide: HashMap<usize, i64>,
    keys: Vec<u32>,
    version: u64,
    edits: Vec<(usize, i64)>,
    limit: usize,
}
impl Work {
    // The conversion must cost no more than the iterations it speeds up, since
    // the next call repeats it. Copying a number takes far less time than
    // unboxing one, which takes less than hashing a key.
    fn from(value: &Value, n: usize, access: Access) -> Option<Self> {
        let (len, share) = match value {
            List(xs) => {
                let flat = matches!(**xs, Items::Packed { .. } | Items::Filled(..));
                let share = match access {
                    Access::Read if xs.packed_view().is_some() => usize::MAX,
                    Access::Read if flat => 64,
                    Access::Read => 4,
                    Access::Fold if !flat => 64,
                    // The loop publishes a packed table for the next one.
                    Access::Write | Access::Fold => 1024,
                };
                (xs.len(), share)
            }
            Dict(t) => (t.len(), if access == Access::Read { 1 } else { 4 }),
            _ => return None,
        };
        if len > n.saturating_mul(share).min(1 << 26) {
            return (access == Access::Read).then(|| Self {
                shared: Some(value.clone()),
                ..Self::default()
            });
        }
        if let List(xs) = value {
            let original = xs.packed_view().map(|_| xs.clone());
            return Some(Self {
                data: if original.is_some() {
                    vec![]
                } else {
                    xs.numbers()?
                },
                original,
                sparse: xs.len() >= 1 << 16 && n <= xs.len() / 4,
                limit: xs.len(),
                list: true,
                ..Self::default()
            });
        }
        let Dict(table) = value else { return None };
        let mut t = Self {
            keys: Vec::with_capacity(table.len()),
            limit: n.saturating_add(table.len()).saturating_mul(8).min(1 << 26),
            ..Self::default()
        };
        for k in table.iter() {
            let (Int(key), Int(value)) = (k, table.get(k)?) else {
                return None;
            };
            t.insert(key.to_usize()?, value.to_i64()?)?;
        }
        Some(t)
    }
    fn finish(self) -> Value {
        if let Some(value) = self.shared {
            return value;
        }
        if let Some(xs) = self.original {
            return List(xs);
        }
        if self.list {
            let mut list = match self.blocks {
                Some(blocks) => Items::numeric(Numbers::Shared(blocks)),
                None => Items::packed(self.data),
            };
            for (k, v) in self.wide {
                list.set(k, Int(v.into()));
            }
            List(Rc::new(list))
        } else {
            Dict(Rc::new(Table::packed(self.keys, self.data)))
        }
    }
    #[inline]
    fn insert(&mut self, k: usize, value: i64) -> Option<()> {
        if k >= self.limit {
            return None;
        }
        if let Some(xs) = self.original.take() {
            if self.sparse {
                self.blocks = Some(xs.fork_blocks()?);
            } else {
                self.data = xs.numbers()?;
            }
        }
        let v = value as i32;
        let encoded = if i64::from(v) != value || v == EMPTY {
            if !self.list || self.wide.len() >= 65536 {
                return None;
            }
            self.wide.insert(k, value);
            EMPTY
        } else {
            if !self.wide.is_empty() {
                self.wide.remove(&k);
            }
            v
        };
        if let Some(blocks) = &mut self.blocks {
            blocks.set(k, encoded);
        } else {
            if k >= self.data.len() {
                let room = self.data.capacity();
                if k >= room {
                    // Keys take as much as cells at most. If both do not fit,
                    // the interpreter decides where the program has to stop.
                    memory::need(8 * (k + 1).max(2 * room), Pos::START).ok()?;
                }
                self.data.resize(k + 1, EMPTY)
            }
            if !self.list && self.data[k] == EMPTY {
                self.keys.push(k as u32);
            }
            self.data[k] = encoded;
        }
        Some(())
    }
    #[inline]
    fn read(work: &[Self], map: Word, key: Word) -> Option<Word> {
        let Map(idx, version, 0) = map else {
            return None;
        };
        let w = &work[idx];
        if version != w.version {
            return None;
        }
        w.current(key)
    }
    fn boxed(source: &Value, key: i64) -> Option<Word> {
        let owned;
        let value = match source {
            List(xs) => {
                let i = usize::try_from(key).ok()?;
                match xs.base_number(i) {
                    Some(EMPTY) => None,
                    Some(n) => return Some(N(n.into())),
                    None => xs.get(i),
                }
            }
            Dict(t) => {
                owned = t.get(&Int(key.into()));
                owned.as_ref()
            }
            _ => None,
        };
        match value {
            None => Some(Null),
            Some(x @ (Int(_) | Nil)) => Word::from_value(x),
            Some(_) => None,
        }
    }
    #[inline]
    fn current(&self, key: Word) -> Option<Word> {
        if let Some(source) = &self.shared {
            return Self::boxed(source, key.number()?);
        }
        let k = usize::try_from(key.number()?).ok()?;
        let value = if let Some(xs) = &self.original {
            let (data, offset) = xs.packed_view()?;
            if k >= self.limit {
                return Some(Null);
            }
            data.get(offset + k)
        } else if let Some(blocks) = &self.blocks {
            blocks.get(k)
        } else {
            self.data.get(k).copied()
        };
        Some(match value {
            Some(v) if v != EMPTY => N(i64::from(v)),
            _ if !self.wide.is_empty() => self.wide.get(&k).copied().map_or(Null, N),
            _ => Null,
        })
    }
    fn edit(work: &mut [Self], map: Word, k: i64, v: i64) -> Option<Word> {
        let Map(idx, version, n) = map else {
            return None;
        };
        let w = &mut work[idx];
        if version != w.version || n as usize != w.edits.len() {
            return None;
        }
        w.edits.push((k.try_into().ok()?, v));
        Some(Map(idx, version, n.checked_add(1)?))
    }
    fn commit(work: &mut [Self], prev: Word, updated: Word) -> Option<Word> {
        let (Map(dst, ver, 0), Map(idx, version, n)) = (prev, updated) else {
            return None;
        };
        let w = &mut work[idx];
        if dst != idx || ver != version || version != w.version || n as usize != w.edits.len() {
            return None;
        }
        for i in 0..w.edits.len() {
            let (k, v) = w.edits[i];
            w.insert(k, v)?;
        }
        w.edits.clear();
        w.version += 1;
        Some(Map(idx, w.version, 0))
    }
}
#[derive(Clone, Copy)]
enum Binary {
    Plus,
    Minus,
    Times,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
impl Binary {
    fn parse(op: &str) -> Option<Self> {
        Some(match op {
            "+" => Binary::Plus,
            "-" => Binary::Minus,
            "*" => Binary::Times,
            "/" => Binary::Div,
            "%" => Binary::Mod,
            "<" => Binary::Lt,
            "<=" => Binary::Le,
            ">" => Binary::Gt,
            ">=" => Binary::Ge,
            "==" => Binary::Eq,
            "!=" => Binary::Ne,
            _ => return None,
        })
    }
    #[inline]
    fn run(self, a: Word, b: Word) -> Option<Word> {
        use Binary::*;
        if matches!(self, Eq | Ne) {
            let eq = match (a, b) {
                (N(x), N(y)) => x == y,
                (B(x), B(y)) => x == y,
                (Null, Null) => true,
                (N(_) | B(_) | Null, N(_) | B(_) | Null) => false,
                _ => return None,
            };
            return Some(B(eq == matches!(self, Eq)));
        }
        let (a, b) = (a.number()?, b.number()?);
        Some(match self {
            Plus => N(a.checked_add(b)?),
            Minus => N(a.checked_sub(b)?),
            Times => N(a.checked_mul(b)?),
            Div | Mod => {
                let rem = a.checked_rem(b)?;
                let adjust = rem != 0 && (rem < 0) != (b < 0);
                if matches!(self, Div) {
                    N(a / b - i64::from(adjust))
                } else if adjust {
                    N(rem + b)
                } else {
                    N(rem)
                }
            }
            Lt => B(a < b),
            Le => B(a <= b),
            Gt => B(a > b),
            Ge => B(a >= b),
            Eq | Ne => unreachable!(),
        })
    }
}
#[derive(Clone, Copy)]
enum Step {
    Skip,
    Set(Reg, Word),
    Move(Reg, Reg),
    Compare(Reg, Reg),
    Binary(Reg, Binary, Reg, Reg),
    Branch(Reg, bool, Pc),
    Jump(Pc),
    Present(Reg, Pc),
    Read(Reg, Reg, Reg),
    Commit(Reg, Reg),
    // Fused, saturated assoc immediately assigned back to its own cell.
    Store(Reg, Reg, Reg, Reg, Reg, Reg),
    ReadCurrent(Reg, usize, Reg),
    PutCurrent(Reg, Reg, usize, Reg, Reg),
    Coalesce(Reg, Reg, Reg),
    Call(Reg, Reg, [Reg; 3], usize),
    End(Reg),
}
struct Plan {
    code: Vec<Step>,
    regs: Vec<Word>,
    publish: Vec<(Id, Reg)>,
    arg: Reg,
    work: Vec<Work>,
    fold: Option<Reg>,
}

// Only a one-argument index lookup with no transfers or other instructions
// may stand in for the callback passed to iterate.
fn lookup_table(proto: &Proto) -> Option<&Name> {
    let [syntax::Pattern(_, syntax::P::Name(param))] = proto.params.as_slice() else {
        return None;
    };
    let [(_, Op::Read(x, xs)), (_, Op::Read(i, key)), (_, Op::Index(dst, a, b)), (_, Op::Return(ret))] =
        proto.code.as_slice()
    else {
        return None;
    };
    (proto.rest.is_none() && param != xs && param == key && x == a && i == b && dst == ret)
        .then_some(xs)
}
impl Plan {
    fn lower(vm: &Vm, proto: &Proto, env: &Env, initial: Option<&Value>, n: usize) -> Option<Self> {
        if proto.library
            || proto.params.len() != 1 + usize::from(initial.is_some())
            || proto.rest.is_some()
            || proto.code.len() > 2048
        {
            return None;
        }
        let mut regs = vec![Null; proto.regs];
        let mut names = HashMap::new();
        let mut publish = Vec::new();
        let mut tables = Vec::new();
        let mut lower_value = |value: &'_ Value, id: Reg| -> Option<Word> {
            if matches!(value, List(_) | Dict(_)) {
                let idx = tables.len();
                tables.push((value.clone(), id));
                Some(Map(idx, 0, 0))
            } else {
                Word::from_value(value)
            }
        };
        let mut arg = 0;
        let mut fold = None;
        for (i, pat) in proto.params.iter().enumerate() {
            let id = regs.len();
            match &pat.1 {
                syntax::P::Name(name) => {
                    names.insert(name.clone(), (id, false));
                }
                syntax::P::Wild => (),
                _ => return None,
            }
            if i == 0 && initial.is_some() {
                fold = Some(id);
                regs.push(lower_value(initial?, id)?);
            } else {
                arg = id;
                regs.push(Null)
            }
        }
        // The compiler's conservative capture set can include an outer
        // binding hidden by a local declaration. Lower a capture only if
        // an instruction resolves to it, sharing one register across scopes.
        let mut captures = HashMap::new();
        let mut resolve =
            |name: &Name, locals: &HashMap<Name, (Reg, bool)>, regs: &mut Vec<Word>| {
                if let Some(&binding) = locals.get(name).or_else(|| captures.get(name)) {
                    return Some(binding);
                }
                let id = regs.len();
                let (value, mutable) = match env.lookup(name)? {
                    Place::Cell(cell, m) => {
                        if *m {
                            publish.push((*cell, id));
                        }
                        (vm.store.cells[*cell].as_ref()?, *m)
                    }
                    Place::Frozen(v) | Place::Service(v) => (v, false),
                };
                let word = lower_value(value, id)?;
                if mutable && matches!(word, Get | Assoc | Iterate) {
                    return None;
                }
                regs.push(word);
                captures.insert(name.clone(), (id, mutable));
                Some((id, mutable))
            };
        // A skipped declaration does not shadow an earlier binding. Refuse
        // static binding addresses if control can jump over the declaration
        // in the same lexical scope (for example false && (let x=...)).
        let mut conditional_until = 0;
        let mut scopes = Vec::new();
        let mut writes = HashMap::new();
        let mut code = Vec::new();
        for (_, op) in &proto.code {
            if let Op::Branch(_, _, to) | Op::Jump(to) | Op::Present(_, to) = op {
                conditional_until = conditional_until.max(*to);
            }
            let step = match op {
                Op::Enter => {
                    scopes.push((names.clone(), conditional_until));
                    conditional_until = 0;
                    Step::Skip
                }
                Op::Leave => {
                    (names, conditional_until) = scopes.pop()?;
                    Step::Skip
                }
                Op::Clear(_) => Step::Skip,
                Op::Closure(d, index, None, _) => {
                    let (id, _) = resolve(lookup_table(&proto.nested[*index])?, &names, &mut regs)?;
                    if !matches!(regs[id], Map(..)) || fold == Some(id) {
                        return None;
                    }
                    Step::Set(*d, Lookup(id))
                }
                Op::Const(d, v) => Step::Set(*d, Word::from_value(v)?),
                Op::Copy(d, s) => Step::Move(*d, *s),
                Op::Read(d, name) => Step::Move(*d, resolve(name, &names, &mut regs)?.0),
                Op::Bind(p, s, m) if !scopes.is_empty() && conditional_until <= code.len() => {
                    let syntax::P::Name(name) = &p.1 else {
                        return None;
                    };
                    let id = regs.len();
                    regs.push(Null);
                    names.insert(name.clone(), (id, *m));
                    Step::Move(id, *s)
                }
                Op::CheckWrite(d, name) => {
                    let (id, true) = resolve(name, &names, &mut regs)? else {
                        return None;
                    };
                    writes.insert(*d, id);
                    Step::Skip
                }
                Op::Store(d, s) => {
                    let &id = writes.get(d)?;
                    if matches!(regs[id], Map(..)) {
                        Step::Commit(id, *s)
                    } else {
                        Step::Move(id, *s)
                    }
                }
                Op::Truth(d, s) => Step::Compare(*d, *s),
                Op::Binary(d, op, a, b) => Step::Binary(*d, Binary::parse(op)?, *a, *b),
                Op::Index(d, v, k) => Step::Read(*d, *v, *k),
                Op::Branch(r, t, pc) => Step::Branch(*r, *t, *pc),
                Op::Jump(pc) => Step::Jump(*pc),
                Op::Present(r, pc) => Step::Present(*r, *pc),
                Op::Call(_, f, args) | Op::Tail(f, args) => {
                    if args.len() > 3 {
                        return None;
                    }
                    let mut input = [0; 3];
                    for (i, a) in args.iter().enumerate() {
                        let Arg::One(r) = a else { return None };
                        input[i] = *r;
                    }
                    Step::Call(
                        if let Op::Call(d, ..) = op {
                            *d
                        } else {
                            usize::MAX
                        },
                        *f,
                        input,
                        args.len(),
                    )
                }
                Op::Return(s) => Step::End(*s),
                _ => return None,
            };
            code.push(step)
        }
        let mut work = Vec::new();
        for (value, id) in tables {
            let access = if fold == Some(id) {
                Access::Fold
            } else if writes.values().any(|w| *w == id) {
                Access::Write
            } else {
                Access::Read
            };
            work.push(Work::from(&value, n, access)?);
        }
        let mut plan = Self {
            code,
            regs,
            publish,
            arg,
            work,
            fold,
        };
        plan.compact();
        Some(plan)
    }
    fn execute(mut self, vm: &mut Vm, start: i64, step: i64, n: usize) -> Option<Value> {
        let r = &mut self.regs;
        for i in 0..n {
            r[self.arg] = N(start.checked_add(i as i64 * step)?);
            let mut pc = 0;
            let result = loop {
                let op = &self.code[pc];
                pc += 1;
                match *op {
                    Step::Set(d, v) => r[d] = v,
                    Step::Move(d, s) => r[d] = r[s],
                    Step::Compare(d, s) => r[d] = B(r[s].truth()?),
                    Step::Binary(d, op, a, b) => r[d] = op.run(r[a], r[b])?,
                    Step::Jump(t) => pc = t,
                    Step::Branch(s, v, t) => {
                        if r[s].truth()? == v {
                            pc = t
                        }
                    }
                    Step::Present(s, t) => {
                        if !matches!(r[s], Null) {
                            pc = t
                        }
                    }
                    Step::Read(d, v, k) => r[d] = Work::read(&self.work, r[v], r[k])?,
                    Step::Commit(dst, s) => {
                        r[dst] = Work::commit(&mut self.work, r[dst], r[s])?;
                        r[s] = r[dst]
                    }
                    Step::Coalesce(d, a, b) => {
                        r[d] = if matches!(r[a], Null) { r[b] } else { r[a] }
                    }
                    Step::ReadCurrent(d, i, key) => r[d] = self.work[i].current(r[key])?,
                    Step::PutCurrent(dst, d, i, key, val) => {
                        let w = &mut self.work[i];
                        if !w.edits.is_empty() {
                            return None;
                        }
                        w.insert(r[key].number()?.try_into().ok()?, r[val].number()?)?;
                        w.version += 1;
                        r[d] = Map(i, w.version, 0);
                        r[dst] = r[d];
                    }
                    Step::Store(dst, d, f, key, val, src) => {
                        let (Assoc, Map(i, ver, 0), Map(j, prev, 0)) = (r[f], r[src], r[dst])
                        else {
                            return None;
                        };
                        let w = &mut self.work[i];
                        if i != j || ver != prev || ver != w.version || !w.edits.is_empty() {
                            return None;
                        }
                        w.insert(r[key].number()?.try_into().ok()?, r[val].number()?)?;
                        w.version += 1;
                        r[d] = Map(i, w.version, 0);
                        r[dst] = r[d]
                    }
                    Step::Call(d, f, [a, b, c], len) => {
                        let v = match (r[f], len) {
                            (Get, 2) => Work::read(&self.work, r[b], r[a])?,
                            (Get, 1) => At(r[a].number()?),
                            (Iterate, 2) => {
                                let Lookup(id) = r[a] else { return None };
                                Chain(id, r[b].number()?)
                            }
                            (At(k), 1) => {
                                let Chain(id, seed) = r[a] else { return None };
                                if !(0..=4096).contains(&k) {
                                    return None;
                                }
                                let mut x = N(seed);
                                for _ in 0..k {
                                    x = Work::read(&self.work, r[id], x)?;
                                }
                                x
                            }
                            (Assoc, 2) => Edit(r[a].number()?, r[b].number()?),
                            (Assoc, 3) => {
                                Work::edit(&mut self.work, r[c], r[a].number()?, r[b].number()?)?
                            }
                            (Edit(k, v), 1) => Work::edit(&mut self.work, r[a], k, v)?,
                            _ => return None,
                        };
                        if d == usize::MAX {
                            break v;
                        }
                        r[d] = v
                    }
                    Step::End(s) => break r[s],
                    Step::Skip => (),
                }
            };
            if let Some(dst) = self.fold {
                r[dst] = if matches!(r[dst], Map(..)) {
                    Work::commit(&mut self.work, r[dst], result)?
                } else {
                    if !matches!(result, Null | N(_) | B(_)) {
                        return None;
                    }
                    result
                }
            }
            if self.work.iter().any(|w| !w.edits.is_empty()) {
                return None;
            }
        }
        // Validate every outgoing binding before publishing the first one.
        let mut work: Vec<_> = self.work.into_iter().map(Some).collect();
        let mut materialize = |word: Word| match word {
            Map(i, ver, 0) => {
                let w = work[i].take()?;
                // The ordinary interpreter stops at the limit before it has
                // boxed all the keys of a dictionary.
                let keys = memory::need(w.keys.len() * size_of::<Value>(), Pos::START);
                if w.version != ver || keys.is_err() {
                    return None;
                }
                Some(w.finish())
            }
            _ => word.value(),
        };
        let mut result = Vec::new();
        for (id, s) in self.publish {
            result.push((id, materialize(r[s])?))
        }
        let output = if let Some(s) = self.fold {
            materialize(r[s])?
        } else {
            Nil
        };
        for (id, v) in result {
            vm.store.cells[id] = Some(v)
        }
        Some(output)
    }
}
impl Vm<'_> {
    pub(super) fn numeric_range(
        &mut self,
        src: &Value,
        f: &Value,
        initial: Option<&Value>,
    ) -> Option<Value> {
        if self.stress {
            return None;
        }
        let Range(range) = src else { return None };
        let n = range.len()?.to_usize()?;
        if !(64..=100_000_000).contains(&n) {
            return None;
        }
        let start = range.start.to_i64()?;
        let step = if range.end.as_ref()? < &range.start {
            -1
        } else {
            1
        };
        let Func(f) = f else { return None };
        let Target::Code(proto, env, _) = &f.target else {
            return None;
        };
        if proto.cache.waits(n) {
            return None;
        }
        let result = Plan::lower(self, proto, env, initial, n)
            .and_then(|plan| plan.execute(self, start, step, n));
        proto.cache.learn(n, result.is_some());
        result
    }
}

// A source register can become an alias of a previous load only if no
// write to the source can reach its last use. All bytecode jumps point
// forward. A fold parameter and loop index change only between iterations.
impl Step {
    fn operands(&mut self, mut visit: impl FnMut(&mut Reg)) {
        match self {
            Step::Skip | Step::Jump(_) | Step::Set(..) => (),
            Step::Move(_, s)
            | Step::Compare(_, s)
            | Step::Branch(s, ..)
            | Step::Present(s, _)
            | Step::End(s)
            | Step::Commit(_, s) => visit(s),
            Step::Binary(_, _, a, b) | Step::Read(_, a, b) => {
                visit(a);
                visit(b)
            }
            Step::Call(_, f, args, n) => {
                visit(f);
                for a in &mut args[..*n] {
                    visit(a)
                }
            }
            Step::Store(..) | Step::ReadCurrent(..) | Step::PutCurrent(..) | Step::Coalesce(..) => {
                unreachable!()
            }
        }
    }
    fn jump(&mut self) -> Option<&mut Pc> {
        match self {
            Step::Jump(t) | Step::Present(_, t) | Step::Branch(_, _, t) => Some(t),
            _ => None,
        }
    }
}
impl Plan {
    fn compact(&mut self) {
        let count = self.regs.len();
        let mut writes = vec![Vec::new(); count];
        let mut last = vec![0; count];
        let mut target = vec![false; self.code.len() + 1];
        for (pc, op) in self.code.iter_mut().enumerate() {
            op.operands(|s| last[*s] = pc);
            if let Some(t) = op.jump() {
                target[*t] = true
            }
            match *op {
                Step::Commit(dst, s) => {
                    writes[dst].push(pc);
                    writes[s].push(pc)
                }
                Step::Call(usize::MAX, ..)
                | Step::Skip
                | Step::Jump(_)
                | Step::Branch(..)
                | Step::Present(..)
                | Step::End(_) => (),
                Step::Move(d, _)
                | Step::Set(d, _)
                | Step::Read(d, ..)
                | Step::Compare(d, _)
                | Step::Binary(d, ..)
                | Step::Call(d, ..) => writes[d].push(pc),
                Step::Store(..)
                | Step::ReadCurrent(..)
                | Step::PutCurrent(..)
                | Step::Coalesce(..) => unreachable!(),
            }
        }
        let mut alias: Vec<_> = (0..count).collect();
        for (pc, op) in self.code.iter_mut().enumerate() {
            op.operands(|s| *s = alias[*s]);
            match *op {
                Step::Set(d, v) if writes[d].len() == 1 => {
                    self.regs[d] = v;
                    *op = Step::Skip
                }
                Step::Move(d, s)
                    if writes[d].len() == 1
                        && !writes[s].iter().any(|&w| pc < w && w <= last[d]) =>
                {
                    // Aliases cannot escape the end of an iteration.
                    if self.publish.iter().all(|&(_, r)| r != d)
                        && self.fold != Some(d)
                        && self.arg != d
                    {
                        alias[d] = s;
                        *op = Step::Skip;
                    }
                }
                _ => (),
            }
        }
        let mut positions = vec![0; self.code.len() + 1];
        let mut len = 0;
        for pc in 0..self.code.len() {
            positions[pc] = len;
            let mut op = self.code[pc];
            if matches!(op, Step::Skip) {
                continue;
            }
            // A rooted table binding always denotes its latest version.
            // A copied table can be a snapshot and must retain its guard.
            if let Step::Read(d, slot, k) = op {
                if let Map(i, ..) = self.regs[slot] {
                    op = Step::ReadCurrent(d, i, k);
                }
            }
            if let [Step::Move(d, a), Step::Present(s, end), Step::Move(y, b), ..] = self.code[pc..]
            {
                if d == y && a == s && end == pc + 3 && !target[pc + 1] && !target[pc + 2] && b != d
                {
                    op = Step::Coalesce(d, a, b);
                    self.code[pc + 1] = Step::Skip;
                    self.code[pc + 2] = Step::Skip;
                }
            }
            if let Step::Call(d, f, [k, v, x], 3) = op {
                if let Some(&Step::Commit(dst, s)) = self.code.get(pc + 1) {
                    if d == s && !target[pc + 1] {
                        op = match (self.regs[f], self.regs[x]) {
                            (Assoc, Map(i, ..)) if x == dst => Step::PutCurrent(dst, d, i, k, v),
                            _ => Step::Store(dst, d, f, k, v, x),
                        };
                        self.code[pc + 1] = Step::Skip;
                    }
                }
            }
            self.code[len] = op;
            len += 1;
        }
        positions[self.code.len()] = len;
        self.code.truncate(len);
        for op in &mut self.code {
            if let Some(t) = op.jump() {
                *t = positions[*t]
            }
        }
    }
}

// Shared by closures compiled from one prototype. Only the instruction
// shape is cached. Captured cells, argument tags and arithmetic bounds
// must be checked afresh on every call (including after a Runner fork).
#[derive(Default)]
pub(crate) struct Quickening {
    calls: std::cell::Cell<u8>,
    plan: std::cell::OnceCell<Option<Callback>>,
    // Failed attempts at a range loop, the longest range among them and the
    // calls to let pass before the next attempt. A guard can fail late, after
    // converting tables, and the following calls are likely to fail as well.
    misses: Cell<u32>,
    longest: Cell<usize>,
    pause: Cell<u32>,
}
enum Callback {
    Indexed(Name),
    Scalar {
        code: Vec<ScalarOp>,
        lists: Vec<usize>,
    },
}
const SCALAR_REGISTERS: usize = 64;
#[derive(Clone, Copy)]
enum Source {
    Arg(usize),
    Item(usize, usize),
    Local(Reg),
}
enum ScalarOp {
    Load(Reg, Source),
    Index(Reg, Reg, Reg),
    Truth(Reg, Reg),
    Branch(Reg, bool, Pc),
    Jump(Pc),
    Skip,
    Fallback,
    Capture(Reg, Name),
    Constant(Reg, Word),
    Binary(Reg, Binary, Reg, Reg),
    Negate(Reg, Reg),
    Not(Reg, Reg),
    Return(Reg),
}

// References into a concrete list, argument or capture are valid for
// this effect-free call only. The cached instructions never contain one.
#[derive(Clone, Copy)]
enum Operand<'a> {
    Borrowed(&'a Value),
    Scalar(Word),
}
impl<'a> Operand<'a> {
    fn word(self) -> Option<Word> {
        match self {
            Self::Scalar(w) => Some(w),
            Self::Borrowed(v) => Word::from_value(v),
        }
    }
    fn item(self, index: usize) -> Option<Self> {
        let Self::Borrowed(List(xs)) = self else {
            return None;
        };
        Some(xs.get(index).map_or(Self::Scalar(Null), Self::Borrowed))
    }
}

impl Quickening {
    fn waits(&self, n: usize) -> bool {
        let left = self.pause.get();
        if left == 0 || n > self.longest.get() {
            return false;
        }
        self.pause.set(left - 1);
        true
    }
    fn learn(&self, n: usize, success: bool) {
        if success {
            self.misses.set(0);
            self.longest.set(0);
        } else {
            let misses = self.misses.get().min(6);
            self.misses.set(misses + 1);
            self.longest.set(self.longest.get().max(n));
            self.pause.set((1 << misses) - 1);
        }
    }
    #[inline]
    pub(super) fn invoke(
        &self,
        proto: &Proto,
        env: &Env,
        store: &Store,
        args: &Slots,
    ) -> Option<Value> {
        if self.calls.get() < 8 {
            self.calls.set(self.calls.get() + 1);
            return None;
        }
        self.plan
            .get_or_init(|| Callback::lower(proto))
            .as_ref()?
            .run(env, store, args)
    }
}
impl Callback {
    fn lower(proto: &Proto) -> Option<Self> {
        use syntax::P;
        if proto.rest.is_some() || proto.regs > SCALAR_REGISTERS || proto.code.len() > 128 {
            return None;
        }
        if let Some(name) = lookup_table(proto) {
            return Some(Self::Indexed(name.clone()));
        }
        let mut names = HashMap::new();
        let mut lists = Vec::new();
        for (i, pat) in proto.params.iter().enumerate() {
            match &pat.1 {
                P::Name(n) => {
                    names.insert(n, Source::Arg(i));
                }
                P::List(parts, None) => {
                    lists.push(i);
                    for (j, part) in parts.iter().enumerate() {
                        match &part.1 {
                            P::Name(n) => {
                                names.insert(n, Source::Item(i, j));
                            }
                            P::Wild => (),
                            _ => return None,
                        }
                    }
                }
                P::Wild => (),
                _ => return None,
            }
        }
        // Keep the original instruction addresses. A conditional can
        // bypass unsupported code, but reaching it restarts the ordinary
        // interpreter. Avoid caching plans with no path to a pure return.
        let mut reachable = vec![false; proto.code.len() + 1];
        reachable[0] = true;
        let mut returns = false;
        let mut code = Vec::with_capacity(proto.code.len());
        let mut scopes = Vec::new();
        let mut next = proto.regs;
        let mut straight = true;
        for (pc, (_, op)) in proto.code.iter().enumerate() {
            let instruction = match op {
                Op::Read(d, n) => match names.get(n) {
                    Some(&src) => ScalarOp::Load(*d, src),
                    None => ScalarOp::Capture(*d, n.clone()),
                },
                Op::Enter => {
                    scopes.push(names.clone());
                    ScalarOp::Skip
                }
                Op::Leave => {
                    names = scopes.pop()?;
                    ScalarOp::Skip
                }
                // A skipped declaration cannot be assigned a static address.
                Op::Bind(syntax::Pattern(_, P::Name(n)), s, false)
                    if straight && next < SCALAR_REGISTERS =>
                {
                    let dst = next;
                    next += 1;
                    names.insert(n, Source::Local(dst));
                    ScalarOp::Load(dst, Source::Local(*s))
                }
                Op::Clear(d) => ScalarOp::Constant(*d, Null),
                Op::Const(d, v) => ScalarOp::Constant(*d, Word::from_value(v)?),
                Op::Binary(d, op, a, b) => ScalarOp::Binary(*d, Binary::parse(op)?, *a, *b),
                Op::Unary(d, op, a) if &**op == "-" => ScalarOp::Negate(*d, *a),
                Op::Unary(d, op, a) if &**op == "!" => ScalarOp::Not(*d, *a),
                Op::Truth(d, s) => ScalarOp::Truth(*d, *s),
                Op::Index(d, a, b) => ScalarOp::Index(*d, *a, *b),
                Op::Branch(s, test, t) => {
                    straight = false;
                    reachable[*t] |= reachable[pc];
                    ScalarOp::Branch(*s, *test, *t)
                }
                Op::Jump(t) => {
                    straight = false;
                    reachable[*t] |= reachable[pc];
                    ScalarOp::Jump(*t)
                }
                Op::Return(s) => {
                    returns |= reachable[pc];
                    ScalarOp::Return(*s)
                }
                _ => ScalarOp::Fallback,
            };
            if !matches!(
                instruction,
                ScalarOp::Jump(_) | ScalarOp::Return(_) | ScalarOp::Fallback
            ) {
                reachable[pc + 1] |= reachable[pc];
            }
            code.push(instruction);
        }
        returns.then_some(Self::Scalar { code, lists })
    }
    #[inline(never)]
    fn run(&self, env: &Env, store: &Store, args: &Slots) -> Option<Value> {
        let capture = |n: &Name| match env.lookup(n)? {
            Place::Frozen(v) | Place::Service(v) => Some(v),
            Place::Cell(id, _) => store.cells[*id].as_ref(),
        };
        let Self::Scalar { code, lists } = self else {
            let Self::Indexed(name) = self else {
                unreachable!()
            };
            let key = args[0].as_ref()?;
            let Int(index) = key else { return None };
            return match capture(name)? {
                List(xs) => Some(xs.get(index.to_usize()?).cloned().unwrap_or(Nil)),
                Dict(t) => Some(t.get(key).unwrap_or(Nil)),
                _ => None,
            };
        };
        use Operand::{Borrowed, Scalar};
        // Even an unused list parameter could have pulled a lazy source.
        if lists.iter().any(|&i| !matches!(args[i], Some(List(_)))) {
            return None;
        }
        let mut r = [Scalar(Null); SCALAR_REGISTERS];
        let mut pc = 0;
        loop {
            let op = &code[pc];
            pc += 1;
            match *op {
                ScalarOp::Load(d, source) => {
                    r[d] = match source {
                        Source::Arg(i) => Borrowed(args[i].as_ref()?),
                        Source::Item(i, j) => Borrowed(args[i].as_ref()?).item(j)?,
                        Source::Local(s) => r[s],
                    }
                }
                ScalarOp::Capture(d, ref name) => r[d] = Borrowed(capture(name)?),
                ScalarOp::Constant(d, v) => r[d] = Scalar(v),
                ScalarOp::Binary(d, op, a, b) => r[d] = Scalar(op.run(r[a].word()?, r[b].word()?)?),
                ScalarOp::Index(d, a, b) => {
                    r[d] = r[a].item(r[b].word()?.number()?.try_into().ok()?)?
                }
                ScalarOp::Negate(d, s) => r[d] = Scalar(N(r[s].word()?.number()?.checked_neg()?)),
                ScalarOp::Not(d, s) => r[d] = Scalar(B(!r[s].word()?.truth()?)),
                ScalarOp::Truth(d, s) => r[d] = Scalar(B(r[s].word()?.truth()?)),
                ScalarOp::Jump(t) => pc = t,
                ScalarOp::Branch(s, test, t) => {
                    if r[s].word()?.truth()? == test {
                        pc = t;
                    }
                }
                ScalarOp::Return(s) => return r[s].word()?.value(),
                ScalarOp::Skip => (),
                ScalarOp::Fallback => return None,
            }
        }
    }
}
