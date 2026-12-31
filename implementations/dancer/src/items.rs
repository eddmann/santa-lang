//! Interchangeable persistent List representations. Never use a tree
//! merge for concatenation. im-rc 15.1 can panic after many small merges.
use super::{
    memory,
    value::discard,
    Pos, Result,
    Value::{self, *},
};
use im_rc::{OrdMap, Vector};
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::{ops::Index, rc::Rc};

// The persistent vector switches to a full tree node after just a few
// values. Keep short lists (records, key tuples, zip rows) contiguous.
const SMALL: usize = 8;
#[derive(Clone)]
pub enum Items {
    Small(Vec<Value>),
    General(Vector<Value>),
    // A small pool gives reference-based reads without boxing every byte.
    Bytes(Vector<u8>, Rc<[Value; 256]>),
    // A single shared value and persistent overrides. Nil can be an
    // explicit override when the base is a different value.
    Filled(usize, Value, Edits),
    // Reference-based reads box only the observed pages. Slices retain a
    // view of the numeric base. Edits always override it, including nil.
    // The view of the base starts where the view of the edits does.
    Packed {
        len: usize,
        base: Rc<Pages>,
        edits: Edits,
    },
}

/// Overrides keyed by their position in the list that was first edited. A
/// slice moves its window instead of rebuilding the tree, so a queue that
/// drops one element at a time stays cheap. Prepending moves the window below
/// zero. Keys outside the window are invisible, and growing the window must
/// replace whatever they hold.
#[derive(Clone, Default)]
pub struct Edits {
    start: isize,
    map: OrdMap<isize, Value>,
}
impl Edits {
    fn key(&self, i: usize) -> isize {
        self.start + i as isize
    }
    fn get(&self, i: usize) -> Option<&Value> {
        self.map.get(&self.key(i))
    }
    fn insert(&mut self, i: usize, x: Value) {
        self.map.insert(self.key(i), x);
    }
    fn remove(&mut self, i: usize) {
        self.map.remove(&self.key(i));
    }
    fn iter(&self, len: usize) -> impl Iterator<Item = (usize, &Value)> {
        self.map
            .range(self.start..self.key(len))
            .map(|(i, x)| ((i - self.start) as usize, x))
    }
    fn is_empty(&self, len: usize) -> bool {
        self.map.is_empty() || self.iter(len).next().is_none()
    }
    /// Forget everything outside the window. Moves no key.
    fn trim(&mut self, len: usize) {
        self.map = self
            .map
            .range(self.start..self.key(len))
            .map(|(&i, x)| (i, x.clone()))
            .collect();
    }
    fn slice(&self, a: usize, len: usize) -> Self {
        let mut part = Self {
            start: self.key(a),
            map: self.map.clone(),
        };
        // A small window must not keep a large history alive. The factor
        // makes a sliding window pay for each trim with its own insertions.
        if part.is_empty(len) {
            part.map = OrdMap::new();
        } else if self.map.len() > 64 + 4 * len {
            part.trim(len);
        }
        part
    }
    /// Every stored value, visible or not. The collector may visit more.
    pub(crate) fn values(&self) -> impl Iterator<Item = &Value> {
        self.map.values()
    }
}
const WIDTH: usize = 256;
// Keep long, repeatedly edited numeric tables in independently shared blocks.
// The boxed page cache belongs to the published snapshot, never to the writer.
const BLOCK: usize = 4096;
#[derive(Clone)]
pub(crate) struct Blocks {
    len: usize,
    pages: Vec<Rc<Vec<i32>>>,
}
impl Blocks {
    #[inline]
    pub(crate) fn set(&mut self, i: usize, value: i32) {
        Rc::make_mut(&mut self.pages[i / BLOCK])[i % BLOCK] = value
    }
    #[inline]
    pub(crate) fn get(&self, i: usize) -> Option<i32> {
        self.pages.get(i / BLOCK)?.get(i % BLOCK).copied()
    }
}

pub(crate) enum Numbers {
    Flat(Vec<i32>),
    Shared(Blocks),
}
impl Numbers {
    fn len(&self) -> usize {
        match self {
            Self::Flat(v) => v.len(),
            Self::Shared(b) => b.len,
        }
    }
    #[inline]
    pub(crate) fn get(&self, i: usize) -> Option<i32> {
        match self {
            Self::Flat(v) => v.get(i).copied(),
            Self::Shared(b) => b.get(i),
        }
    }
    // The returned slice always fits inside a single block.
    fn segment(&self, start: usize, end: usize) -> &[i32] {
        match self {
            Self::Flat(v) => &v[start..end],
            Self::Shared(b) => {
                let i = start / BLOCK;
                &b.pages[i][start % BLOCK..(end - i * BLOCK).min(BLOCK)]
            }
        }
    }
    fn segments(&self, mut start: usize, end: usize) -> impl Iterator<Item = &[i32]> {
        std::iter::from_fn(move || {
            if start >= end {
                return None;
            }
            let part = self.segment(start, end);
            start += part.len();
            Some(part)
        })
    }
}

pub struct Pages {
    values: Numbers,
    cache: Vec<std::cell::OnceCell<Box<[Value]>>>,
}
impl Pages {
    fn get(&self, i: usize) -> &Value {
        let page = i / WIDTH;
        let values = self.cache[page].get_or_init(|| {
            let begin = page * WIDTH;
            self.values
                .segment(begin, self.values.len().min(begin + WIDTH))
                .iter()
                .map(|&v| {
                    if v == crate::table::EMPTY {
                        Nil
                    } else {
                        Int(v.into())
                    }
                })
                .collect()
        });
        &values[i % WIDTH]
    }
}

// Equality of dictionaries and sets ignores observable iteration order.
// Never elide such edits, even when the new value compares equal.
fn same_scalar(a: &Value, b: &Value) -> bool {
    matches!(a, Nil | Int(_) | Bool(_)) && a == b
}

fn byte(v: &Value) -> Option<u8> {
    if let Int(n) = v {
        n.to_u8()
    } else {
        None
    }
}
impl Default for Items {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}
impl FromIterator<Value> for Items {
    fn from_iter<T: IntoIterator<Item = Value>>(items: T) -> Self {
        let iter = items.into_iter();
        if iter.size_hint().1.is_some_and(|n| n <= SMALL) {
            Self::Small(iter.collect())
        } else {
            Self::General(iter.collect())
        }
    }
}
impl Items {
    pub(crate) fn packed(values: Vec<i32>) -> Self {
        Self::numeric(Numbers::Flat(values))
    }
    pub(crate) fn numeric(values: Numbers) -> Self {
        let len = values.len();
        Self::Packed {
            len,
            base: Rc::new(Pages {
                cache: vec![Default::default(); len.div_ceil(WIDTH)],
                values,
            }),
            edits: Edits::default(),
        }
    }
    // An unedited packed view can be read directly by a speculative loop.
    pub(crate) fn packed_view(&self) -> Option<(&Numbers, usize)> {
        match self {
            Self::Packed { len, base, edits } if edits.is_empty(*len) => {
                Some((&base.values, edits.start as usize))
            }
            _ => None,
        }
    }
    // One number of a packed base, without boxing the page around it. An
    // edited or missing element has to be read as a value.
    pub(crate) fn base_number(&self, i: usize) -> Option<i32> {
        match self {
            Self::Packed { len, base, edits } if i < *len && edits.get(i).is_none() => {
                base.values.get(edits.key(i) as usize)
            }
            _ => None,
        }
    }
    // A slice that doesn't own a full root must rebase before its first
    // write. Its new root can be shared by all subsequent iterations.
    pub(crate) fn fork_blocks(&self) -> Option<Blocks> {
        let (data, offset) = self.packed_view()?;
        let len = self.len();
        if let Numbers::Shared(b) = data {
            if offset == 0 && len == b.len {
                return Some(b.clone());
            }
        }
        let mut pages = Vec::with_capacity(len.div_ceil(BLOCK));
        for start in (offset..offset + len).step_by(BLOCK) {
            let end = (start + BLOCK).min(offset + len);
            let mut values = Vec::with_capacity(end - start);
            for chunk in data.segments(start, end) {
                values.extend_from_slice(chunk);
            }
            pages.push(Rc::new(values));
        }
        Some(Blocks { len, pages })
    }
    pub(crate) fn numbers(&self) -> Option<Vec<i32>> {
        let mut values = Vec::with_capacity(self.len());
        self.append_numbers(&mut values)?;
        Some(values)
    }
    // Append to a private buffer, including sparse overrides. A failed
    // conversion discards the buffer and leaves both input lists untouched.
    fn append_numbers(&self, values: &mut Vec<i32>) -> Option<()> {
        use crate::table::EMPTY;
        fn number(x: &Value) -> Option<i32> {
            match x {
                Nil => Some(EMPTY),
                Int(i) => i.to_i32().filter(|&n| n != EMPTY),
                _ => None,
            }
        }
        let start = values.len();
        let append = |x: &Value| {
            values.push(number(x)?);
            Some(())
        };
        let edits = match self {
            Self::Filled(n, base, edits) => {
                values.resize(start + n, number(base)?);
                edits
            }
            Self::Packed { len, base, edits } => {
                // Elements before or after the original base are all in edits.
                let limit = base.values.len() as isize;
                let [from, to] = [edits.start, edits.key(*len)].map(|k| k.clamp(0, limit));
                let missing = (from - edits.start).clamp(0, *len as isize);
                values.resize(start + missing as usize, EMPTY);
                for chunk in base.values.segments(from as usize, to as usize) {
                    values.extend_from_slice(chunk);
                }
                values.resize(start + len, EMPTY);
                edits
            }
            Self::Bytes(xs, _) => {
                values.extend(xs.iter().map(|&b| i32::from(b)));
                return Some(());
            }
            Self::Small(xs) => return xs.iter().try_for_each(append),
            Self::General(xs) => return xs.iter().try_for_each(append),
        };
        for (i, x) in edits.iter(self.len()) {
            values[start + i] = number(x)?;
        }
        Some(())
    }
    // No callbacks run while examining a concrete List. Mixed inputs fall
    // back to the ordinary two-pass sum, including its Decimal seed.
    pub(crate) fn integer_sum(&self) -> Option<BigInt> {
        let add = |mut acc: BigInt, x: &Value| {
            let Int(n) = x else { return None };
            acc += n;
            Some(acc)
        };
        match self {
            Self::Filled(n, Int(base), edits) => {
                let mut rest = *n;
                let mut total = BigInt::default();
                for (_, x) in edits.iter(*n) {
                    let Int(i) = x else { return None };
                    total += i;
                    rest -= 1;
                }
                Some(total + base * rest)
            }
            Self::Packed { .. } if self.packed_view().is_some() => {
                let (values, offset) = self.packed_view()?;
                let mut total = 0i128;
                for &x in values.segments(offset, offset + self.len()).flatten() {
                    if x == crate::table::EMPTY {
                        return None;
                    }
                    total += i128::from(x);
                }
                Some(total.into())
            }
            Self::Bytes(xs, _) => Some(xs.iter().map(|&n| u128::from(n)).sum::<u128>().into()),
            Self::Small(xs) => xs.iter().try_fold(BigInt::default(), add),
            Self::General(xs) => xs.iter().try_fold(BigInt::default(), add),
            _ => None,
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Self::Small(v) => v.len(),
            Self::General(v) => v.len(),
            Self::Bytes(v, _) => v.len(),
            Self::Filled(n, _, _) => *n,
            Self::Packed { len, .. } => *len,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn front(&self) -> Option<&Value> {
        self.get(0)
    }
    pub fn get(&self, i: usize) -> Option<&Value> {
        match self {
            Self::Small(xs) => xs.get(i),
            Self::General(xs) => xs.get(i),
            Self::Bytes(xs, pool) => xs.get(i).map(|&k| &pool[k as usize]),
            Self::Packed { len, base, edits } => (i < *len).then(|| {
                edits
                    .get(i)
                    .unwrap_or_else(|| base.get(edits.key(i) as usize))
            }),
            Self::Filled(n, base, edits) => (i < *n).then(|| edits.get(i).unwrap_or(base)),
        }
    }
    /// A copy of one item. Reads a packed list without boxing its pages, which
    /// a single pass over a long one would never use again.
    pub fn item(&self, i: usize) -> Option<Value> {
        if let Self::Packed { .. } = self {
            match self.base_number(i) {
                Some(crate::table::EMPTY) => return Some(Nil),
                Some(n) => return Some(Int(n.into())),
                None => (),
            }
        }
        self.get(i).cloned()
    }
    pub fn contains(&self, x: &Value) -> bool {
        let Some((numbers, start)) = self.packed_view() else {
            return self.iter().any(|y| y == x);
        };
        let wanted = match x {
            Nil => crate::table::EMPTY,
            Int(n) => match n.to_i32() {
                Some(n) if n != crate::table::EMPTY => n,
                _ => return false,
            },
            _ => return false,
        };
        numbers
            .segments(start, start + self.len())
            .any(|part| part.contains(&wanted))
    }
    pub fn iter(&self) -> impl Iterator<Item = &Value> {
        (0..self.len()).map(|i| &self[i])
    }
    fn general(&mut self) -> &mut Vector<Value> {
        if let Self::Small(xs) = self {
            *self = Self::General(std::mem::take(xs).into_iter().collect())
        } else if !matches!(self, Self::General(_)) {
            *self = Self::General(self.iter().cloned().collect())
        }
        let Self::General(xs) = self else {
            unreachable!()
        };
        xs
    }
    pub fn set(&mut self, i: usize, x: Value) {
        match self {
            Self::Small(xs) => xs[i] = x,
            Self::Bytes(xs, _) if byte(&x).is_some() => xs[i] = byte(&x).unwrap(),
            Self::Packed { edits, .. } => {
                edits.insert(i, x);
            }
            Self::Filled(_, base, edits) => {
                if same_scalar(base, &x) {
                    edits.remove(i);
                } else {
                    edits.insert(i, x);
                }
            }
            _ => self.general()[i] = x,
        }
    }
    pub fn push_back(&mut self, x: Value) {
        match self {
            Self::Small(xs) if xs.len() < SMALL => xs.push(x),
            Self::Bytes(xs, _) if byte(&x).is_some() => xs.push_back(byte(&x).unwrap()),
            Self::Packed { len, edits, .. } => {
                edits.insert(*len, x);
                *len += 1;
            }
            Self::Filled(n, base, edits) => {
                if same_scalar(base, &x) {
                    // A shortened list may still hold the old value here.
                    edits.remove(*n);
                } else {
                    edits.insert(*n, x);
                }
                *n += 1;
            }
            _ => {
                let xs = self.general();
                xs.push_back(x);
                if xs.len() == 1024 && xs.iter().all(|x| byte(x).is_some()) {
                    *self = Self::Bytes(
                        xs.iter().map(|x| byte(x).unwrap()).collect(),
                        Rc::new(std::array::from_fn(|n| Int(n.into()))),
                    );
                }
            }
        }
    }
    fn push_front(&mut self, x: Value) {
        match self {
            Self::Bytes(xs, _) if byte(&x).is_some() => xs.push_front(byte(&x).unwrap()),
            Self::Packed { len, edits, .. } => {
                edits.start -= 1;
                edits.insert(0, x);
                *len += 1;
            }
            Self::Filled(n, base, edits) => {
                edits.start -= 1;
                if same_scalar(base, &x) {
                    edits.remove(0);
                } else {
                    edits.insert(0, x);
                }
                *n += 1;
            }
            _ => self.general().push_front(x),
        }
    }
    pub fn extend_from(&mut self, other: &Self, p: Pos) -> Result<()> {
        if self.is_empty() {
            *self = other.clone();
            return Ok(());
        }
        // For a short prefix and a long tail, share the tail's storage and
        // prepend in reverse. This also keeps queue operations bounded.
        if other.len() >= 64 && self.len() <= 64 {
            let mut joined = other.clone();
            for i in (0..self.len()).rev() {
                joined.push_front(self[i].clone());
            }
            *self = joined;
            return Ok(());
        }
        // Keep bulk conversions within the numeric loop's storage budget.
        let len = self.len().saturating_add(other.len());
        if let (Self::Filled(n, x, a), Self::Filled(m, y, b)) = (&mut *self, other) {
            if len <= 1 << 26 && same_scalar(x, y) {
                // A shortened list may still hold old values past its end.
                if a.map.range(a.key(*n)..a.key(len)).next().is_some() {
                    a.trim(*n);
                }
                for (i, v) in b.iter(*m) {
                    a.insert(*n + i, v.clone());
                }
                *n += m;
                return Ok(());
            }
        }
        // Bulk growth avoids one persistent override per appended number.
        // Require proportional growth so repeated short appends stay cheap.
        if len <= 1 << 26
            && other.len() >= 1024
            && other.len() >= self.len() / 2
            && matches!(other, Self::Filled(..) | Self::Packed { .. })
        {
            memory::need(4 * len, p)?;
            let mut values = Vec::with_capacity(len);
            if self.append_numbers(&mut values).is_some()
                && other.append_numbers(&mut values).is_some()
            {
                *self = Self::packed(values);
                return Ok(());
            }
        }
        let size = match (&*self, other) {
            (Self::Bytes(..), Self::Bytes(..)) => 1,
            _ => size_of::<Value>(),
        };
        memory::need(other.len() * size, p)?;
        for x in other.iter() {
            self.push_back(x.clone());
        }
        Ok(())
    }
    pub fn slice(&self, a: usize, b: usize) -> Self {
        match self {
            Self::Small(xs) => Self::Small(xs[a..b].to_vec()),
            Self::General(xs) => Self::General(xs.skip(a).take(b - a)),
            Self::Bytes(xs, pool) => Self::Bytes(xs.skip(a).take(b - a), pool.clone()),
            Self::Packed { base, edits, .. } => Self::Packed {
                len: b - a,
                base: base.clone(),
                edits: edits.slice(a, b - a),
            },
            Self::Filled(_, base, edits) => {
                Self::Filled(b - a, base.clone(), edits.slice(a, b - a))
            }
        }
    }
    /// Whether both lists have equal items, according to the caller.
    pub(crate) fn matches<'a>(
        &'a self,
        other: &'a Self,
        mut same: impl FnMut(&'a Value, &'a Value) -> bool,
    ) -> bool {
        match (self, other) {
            (Self::Bytes(a, _), Self::Bytes(b, _)) => a == b,
            (Self::General(a), Self::General(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
            }
            // Lists with a common base can only differ in their edits.
            (Self::Filled(n, x, a), Self::Filled(m, y, b)) if same_scalar(x, y) => {
                let mut rest = b.iter(*m);
                n == m
                    && a.iter(*n)
                        .all(|(i, x)| rest.next().is_some_and(|(j, y)| i == j && same(x, y)))
                    && rest.next().is_none()
            }
            _ => {
                self.len() == other.len() && self.iter().zip(other.iter()).all(|(x, y)| same(x, y))
            }
        }
    }
    pub fn skip(&self, a: usize) -> Self {
        self.slice(a, self.len())
    }
    pub fn take(&self, b: usize) -> Self {
        self.slice(0, b.min(self.len()))
    }
}
impl Index<usize> for Items {
    type Output = Value;
    fn index(&self, i: usize) -> &Value {
        self.get(i).unwrap()
    }
}
impl Drop for Items {
    fn drop(&mut self) {
        let shallow = |x: &Value| !matches!(x, List(_) | Dict(_) | Lazy(_) | Func(_));
        let node = |xs| List(Rc::new(xs));
        match self {
            Self::Small(xs) if !xs.iter().all(shallow) => {
                discard(std::mem::take(xs), |xs| node(Self::Small(xs)))
            }
            Self::General(xs) => discard(std::mem::take(xs), |xs| node(Self::General(xs))),
            Self::Filled(_, x, edits) if !(shallow(x) && edits.map.is_empty()) => {
                discard((std::mem::take(x), std::mem::take(edits)), |(x, edits)| {
                    node(Self::Filled(0, x, edits))
                })
            }
            Self::Packed { edits, .. } if !edits.map.is_empty() => {
                discard(std::mem::take(edits), |edits| {
                    node(Self::Filled(0, Nil, edits))
                })
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every representation against a plain vector, keeping old versions alive
    // so that a shared tree or page cannot change under them.
    #[test]
    fn edits_and_slices_match_a_vector() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let value = |k: usize| match k % 12 {
            0 => Nil,
            1 => Dec(1.5),
            2 => Int((1i64 << 40).into()),
            n => Int((n / 6 * k).into()),
        };
        let numbers = |n: usize| (0..n).map(|i| Int(i.into())).collect::<Vec<_>>();
        let seeds: Vec<(Items, Vec<Value>)> = vec![
            (Items::packed((0..1500).collect()), numbers(1500)),
            (
                Items::Filled(1500, Int(0.into()), Edits::default()),
                vec![Int(0.into()); 1500],
            ),
            (
                Items::Filled(1100, Dec(2.), Edits::default()),
                vec![Dec(2.); 1100],
            ),
            (numbers(1200).into_iter().collect(), numbers(1200)),
            (Items::default(), vec![]),
        ];
        for round in 0..60 {
            let mut versions = seeds.clone();
            for _ in 0..150 {
                let pick = random(versions.len());
                let (mut items, mut model) = versions[pick].clone();
                let (n, x) = (model.len(), value(random(300)));
                match random(9) {
                    0 | 1 if n > 0 => {
                        let i = random(n);
                        items.set(i, x.clone());
                        model[i] = x;
                    }
                    2 => {
                        items.push_back(x.clone());
                        model.push(x);
                    }
                    3 => {
                        let a = random(n + 1);
                        let b = a + random(n - a + 1);
                        items = items.slice(a, b);
                        model = model[a..b].to_vec();
                    }
                    4 => {
                        let a = random(3).min(n);
                        items = items.slice(a, n);
                        model.drain(..a);
                    }
                    5 => {
                        items = items.take(n - random(3).min(n));
                        model.truncate(items.len());
                    }
                    6 => {
                        let mut front = Items::from_iter([x.clone()]);
                        front.extend_from(&items, Pos::START).unwrap();
                        items = front;
                        model.insert(0, x);
                    }
                    _ => {
                        let (other, tail) = versions[random(versions.len())].clone();
                        if n + tail.len() < 6000 {
                            items.extend_from(&other, Pos::START).unwrap();
                            model.extend(tail);
                        }
                    }
                }
                assert_eq!(items.len(), model.len());
                if versions.len() == 12 {
                    let old = random(12);
                    versions.swap_remove(old);
                }
                versions.push((items, model));
            }
            for (i, (items, model)) in versions.iter().enumerate() {
                assert!(items.iter().eq(model.iter()), "round {round}, version {i}");
                let plain: Items = model.iter().cloned().collect();
                let [items_value, plain] = [items.clone(), plain].map(|xs| List(Rc::new(xs)));
                assert!(items_value == plain && plain == items_value);
                for (other, content) in &versions {
                    let other = List(Rc::new(other.clone()));
                    assert_eq!(items_value == other, model == content);
                }
                let sum = model.iter().try_fold(BigInt::default(), |acc, x| match x {
                    Int(i) => Some(acc + i),
                    _ => None,
                });
                assert!(items.integer_sum().is_none_or(|n| Some(n) == sum));
                assert!((0..=model.len()).all(|i| items.item(i).as_ref() == model.get(i)));
                for x in [Nil, Int(700.into()), Dec(1.5), Int((1i64 << 40).into())] {
                    assert_eq!(items.contains(&x), model.contains(&x));
                }
                if let Some(cells) = items.numbers() {
                    let same = |(c, x): (&i32, &Value)| match x {
                        Nil => *c == crate::table::EMPTY,
                        x => *x == Int((*c).into()),
                    };
                    assert_eq!(cells.len(), model.len());
                    assert!(cells.iter().zip(model).all(same));
                }
            }
        }
    }

    // A queue pays for its own edits only, whatever its length or history.
    #[test]
    fn sliding_window_drops_old_edits() {
        for mut q in [
            Items::packed((0..2000).collect()),
            Items::Filled(2000, Nil, Edits::default()),
        ] {
            for i in 0..50_000 {
                q = q.skip(1);
                q.push_back(Int(i.into()));
            }
            let (Items::Packed { edits, .. } | Items::Filled(_, _, edits)) = &q else {
                panic!("a uniform queue changed representation")
            };
            assert!(edits.map.len() <= 64 + 5 * q.len());
            assert_eq!(q.get(1999), Some(&Int(49_999.into())));
        }
    }
}
