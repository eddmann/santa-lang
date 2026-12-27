//! Interchangeable persistent List representations. Never use a tree
//! merge for concatenation. im-rc 15.1 can panic after many small merges.
use super::Value::{self, *};
use im_rc::{OrdMap, Vector};
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::{
    hash::{Hash, Hasher},
    ops::Index,
    rc::Rc,
};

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
    Filled(usize, Value, OrdMap<usize, Value>),
    // Reference-based reads box only the observed pages. Slices retain a
    // view of the numeric base. Edits always override it, including nil.
    Packed {
        len: usize,
        offset: usize,
        base: Rc<Pages>,
        edits: OrdMap<usize, Value>,
    },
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
                    if v == crate::value::EMPTY {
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
            offset: 0,
            base: Rc::new(Pages {
                cache: vec![Default::default(); len.div_ceil(WIDTH)],
                values,
            }),
            edits: OrdMap::new(),
        }
    }
    // An unedited packed view can be read directly by a speculative loop.
    pub(crate) fn packed_view(&self) -> Option<(&Numbers, usize)> {
        match self {
            Self::Packed {
                len,
                offset,
                base,
                edits,
            } if edits.is_empty() && *offset + len <= base.values.len() => {
                Some((&base.values, *offset))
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
        use crate::value::EMPTY;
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
            Self::Packed {
                len,
                offset,
                base,
                edits,
            } => {
                // Appended elements beyond the original base are all in edits.
                let count = (*len).min(base.values.len().saturating_sub(*offset));
                for chunk in base.values.segments(*offset, *offset + count) {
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
        for (&i, x) in edits {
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
                let mut total = base * (*n - edits.len());
                for x in edits.values() {
                    let Int(i) = x else { return None };
                    total += i;
                }
                Some(total)
            }
            Self::Packed {
                len,
                offset,
                base,
                edits,
            } if edits.is_empty() => {
                let mut total = 0i128;
                for &x in base.values.segments(*offset, offset + len).flatten() {
                    if x == crate::value::EMPTY {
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
            Self::Packed {
                len,
                offset,
                base,
                edits,
            } => (i < *len).then(|| edits.get(&i).unwrap_or_else(|| base.get(i + offset))),
            Self::Filled(n, base, edits) => (i < *n).then(|| edits.get(&i).unwrap_or(base)),
        }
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
                    edits.remove(&i);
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
                if !same_scalar(base, &x) {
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
    pub fn extend_from(&mut self, other: &Self) {
        if self.is_empty() {
            *self = other.clone();
            return;
        }
        // For a short prefix and a long tail, share the tail's tree and
        // prepend in reverse. This also keeps queue operations bounded.
        if let Self::General(tail) = other {
            if tail.len() >= 64 && self.len() <= 64 {
                let mut joined = tail.clone();
                for i in (0..self.len()).rev() {
                    joined.push_front(self[i].clone());
                }
                *self = Self::General(joined);
                return;
            }
        }
        // Keep bulk conversions within the numeric loop's storage budget.
        let len = self.len().saturating_add(other.len());
        if let (Self::Filled(n, x, a), Self::Filled(m, y, b)) = (&mut *self, other) {
            if len <= 1 << 26 && same_scalar(x, y) {
                for (&i, v) in b {
                    a.insert(*n + i, v.clone());
                }
                *n += m;
                return;
            }
        }
        // Bulk growth avoids one persistent override per appended number.
        // Require proportional growth so repeated short appends stay cheap.
        if len <= 1 << 26
            && other.len() >= 1024
            && other.len() >= self.len() / 2
            && matches!(other, Self::Filled(..) | Self::Packed { .. })
        {
            let mut values = Vec::with_capacity(len);
            if self.append_numbers(&mut values).is_some()
                && other.append_numbers(&mut values).is_some()
            {
                *self = Self::packed(values);
                return;
            }
        }
        for x in other.iter() {
            self.push_back(x.clone());
        }
    }
    pub fn slice(&self, a: usize, b: usize) -> Self {
        match self {
            Self::Small(xs) => Self::Small(xs[a..b].to_vec()),
            Self::General(xs) => Self::General(xs.skip(a).take(b - a)),
            Self::Bytes(xs, pool) => Self::Bytes(xs.skip(a).take(b - a), pool.clone()),
            Self::Packed {
                offset,
                base,
                edits,
                ..
            } => Self::Packed {
                len: b - a,
                offset: offset + a,
                base: base.clone(),
                edits: edits.range(a..b).map(|(k, v)| (k - a, v.clone())).collect(),
            },
            Self::Filled(_, base, edits) => Self::Filled(
                b - a,
                base.clone(),
                edits.range(a..b).map(|(k, v)| (k - a, v.clone())).collect(),
            ),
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
impl PartialEq for Items {
    fn eq(&self, b: &Self) -> bool {
        match (self, b) {
            (Self::Small(a), Self::Small(b)) => a == b,
            (Self::General(a), Self::General(b)) => a == b,
            (Self::Bytes(a, _), Self::Bytes(b, _)) => a == b,
            (Self::Filled(n, x, a), Self::Filled(m, y, b)) if same_scalar(x, y) => n == m && a == b,
            _ => self.len() == b.len() && self.iter().eq(b.iter()),
        }
    }
}
impl Eq for Items {}
impl Hash for Items {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.len().hash(h);
        self.iter().for_each(|v| v.hash(h))
    }
}
