//! Scope-based tracing for the two mutable edges in a Santa value graph.
//!
//! Collect only handles born inside the current application, after its
//! native activation has unwound. A suspended caller (including Rust locals,
//! builders, probes, and snapshot stores) predates every such handle. Since
//! all other values are persistent, the only paths back into the region are
//! its result and writes to older locations or memo tables. Record those
//! writes even in children which allocate nothing. A surviving handle is
//! promoted into the enclosing region, which may collect it in turn.
//!
//! Every container records the newest handle it can name. A trace skips any
//! value whose handles all predate the region, so its cost follows what the
//! region created and not the size of the program's state.
//!
//! Tail transfers discard the entire old activation. At this extra safe
//! point the next target, arguments and pending memo completions are roots.
//! Numeric handles are never reused, even when restoring Runner snapshots.
use super::*;
use std::{collections::HashSet, hash::BuildHasherDefault};

#[derive(Default)]
pub(super) struct Region {
    floor: usize,
    start: usize,
    // Two mutable loop variables fit without allocating a journal.
    inline: [Option<usize>; 2],
    written: HashSet<usize, BuildHasherDefault<HandleHash>>,
    budget: usize,
}

#[derive(Default)]
pub(super) struct Collector {
    current: Region,
    initialized: Vec<usize>,
    force: bool,
    report: bool,
    peak: usize,
    reclaimed: usize,
}
impl Collector {
    pub fn new() -> Self {
        Self {
            force: std::env::var_os("SANTA_RUDOLPH_GC_STRESS").is_some(),
            report: std::env::var_os("SANTA_RUDOLPH_GC_STATS").is_some(),
            ..Self::default()
        }
    }
    pub fn report(&self, store: &Store) {
        if self.report {
            eprintln!(
                "live_cells={} live_memos={} peak_handles={} reclaimed={}",
                store.cells.len(),
                store.memo.len(),
                self.peak,
                self.reclaimed
            );
        }
    }
    pub fn enter(&mut self, floor: usize) -> Region {
        let next = Region {
            floor,
            start: self.initialized.len(),
            budget: if self.force { 1 } else { 256 },
            ..Region::default()
        };
        std::mem::replace(&mut self.current, next)
    }
    pub fn register(&mut self, id: usize, store: &Store) {
        self.initialized.push(id);
        self.peak = self.peak.max(store.cells.len() + store.memo.len());
    }
    pub fn write(&mut self, id: usize) {
        let r = &mut self.current;
        if id > r.floor || r.inline.contains(&Some(id)) {
            return;
        }
        if let Some(slot) = r.inline.iter_mut().find(|v| v.is_none()) {
            *slot = Some(id);
        } else {
            r.written.insert(id);
        }
    }
    pub fn due(&self) -> bool {
        self.initialized.len() - self.current.start >= self.current.budget
    }
    pub fn exit(&mut self, parent: Region, store: &mut Store, result: &R<V>, env: Option<&Env>) {
        if self.initialized.len() > self.current.start {
            let mut trace = Trace::new(store, self.current.floor);
            if let Ok(v) | Err(Flow::Return(v, _) | Flow::Break(v, _)) = result {
                trace.push(v);
            }
            if let Some(e) = env {
                trace.env(e);
            }
            let live = self.roots(trace);
            self.sweep(store, live);
        }
        let finished = std::mem::replace(&mut self.current, parent);
        // Most regions write to nothing older. The set takes only the rest.
        if finished.inline[0].is_some() {
            for id in finished.inline.into_iter().flatten() {
                self.write(id);
            }
            if !finished.written.is_empty() {
                for id in finished.written {
                    self.write(id);
                }
            }
        }
        // The outermost region spans one Runner suite. The live store itself
        // survives, but its journal is irrelevant to subsequent suites.
        if self.current.budget == 0 {
            self.initialized.clear();
        }
    }
    pub fn tail(&mut self, store: &mut Store, fun: &V, args: &[V], pending: &[(usize, V)]) {
        let mut trace = Trace::new(store, self.current.floor);
        trace.push(fun);
        for v in args {
            trace.push(v);
        }
        for (id, _) in pending {
            trace.handle(*id);
        }
        let live = self.roots(trace);
        self.sweep(store, live);
        if !self.force {
            self.current.budget = 256 + 2 * (self.initialized.len() - self.current.start);
        }
    }
    fn roots(&self, mut trace: Trace<'_>) -> HashSet<usize> {
        for id in self
            .current
            .inline
            .iter()
            .flatten()
            .chain(&self.current.written)
        {
            trace.contents(*id);
        }
        trace.finish()
    }
    fn sweep(&mut self, store: &mut Store, live: HashSet<usize>) {
        let mut keep = self.current.start;
        for i in keep..self.initialized.len() {
            let id = self.initialized[i];
            if live.contains(&id) {
                self.initialized[keep] = id;
                keep += 1;
            } else {
                self.reclaimed += 1;
                if store.cells.remove(&id).is_none() {
                    store.memo.remove(&id);
                }
            }
        }
        self.initialized.truncate(keep);
    }
}

struct Trace<'a> {
    store: &'a Store,
    floor: usize,
    live: HashSet<usize>,
    seen: HashSet<*const ()>,
    lists: HashSet<*const V>,
    work: Vec<&'a V>,
}
impl<'a> Trace<'a> {
    fn new(store: &'a Store, floor: usize) -> Self {
        Self {
            store,
            floor,
            live: HashSet::new(),
            seen: HashSet::new(),
            lists: HashSet::new(),
            work: Vec::new(),
        }
    }
    fn push(&mut self, v: &'a V) {
        // Values are persistent, so one that names no handle from this region
        // cannot lead to any. Large older data costs a single comparison.
        if v.reach().handle > self.floor {
            self.work.push(v);
        }
    }
    fn env(&mut self, env: &'a Env) {
        if !self.seen.insert(Rc::as_ptr(env).cast()) {
            return;
        }
        for slot in env.values() {
            self.slot(slot);
        }
    }
    fn slot(&mut self, slot: &'a Slot) {
        match slot {
            Slot::Cell(id, _) => self.handle(*id),
            Slot::Value(v) | Slot::Service(v) => self.push(v),
        }
    }
    fn handle(&mut self, id: usize) {
        if id > self.floor && self.live.insert(id) {
            self.contents(id);
        }
    }
    fn contents(&mut self, id: usize) {
        if let Some(v) = self.store.cells.get(&id) {
            self.push(v);
        }
        if let Some(table) = self.store.memo.get(&id) {
            for v in table.values() {
                self.push(v);
            }
        }
    }
    fn finish(mut self) -> HashSet<usize> {
        while let Some(v) = self.work.pop() {
            match v {
                V::List(items) => {
                    // Shared vector leaves contain the same V addresses.
                    if self.lists.insert(std::ptr::from_ref(v)) {
                        items.visit_refs(|x| self.push(x));
                    }
                }
                V::Dict(d) if self.seen.insert(Rc::as_ptr(d).cast()) => {
                    for (_, x) in d.iter() {
                        self.push(x);
                    }
                }
                V::Lazy(s) if self.seen.insert(Rc::as_ptr(s).cast()) => {
                    self.push(&s.seed);
                    for x in &s.prefix {
                        self.push(x);
                    }
                    match &s.step {
                        StreamStep::User(f) | StreamStep::Map(_, f) | StreamStep::Iterate(f, _) => {
                            self.push(f)
                        }
                        StreamStep::Flatten(f, x) => {
                            self.push(f);
                            self.push(x);
                        }
                        StreamStep::Cycle(_)
                        | StreamStep::View
                        | StreamStep::Skip(_)
                        | StreamStep::Limit(_)
                        | StreamStep::Zip => {}
                    }
                }
                V::Fun(f) if self.seen.insert(Rc::as_ptr(f).cast()) => match &f.target {
                    Target::Closure {
                        env,
                        forward,
                        slots,
                        module,
                        id,
                        ..
                    } => {
                        if module.data.functions[*id].indexed {
                            for slot in slots.iter().flat_map(|s| s.iter()).flatten() {
                                self.slot(slot)
                            }
                        } else {
                            self.env(env);
                            self.env(forward);
                        }
                    }
                    Target::Partial(f, slots) => {
                        self.push(f);
                        for x in slots {
                            self.push(x);
                        }
                    }
                    Target::Compose(a, b) => {
                        self.push(a);
                        self.push(b);
                    }
                    Target::Memo(id, f) => {
                        self.handle(*id);
                        self.push(f);
                    }
                    Target::Builtin(_) => {}
                },
                _ => {}
            }
        }
        self.live
    }
}
