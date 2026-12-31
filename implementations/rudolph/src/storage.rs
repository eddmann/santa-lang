//! Shared grapheme views and persistent collections in insertion order.
use super::*;
use std::{
    cell::OnceCell,
    hash::{Hash, Hasher},
    ops::Deref,
};

struct Buffer {
    raw: Rc<str>,
    // ASCII grapheme boundaries coincide with byte boundaries except CRLF.
    bytes: OnceCell<bool>,
    // Byte positions at each grapheme boundary, including both ends.
    offsets: OnceCell<Vec<usize>>,
}
#[derive(Clone)]
pub struct Text {
    buffer: Rc<Buffer>,
    start: usize,
    stop: Option<usize>,
}
impl Text {
    pub fn new(raw: Rc<str>) -> Self {
        Self {
            buffer: Rc::new(Buffer {
                raw,
                bytes: OnceCell::new(),
                offsets: OnceCell::new(),
            }),
            start: 0,
            stop: None,
        }
    }
    fn byte_units(&self) -> bool {
        *self.buffer.bytes.get_or_init(|| {
            let s = &self.buffer.raw;
            s.is_ascii() && !s.as_bytes().contains(&b'\r')
        })
    }
    fn offsets(&self) -> &[usize] {
        self.buffer.offsets.get_or_init(|| {
            let mut out = vec![0];
            for unit in unicode::units(&self.buffer.raw) {
                out.push(out.last().unwrap() + unit.len());
            }
            out
        })
    }
    pub fn units(&self) -> usize {
        self.stop.unwrap_or_else(|| {
            if self.byte_units() {
                self.buffer.raw.len()
            } else {
                self.offsets().len() - 1
            }
        }) - self.start
    }
    pub fn slice(&self, range: std::ops::Range<usize>) -> V {
        V::Str(Self {
            buffer: self.buffer.clone(),
            start: self.start + range.start,
            stop: Some(self.start + range.end),
        })
    }
}
impl Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        match self.stop {
            None => &self.buffer.raw,
            Some(end) if self.byte_units() => &self.buffer.raw[self.start..end],
            Some(end) => {
                let indexes = self.offsets();
                &self.buffer.raw[indexes[self.start]..indexes[end]]
            }
        }
    }
}

// The ordered spine owns the original keys. Homogeneous indexes can
// compare native words directly, without allocating a second copy of a key.
#[derive(Clone, Default)]
pub(super) enum Index {
    #[default]
    Empty,
    Integers(im_rc::HashMap<i64, usize>),
    Points(im_rc::HashMap<[i32; 2], usize>),
    Vectors(im_rc::HashMap<[i32; 4], usize>),
    General(im_rc::HashMap<Rc<V>, usize>),
}
fn integer_key(k: &V) -> Option<i64> {
    if let V::Int(n) = k {
        n.to_i64()
    } else {
        None
    }
}
impl Index {
    fn position(&self, k: &V) -> Option<usize> {
        match self {
            Self::Empty => None,
            Self::Integers(xs) => xs.get(&integer_key(k)?),
            Self::Points(xs) => xs.get(&Items::coordinates(k)?),
            Self::Vectors(xs) => xs.get(&Items::vector_key(k)?),
            Self::General(xs) => xs.get(k),
        }
        .copied()
    }
    fn new(k: &V) -> Self {
        if integer_key(k).is_some() {
            Self::Integers(Default::default())
        } else if Items::coordinates(k).is_some() {
            Self::Points(Default::default())
        } else if Items::vector_key(k).is_some() {
            Self::Vectors(Default::default())
        } else {
            Self::General(Default::default())
        }
    }
    fn insert(&mut self, k: &V, i: usize) -> bool {
        if matches!(self, Self::Empty) {
            *self = Self::new(k)
        }
        match self {
            Self::Empty => unreachable!(),
            Self::Integers(xs) => {
                let Some(n) = integer_key(k) else {
                    return false;
                };
                xs.insert(n, i);
            }
            Self::Points(xs) => {
                let Some(p) = Items::coordinates(k) else {
                    return false;
                };
                xs.insert(p, i);
            }
            Self::Vectors(xs) => {
                let Some(p) = Items::vector_key(k) else {
                    return false;
                };
                xs.insert(p, i);
            }
            Self::General(xs) => {
                xs.insert(Rc::new(k.clone()), i);
            }
        }
        true
    }
    fn remove(&mut self, k: &V) {
        match self {
            Self::Empty => None,
            Self::Integers(xs) => integer_key(k).and_then(|n| xs.remove(&n)),
            Self::Points(xs) => Items::coordinates(k).and_then(|p| xs.remove(&p)),
            Self::Vectors(xs) => Items::vector_key(k).and_then(|p| xs.remove(&p)),
            Self::General(xs) => xs.remove(k),
        };
    }
}

// A singleton literal fits in the same allocation as an indexed
// collection. Short rows use a bounded scan instead of allocating a
// complete persistent index per row. Larger collections retain both a
// persistent spine and a persistent lookup index, even on a short tail.
const SHORT: usize = 6;
type Pair = (V, V);
type Spine = im_rc::Vector<Option<Rc<Pair>>>;
#[derive(Clone, Default)]
pub(super) enum Entries {
    #[default]
    Empty,
    One(Pair),
    Short(Vec<Pair>),
    Indexed {
        // A removed entry leaves an empty slot, except at either end.
        spine: Spine,
        gaps: usize,
        index: Index,
        // Absolute index positions before base are logically absent.
        base: usize,
    },
}
#[derive(Clone, Default)]
pub struct Ordered {
    entries: Entries,
    pub(super) reach: nested::Reach,
}
impl Drop for Ordered {
    fn drop(&mut self) {
        nested::release(std::mem::take(&mut self.entries));
    }
}
impl Ordered {
    pub fn len(&self) -> usize {
        match &self.entries {
            Entries::Empty => 0,
            Entries::One(_) => 1,
            Entries::Short(v) => v.len(),
            Entries::Indexed { spine, gaps, .. } => spine.len() - gaps,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn iter(&self) -> impl Iterator<Item = &Pair> {
        let (inline, spine): (&[Pair], _) = match &self.entries {
            Entries::Empty => (&[], None),
            Entries::One(v) => (std::slice::from_ref(v), None),
            Entries::Short(v) => (v.as_slice(), None),
            Entries::Indexed { spine, .. } => (&[], Some(spine.iter())),
        };
        inline
            .iter()
            .chain(spine.into_iter().flatten().flatten().map(Rc::as_ref))
    }
    fn slot(&self, i: usize) -> Option<Option<&Pair>> {
        match &self.entries {
            Entries::Empty => None,
            Entries::One(v) => (i == 0).then_some(Some(v)),
            Entries::Short(v) => v.get(i).map(Some),
            Entries::Indexed { spine, .. } => spine.get(i).map(Option::as_deref),
        }
    }
    /// The first entry in slot `i` or later. Moves `i` past it. A traversal
    /// that starts at zero visits every entry.
    pub fn next(&self, i: &mut usize) -> Option<&Pair> {
        loop {
            let entry = self.slot(*i)?;
            *i += 1;
            if entry.is_some() {
                return entry;
            }
        }
    }
    pub fn last(&self) -> Option<&Pair> {
        match &self.entries {
            Entries::Indexed { spine, .. } => spine.last()?.as_deref(),
            _ => self.slot(self.len().checked_sub(1)?)?,
        }
    }
    pub fn position(&self, key: &V) -> Option<usize> {
        match &self.entries {
            Entries::Empty => None,
            Entries::One(v) => (&v.0 == key).then_some(0),
            Entries::Short(v) => v.iter().position(|(k, _)| k == key),
            Entries::Indexed { index, base, .. } => index.position(key)?.checked_sub(*base),
        }
    }
    pub fn contains(&self, k: &V) -> bool {
        self.position(k).is_some()
    }
    pub fn get(&self, k: &V) -> Option<&V> {
        Some(&self.slot(self.position(k)?)??.1)
    }
    pub fn put(&mut self, key: V, value: V) {
        if let Some(i) = self.position(&key) {
            self.reach.join(&value);
            // Equal Set keys may be ordered differently. Retain the first.
            let entry = match &mut self.entries {
                Entries::Empty => unreachable!(),
                Entries::One(v) => v,
                Entries::Short(v) => &mut v[i],
                Entries::Indexed { spine, .. } => Rc::make_mut(spine[i].as_mut().unwrap()),
            };
            entry.1 = value
        } else {
            self.append(key, value);
        }
    }
    // Caller has proved this key is absent.
    pub(super) fn append(&mut self, key: V, value: V) {
        self.reach.join(&value);
        self.reach.sets = self.reach.sets.max(key.reach().sets + 1);
        match &mut self.entries {
            Entries::Empty => self.entries = Entries::One((key, value)),
            Entries::One(v) => {
                let first = std::mem::replace(v, (V::Nil, V::Nil));
                self.entries = Entries::Short(vec![first, (key, value)]);
            }
            Entries::Short(v) if v.len() < SHORT => v.push((key, value)),
            Entries::Short(v) => {
                let spine = std::mem::take(v)
                    .into_iter()
                    .chain([(key, value)])
                    .map(|entry| Some(Rc::new(entry)))
                    .collect();
                let index = Self::reindex(&spine, 0, false);
                self.entries = Entries::Indexed {
                    spine,
                    gaps: 0,
                    index,
                    base: 0,
                }
            }
            Entries::Indexed {
                spine, index, base, ..
            } => {
                let pos = *base + spine.len();
                if !index.insert(&key, pos) {
                    *index = Self::reindex(spine, *base, true);
                    index.insert(&key, pos);
                }
                spine.push_back(Some(Rc::new((key, value))));
            }
        }
    }
    fn reindex(spine: &Spine, base: usize, general: bool) -> Index {
        let mut index = if general {
            Index::General(Default::default())
        } else {
            Index::Empty
        };
        for (i, e) in spine.iter().enumerate() {
            let Some(e) = e else { continue };
            if !index.insert(&e.0, base + i) {
                return Self::reindex(spine, base, true);
            }
        }
        index
    }
    pub fn pop_front(&mut self) -> Option<Rc<Pair>> {
        let entry = match &mut self.entries {
            Entries::Empty => return None,
            Entries::One(v) => {
                let first = std::mem::replace(v, (V::Nil, V::Nil));
                *self = Self::default();
                Rc::new(first)
            }
            Entries::Short(v) => {
                let first = v.remove(0);
                if v.len() == 1 {
                    self.entries = Entries::One(v.pop().unwrap())
                }
                Rc::new(first)
            }
            Entries::Indexed { spine, base, .. } => {
                let entry = spine.pop_front()??;
                *base += 1;
                self.tidy();
                entry
            }
        };
        self.settle();
        Some(entry)
    }
    /// Remove the entry for this key, which is at position `i`.
    pub fn remove(&mut self, key: &V, i: usize) {
        match &mut self.entries {
            Entries::Empty => unreachable!(),
            Entries::One(_) => *self = Self::default(),
            Entries::Short(v) => {
                v.remove(i);
                if v.len() == 1 {
                    self.entries = Entries::One(v.pop().unwrap())
                }
            }
            Entries::Indexed {
                spine, gaps, index, ..
            } => {
                index.remove(key);
                spine.set(i, None);
                *gaps += 1;
                self.tidy();
            }
        }
        self.settle();
    }
    // The bound on nested Sets still counts the entries that have gone. Measure
    // it again before it can refuse a key that nests less.
    fn settle(&mut self) {
        if self.reach.sets >= nested::MAX_SETS / 2 {
            let depth = |(k, v): &Pair| v.reach().sets.max(k.reach().sets + 1);
            self.reach.sets = self.iter().map(depth).max().unwrap_or(0);
        }
    }
    // Keep an entry at both ends. Once most positions are gone, number the
    // remaining entries afresh.
    fn tidy(&mut self) {
        let Entries::Indexed {
            spine,
            gaps,
            index,
            base,
        } = &mut self.entries
        else {
            return;
        };
        while let Some(None) = spine.front() {
            spine.pop_front();
            *base += 1;
            *gaps -= 1;
        }
        while let Some(None) = spine.last() {
            spine.pop_back();
            *gaps -= 1;
        }
        let gone = *base + *gaps;
        if spine.is_empty() {
            *self = Self::default()
        } else if gone >= 64 && gone >= spine.len() - *gaps {
            if *gaps > 0 {
                *spine = std::mem::take(spine)
                    .into_iter()
                    .filter(Option::is_some)
                    .collect();
                *gaps = 0;
            }
            *base = 0;
            *index = Self::reindex(spine, 0, matches!(index, Index::General(_)))
        }
    }
    pub fn uncons(&self) -> Option<(Rc<Pair>, Rc<Self>)> {
        let mut next = self.clone();
        let entry = next.pop_front()?;
        Some((entry, Rc::new(next)))
    }
}
impl FromIterator<(V, V)> for Ordered {
    fn from_iter<I: IntoIterator<Item = (V, V)>>(iter: I) -> Self {
        let mut out = Self::default();
        for (k, v) in iter {
            out.put(k, v);
        }
        out
    }
}

// Only validated keys enter the index. Hashing never inspects an unhashable
// descendant. Decimal zeros and order-independent Set equality need care.
impl Eq for V {}
impl Hash for V {
    fn hash<H: Hasher>(&self, state: &mut H) {
        use V::*;
        std::mem::discriminant(self).hash(state);
        match self {
            Nil | Hole => {}
            Bool(b) => b.hash(state),
            Int(n) => n.hash(state),
            Dec(x) => if *x == 0.0 { 0u64 } else { x.to_bits() }.hash(state),
            Str(s) => (**s).hash(state),
            List(xs) => {
                xs.len().hash(state);
                if let Items::Words(words, n) = xs {
                    state.write_u8(1);
                    words[..*n].hash(state);
                } else if let Some(words) = xs.short_words() {
                    state.write_u8(1);
                    words[..xs.len()].hash(state);
                } else {
                    state.write_u8(0);
                    nested::hash_items(|| match xs {
                        Items::Small(buf) => buf.iter().for_each(|x| x.hash(state)),
                        Items::Plain(buf) => buf.iter().for_each(|x| x.hash(state)),
                        _ => xs.iter().for_each(|x| x.hash(state)),
                    })
                }
            }
            Set(xs) => {
                let mut digests: Vec<_> = xs
                    .iter()
                    .map(|(k, _)| {
                        let mut h = std::hash::DefaultHasher::new();
                        k.hash(&mut h);
                        h.finish()
                    })
                    .collect();
                digests.sort_unstable();
                digests.hash(state)
            }
            // These variants are rejected by hashable() before insertion.
            Dict(_) | Fun(_) | Range(..) | Lazy(_) => {}
        }
    }
}
