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
enum Index {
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
}

// A singleton literal fits in the same allocation as an indexed
// collection. Short rows use a bounded scan instead of allocating a
// complete persistent index per row. Larger collections retain both a
// persistent spine and a persistent lookup index, even on a short tail.
const SHORT: usize = 6;
type Pair = (V, V);
#[derive(Clone, Default)]
enum Entries {
    #[default]
    Empty,
    One(Pair),
    Short(Vec<Pair>),
    Indexed {
        spine: im_rc::Vector<Rc<Pair>>,
        index: Index,
        // Absolute index positions before base are logically absent.
        base: usize,
    },
}
#[derive(Clone, Default)]
pub struct Ordered {
    entries: Entries,
    // Sticky on replacement, to allow conservative tracing of mixed maps.
    pub(super) may_trace: bool,
}
impl Ordered {
    pub fn len(&self) -> usize {
        match &self.entries {
            Entries::Empty => 0,
            Entries::One(_) => 1,
            Entries::Short(v) => v.len(),
            Entries::Indexed { spine, .. } => spine.len(),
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
            .chain(spine.into_iter().flatten().map(Rc::as_ref))
    }
    pub fn at(&self, i: usize) -> Option<&Pair> {
        match &self.entries {
            Entries::Empty => None,
            Entries::One(v) => (i == 0).then_some(v),
            Entries::Short(v) => v.get(i),
            Entries::Indexed { spine, .. } => spine.get(i).map(Rc::as_ref),
        }
    }
    fn position(&self, key: &V) -> Option<usize> {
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
        Some(&self.at(self.position(k)?)?.1)
    }
    pub fn put(&mut self, key: V, value: V) {
        if let Some(i) = self.position(&key) {
            self.may_trace |= value.may_trace();
            // Equal Set keys may be ordered differently. Retain the first.
            let entry = match &mut self.entries {
                Entries::Empty => unreachable!(),
                Entries::One(v) => v,
                Entries::Short(v) => &mut v[i],
                Entries::Indexed { spine, .. } => Rc::make_mut(&mut spine[i]),
            };
            entry.1 = value
        } else {
            self.append(key, value);
        }
    }
    // Caller has proved this key is absent.
    pub(super) fn append(&mut self, key: V, value: V) {
        self.may_trace |= value.may_trace();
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
                    .map(Rc::new)
                    .collect();
                let index = Self::reindex(&spine, 0, false);
                self.entries = Entries::Indexed {
                    spine,
                    index,
                    base: 0,
                }
            }
            Entries::Indexed { spine, index, base } => {
                let pos = *base + spine.len();
                if !index.insert(&key, pos) {
                    *index = Self::reindex(spine, *base, true);
                    index.insert(&key, pos);
                }
                spine.push_back(Rc::new((key, value)));
            }
        }
    }
    fn reindex(spine: &im_rc::Vector<Rc<Pair>>, base: usize, general: bool) -> Index {
        let mut index = if general {
            Index::General(Default::default())
        } else {
            Index::Empty
        };
        for (i, e) in spine.iter().enumerate() {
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
            Entries::Indexed { spine, index, base } => {
                let entry = spine.pop_front()?;
                *base += 1;
                if spine.is_empty() {
                    *self = Self::default()
                } else if *base >= 64 && *base >= spine.len() {
                    *base = 0;
                    *index = Self::reindex(spine, 0, matches!(index, Index::General(_)))
                }
                entry
            }
        };
        Some(entry)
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
impl PartialEq for Ordered {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().all(|(k, v)| other.get(k) == Some(v))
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
                    match xs {
                        Items::Small(buf) => buf.iter().for_each(|x| x.hash(state)),
                        Items::Plain(buf) => buf.iter().for_each(|x| x.hash(state)),
                        _ => xs.iter().for_each(|x| x.hash(state)),
                    }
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
