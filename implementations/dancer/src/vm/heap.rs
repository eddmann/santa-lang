//! The mutable part of an invocation. Immutable nodes are Rc-owned. Every
//! cycle includes at least one of these versioned handles. A snapshot owns a
//! separate copy of the pools, sharing immutable nodes and unchanged caches.
use super::*;
use std::{
    collections::{HashSet, VecDeque},
    hash::{BuildHasherDefault, Hasher},
    ops::{Index, IndexMut},
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Id {
    slot: usize,
    generation: u64,
}
#[derive(Clone, Copy)]
pub(super) struct MemoId(pub Id);

// A memo key is an argument tuple, never an observable Santa List.
// Avoid allocating a list or cloning BigInts for common integer keys.
// The representation is canonical for a given argument sequence.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum MemoKey {
    One(i64),
    Two(i64, i64),
    Values(Box<[Value]>),
}
impl MemoKey {
    pub(super) fn new(args: &Slots, p: Pos) -> Result<Self> {
        use num_traits::ToPrimitive;
        match args.as_slice() {
            [Some(Int(a))] => {
                if let Some(a) = a.to_i64() {
                    return Ok(Self::One(a));
                }
            }
            [Some(Int(a)), Some(Int(b))] => {
                if let (Some(a), Some(b)) = (a.to_i64(), b.to_i64()) {
                    return Ok(Self::Two(a, b));
                }
            }
            _ => (),
        }
        for arg in args.iter().flatten() {
            arg.check_hash(p)?;
        }
        Ok(Self::Values(args.iter().flatten().cloned().collect()))
    }
}
// Successful hash validation excludes all store handles.
impl Trace for MemoKey {
    fn trace(&self, _: &mut Marker) {}
}

#[derive(Clone)]
struct Slot<T> {
    generation: u64,
    payload: Option<T>,
}
#[derive(Clone, Default)]
pub(super) struct Pool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<usize>,
}
impl<T> Pool<T> {
    fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }
    fn insert(&mut self, item: T) -> Id {
        let slot = if let Some(i) = self.free.pop() {
            let entry = &mut self.slots[i];
            entry.generation = entry
                .generation
                .checked_add(1)
                .expect("slot generation overflow");
            entry.payload = Some(item);
            i
        } else {
            self.slots.push(Slot {
                generation: 1,
                payload: Some(item),
            });
            self.slots.len() - 1
        };
        Id {
            slot,
            generation: self.slots[slot].generation,
        }
    }
    fn sweep(&mut self, live: &[bool]) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if !live[i] && slot.payload.take().is_some() {
                self.free.push(i)
            }
        }
    }
}
impl<T> Index<Id> for Pool<T> {
    type Output = T;
    fn index(&self, id: Id) -> &T {
        let e = &self.slots[id.slot];
        assert_eq!(id.generation, e.generation, "stale store handle");
        e.payload.as_ref().expect("dead store handle")
    }
}
impl<T> IndexMut<Id> for Pool<T> {
    fn index_mut(&mut self, id: Id) -> &mut T {
        let e = &mut self.slots[id.slot];
        assert_eq!(id.generation, e.generation, "stale store handle");
        e.payload.as_mut().expect("dead store handle")
    }
}

// A live uninitialized declaration has payload Some(None), distinct from a
// reclaimed slot whose payload is None.
#[derive(Clone, Default)]
pub struct Store {
    pub(super) imports: Vec<Option<Value>>,
    pub(super) cells: Pool<Option<Value>>,
    pub(super) memo: Pool<Rc<HashMap<MemoKey, Value>>>,
    threshold: usize,
}
impl Store {
    pub(super) fn alloc(&mut self, v: Option<Value>) -> Id {
        self.cells.insert(v)
    }
    pub(super) fn cache(&mut self) -> MemoId {
        MemoId(self.memo.insert(Rc::default()))
    }
    pub(super) fn live(&self) -> usize {
        self.cells.len() + self.memo.len()
    }
    pub(super) fn capacity(&self) -> usize {
        self.cells.slots.len() + self.memo.slots.len()
    }
    pub(super) fn due(&self) -> bool {
        self.live() >= self.threshold.max(1024)
    }
    pub(super) fn collect(&mut self, roots: &dyn Trace) {
        let mut m = Marker {
            cells: vec![false; self.cells.slots.len()],
            memo: vec![false; self.memo.slots.len()],
            seen: HashSet::default(),
            work: Vec::new(),
            leaves: 0,
        };
        roots.trace(&mut m);
        self.imports.trace(&mut m);
        while let Some(node) = m.work.pop() {
            match node {
                Work::Cell(id) => self.cells[id].trace(&mut m),
                // Keys passed check_hash, so they cannot contain handles.
                Work::Cache(id) => {
                    for v in self.memo[id].values() {
                        v.trace(&mut m)
                    }
                }
                Work::Node(List(xs)) => match &*xs {
                    crate::items::Items::Small(items) => items.trace(&mut m),
                    crate::items::Items::General(items) => {
                        items.iter().for_each(|x| x.trace(&mut m))
                    }
                    crate::items::Items::Filled(_, base, edits) => {
                        base.trace(&mut m);
                        edits.values().for_each(|x| x.trace(&mut m))
                    }
                    crate::items::Items::Packed { edits, .. } => {
                        edits.values().for_each(|x| x.trace(&mut m))
                    }
                    crate::items::Items::Bytes(..) => {}
                },
                Work::Node(Dict(d)) => {
                    for x in d.data.values() {
                        x.trace(&mut m)
                    }
                }
                Work::Node(Lazy(s)) => match &*s {
                    Stream::Pipeline(source, op, _) => {
                        source.trace(&mut m);
                        match op {
                            Pipeline::Transform(_, f) | Pipeline::Iterate(_, f) => f.trace(&mut m),
                            Pipeline::FlatMap(f, inner) => {
                                f.trace(&mut m);
                                inner.trace(&mut m)
                            }
                            Pipeline::Zip(cols) => cols.trace(&mut m),
                            Pipeline::Limit(_) | Pipeline::Skip(_) | Pipeline::Cycle(_) => (),
                        }
                    }
                    Stream::Unfold(state, step, ..) => {
                        state.trace(&mut m);
                        step.trace(&mut m)
                    }
                    Stream::Replay(prefix, tail) => {
                        for x in prefix {
                            x.trace(&mut m)
                        }
                        tail.trace(&mut m)
                    }
                },
                Work::Node(Func(f)) => match &f.target {
                    Target::Code(_, env, _) => env.trace(&mut m),
                    Target::Memo(id, target) => {
                        id.trace(&mut m);
                        target.trace(&mut m)
                    }
                    Target::Partial(target, args) => {
                        Func(target.clone()).trace(&mut m);
                        args.trace(&mut m)
                    }
                    Target::Compose(a, b) => {
                        a.trace(&mut m);
                        b.trace(&mut m)
                    }
                    Target::Service(_) => (),
                },
                _ => unreachable!(),
            }
        }
        self.cells.sweep(&m.cells);
        self.memo.sweep(&m.memo);
        // A pass visits every reachable value, not just the slots. Wait for a
        // proportional number of allocations, or a large table would be
        // traced again and again for each thousand small closures.
        let visits = m.seen.len() / 2 + m.leaves / 64;
        self.threshold = self.live() + self.live().max(visits).max(1024);
    }
}

enum Work {
    Cell(Id),
    Cache(Id),
    Node(Value),
}
pub(crate) struct Marker {
    cells: Vec<bool>,
    memo: Vec<bool>,
    seen: HashSet<*const (), BuildHasherDefault<Address>>,
    work: Vec<Work>,
    leaves: usize,
}
/// Addresses are distinct already. Only their aligned low bits need mixing.
#[derive(Default)]
struct Address(u64);
impl Hasher for Address {
    fn write(&mut self, _: &[u8]) {
        unreachable!()
    }
    fn write_usize(&mut self, n: usize) {
        self.0 = (n as u64 >> 3).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
}
/// Borrowed root tuples link suspended interpreters and their helper locals.
/// They are traversed only during a collection. The value graph itself is
/// visited iteratively, including cyclic captures and shared subtrees.
pub(crate) trait Trace {
    fn trace(&self, m: &mut Marker);
}
impl Trace for () {
    fn trace(&self, _: &mut Marker) {}
}
impl<T: Trace + ?Sized> Trace for &T {
    fn trace(&self, m: &mut Marker) {
        (**self).trace(m)
    }
}
impl<A: Trace, B: Trace> Trace for (A, B) {
    fn trace(&self, m: &mut Marker) {
        self.0.trace(m);
        self.1.trace(m)
    }
}
impl<A: Trace, B: Trace, C: Trace> Trace for (A, B, C) {
    fn trace(&self, m: &mut Marker) {
        self.0.trace(m);
        self.1.trace(m);
        self.2.trace(m)
    }
}
impl<T: Trace> Trace for Option<T> {
    fn trace(&self, m: &mut Marker) {
        if let Some(t) = self {
            t.trace(m)
        }
    }
}
impl<T: Trace> Trace for Vec<T> {
    fn trace(&self, m: &mut Marker) {
        for x in self {
            x.trace(m)
        }
    }
}
impl<T: Trace> Trace for VecDeque<T> {
    fn trace(&self, m: &mut Marker) {
        for x in self {
            x.trace(m)
        }
    }
}
impl<K, T: Trace> Trace for HashMap<K, T> {
    fn trace(&self, m: &mut Marker) {
        for x in self.values() {
            x.trace(m)
        }
    }
}
impl Trace for Name {
    fn trace(&self, _: &mut Marker) {}
}
impl Trace for Id {
    fn trace(&self, m: &mut Marker) {
        if !std::mem::replace(&mut m.cells[self.slot], true) {
            m.work.push(Work::Cell(*self))
        }
    }
}
impl Trace for MemoId {
    fn trace(&self, m: &mut Marker) {
        if !std::mem::replace(&mut m.memo[self.0.slot], true) {
            m.work.push(Work::Cache(self.0))
        }
    }
}
impl Trace for Env {
    fn trace(&self, m: &mut Marker) {
        if let Some(captured) = &self.captured {
            captured.trace(m);
        }
        for (_, place) in self.visible.iter().chain(&self.pending) {
            match place {
                Place::Cell(id, _) => id.trace(m),
                Place::Frozen(v) => v.trace(m),
                Place::Service(_) => (),
            }
        }
    }
}
impl Trace for Value {
    fn trace(&self, m: &mut Marker) {
        let key = match self {
            Func(v) => Rc::as_ptr(v).cast(),
            Lazy(v) => Rc::as_ptr(v).cast(),
            List(v) => Rc::as_ptr(v).cast(),
            Dict(v) => Rc::as_ptr(v).cast(),
            // Set members, like dictionary keys, are recursively hashable.
            _ => {
                m.leaves += 1;
                return;
            }
        };
        if m.seen.insert(key) {
            m.work.push(Work::Node(self.clone()))
        }
    }
}
impl Trace for Activation {
    fn trace(&self, m: &mut Marker) {
        self.regs.trace(m);
        self.cells.trace(m);
        self.observations.trace(m)
    }
}
