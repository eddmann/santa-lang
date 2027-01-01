//! Values can nest deeper than any native stack, for example as a linked list
//! of `[head, tail]` pairs. Displaying, comparing and releasing one uses an
//! explicit work list beyond a short depth. Hashing stops there instead.
use super::*;
use im_rc::Vector;
use std::cell::{Cell, RefCell};
use storage::Entries;
use V::*;

/// Facts about everything stored inside a container, kept as it is built.
/// Both are upper bounds because replaced items still count.
#[derive(Clone, Copy, Default)]
pub struct Reach {
    /// The newest location or memo table a contained function can name.
    pub handle: usize,
    /// Levels of Sets within Sets.
    pub sets: usize,
}
impl Reach {
    pub fn join(&mut self, v: &V) {
        let other = v.reach();
        self.handle = self.handle.max(other.handle);
        self.sets = self.sets.max(other.sets);
    }
    pub fn of<'a>(xs: impl IntoIterator<Item = &'a V>) -> Self {
        let mut out = Self::default();
        xs.into_iter().for_each(|x| out.join(x));
        out
    }
}
/// Hash lookups compare members with native recursion, so a Set cannot be a
/// key once it nests this deep. Lists have no such limit.
pub(super) const MAX_SETS: usize = 1000;

// Native recursion before switching to a work list.
const SHALLOW: usize = 32;
// The same for a member that a hash lookup compares inside another
// comparison. Nested Sets multiply it by their own depth.
const LOOKUP: usize = 2;

thread_local! {
    static RELEASING: Cell<usize> = const { Cell::new(0) };
    static DETACHED: RefCell<Vec<Detached>> = const { RefCell::new(Vec::new()) };
    static HASHING: Cell<usize> = const { Cell::new(0) };
    static COMPARING: Cell<bool> = const { Cell::new(false) };
}
/// Contents taken from a container by its destructor.
#[allow(dead_code)] // Kept only to be dropped.
pub(super) enum Detached {
    Values(Vec<V>),
    Vector(Vector<V>),
    Pages(list::Storage),
    Entries(Entries),
    Target(Target),
    Stream(V, StreamStep, Vector<V>),
}
macro_rules! detached {
    ($($kind:ident($t:ty))*)=>{$(
        impl From<$t> for Detached { fn from(x:$t)->Self{Self::$kind(x)} }
    )*};
}
detached!(Values(Vec<V>) Vector(Vector<V>) Pages(list::Storage) Entries(Entries) Target(Target));

/// Drop the contents of a container here, or leave them to the outermost
/// destructor when many containers are already being released inside another.
pub(super) fn release(contents: impl Into<Detached>) {
    let depth = RELEASING.get();
    if depth == SHALLOW {
        let contents = contents.into();
        return DETACHED.with_borrow_mut(|later| later.push(contents));
    }
    RELEASING.set(depth + 1);
    drop(contents);
    if depth == 0 {
        while let Some(contents) = DETACHED.with_borrow_mut(Vec::pop) {
            drop(contents);
        }
    }
    RELEASING.set(depth);
}

/// The items of a List node, with the facts about them.
#[derive(Clone, Default)]
pub(super) struct Held<C: Default + Into<Detached>> {
    items: C,
    reach: Reach,
}
impl<C: Default + Into<Detached>> Drop for Held<C> {
    fn drop(&mut self) {
        release(std::mem::take(&mut self.items));
    }
}
impl<C: Default + Into<Detached>> std::ops::Deref for Held<C> {
    type Target = C;
    fn deref(&self) -> &C {
        &self.items
    }
}
impl<C: Default + Into<Detached>> Held<C> {
    pub fn new(items: C) -> Self
    where
        for<'a> &'a C: IntoIterator<Item = &'a V>,
    {
        let reach = Reach::of(&items);
        Self { items, reach }
    }
    pub fn reach(&self) -> Reach {
        self.reach
    }
    /// Store a value through `write`, recording what it can reach.
    pub fn insert(&mut self, x: V, write: impl FnOnce(&mut C, V)) {
        self.reach.join(&x);
        write(&mut self.items, x)
    }
    /// Only for removing or reordering items.
    pub fn shrink(&mut self) -> &mut C {
        &mut self.items
    }
    pub fn take(mut self) -> C {
        std::mem::take(&mut self.items)
    }
}
impl Held<Vector<V>> {
    /// Advance every item in place, stopping when one has no value.
    pub fn advance<T>(&mut self, mut step: impl FnMut(&mut V) -> R<Option<T>>) -> R<Option<()>> {
        for x in self.items.iter_mut() {
            let found = step(x);
            self.reach.join(x);
            if found?.is_none() {
                return Ok(None);
            }
        }
        Ok(Some(()))
    }
}

pub(super) fn equal(a: &V, b: &V) -> bool {
    let mut later = Vec::new();
    let depth = if COMPARING.get() { SHALLOW - LOOKUP } else { 0 };
    if !same(a, b, depth, &mut later) {
        return false;
    }
    while let Some((a, b)) = later.pop() {
        if !same(&a, &b, depth, &mut later) {
            return false;
        }
    }
    true
}
// Assume pairs below the limit are equal and check them afterwards.
fn same(a: &V, b: &V, depth: usize, later: &mut Vec<(V, V)>) -> bool {
    if depth == SHALLOW && matches!(a, List(_) | Set(_) | Dict(_)) {
        later.push((a.clone(), b.clone()));
        return true;
    }
    match (a, b) {
        (Nil, Nil) | (Hole, Hole) => true,
        (Bool(a), Bool(b)) => a == b,
        (Int(a), Int(b)) => a == b,
        (Dec(a), Dec(b)) => a == b,
        (Str(a), Str(b)) => **a == **b,
        (List(a), List(b)) => a.same(b, |x, y| same(x, y, depth + 1, later)),
        (Set(a), Set(b)) | (Dict(a), Dict(b)) => {
            if Rc::ptr_eq(a, b) || a.len() != b.len() {
                return a.len() == b.len();
            }
            let outer = COMPARING.replace(true);
            let equal = a
                .iter()
                .all(|(k, v)| b.get(k).is_some_and(|w| same(v, w, depth + 1, &mut *later)));
            COMPARING.set(outer);
            equal
        }
        (Range(x, y, z), Range(a, b, c)) => x == a && y == b && z == c,
        (Fun(a), Fun(b)) => Rc::ptr_eq(a, b),
        (Lazy(a), Lazy(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

/// Run `visit` for the items of a List being hashed, or skip them below the
/// first thousand levels. Equal values still hash alike.
pub(super) fn hash_items(visit: impl FnOnce()) {
    let depth = HASHING.get();
    if depth < 1024 {
        HASHING.set(depth + 1);
        visit();
        HASHING.set(depth);
    }
}

// Deleting a key or replacing a list element can leave the upper bound
// too high. Before rejecting a key, follow only live paths that might
// still reach the limit. Lists add no Set levels and can be very deep.
fn too_many_sets(value: &V) -> bool {
    let mut work = vec![(value, MAX_SETS)];
    let mut seen = HashMap::new();
    while let Some((v, remaining)) = work.pop() {
        if v.reach().sets < remaining {
            continue;
        }
        // A persistent subtree can occur many times in a key. Revisit
        // shared nodes only when the new path allows fewer Set levels.
        let prior = seen.entry(std::ptr::from_ref(v)).or_insert(MAX_SETS + 1);
        if *prior <= remaining {
            continue;
        }
        *prior = remaining;
        match v {
            Set(xs) if remaining == 1 && !xs.is_empty() => return true,
            Set(xs) => work.extend(xs.iter().map(|(k, _)| (k, remaining - 1))),
            List(xs) => xs.visit_refs(|x| work.push((x, remaining))),
            _ => (),
        }
    }
    false
}

pub(super) fn hashable(value: &V) -> R<()> {
    let mut work = vec![value];
    let mut found = Ok(());
    while let Some(v) = work.pop() {
        match v {
            List(xs) => xs.visit_refs(|x| match x {
                Nil | Bool(_) | Int(_) | Dec(_) | Str(_) => (),
                _ => work.push(x),
            }),
            Set(xs) if xs.reach.sets < MAX_SETS || !too_many_sets(v) => (),
            Set(_) => found = fail("Resource"),
            _ => return Err(report::unhashable(first_unhashable(value))),
        }
    }
    found
}
// The check above visits items in any order. An error names the first one.
fn first_unhashable(value: &V) -> &V {
    let mut work = vec![value];
    while let Some(v) = work.pop() {
        match v {
            List(xs) => {
                let start = work.len();
                xs.visit_refs(|x| work.push(x));
                work[start..].reverse();
            }
            Nil | Bool(_) | Int(_) | Dec(_) | Str(_) | Set(_) => (),
            _ => return v,
        }
    }
    unreachable!()
}

pub(super) fn show(value: &V) -> String {
    let mut out = String::new();
    // Containers being written, with the position reached in each and the
    // value of the Dictionary entry whose key has been written.
    let mut open: Vec<(V, usize, Option<V>)> = Vec::new();
    let mut next = Some(value.clone());
    loop {
        if let Some(v) = next.take() {
            match v {
                List(_) => out.push('['),
                Set(_) => out.push_str("#["),
                Dict(_) => out.push_str("#{"),
                _ => v.show_scalar(&mut out),
            }
            if matches!(v, List(_) | Set(_) | Dict(_)) {
                open.push((v, 0, None));
            }
        }
        let Some((parent, position, value)) = open.last_mut() else {
            return out;
        };
        if value.is_some() {
            out.push_str(": ");
            next = value.take();
            continue;
        }
        let first = *position == 0;
        next = match parent {
            List(xs) => {
                *position += 1;
                xs.get(*position - 1)
            }
            Set(xs) => xs.next(position).map(|(k, _)| k.clone()),
            Dict(xs) => xs.next(position).map(|(k, v)| {
                *value = Some(v.clone());
                k.clone()
            }),
            _ => unreachable!(),
        };
        if next.is_none() {
            out.push(if matches!(parent, Dict(_)) { '}' } else { ']' });
            open.pop();
        } else if !first {
            out.push_str(", ");
        }
    }
}
