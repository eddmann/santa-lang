//! Large integer and nil lists use copy-on-write pages. Pages widen
//! independently on the first other value. Both storage forms implement
//! exactly the same Santa List, including arbitrary-precision integers.
use super::*;
use im_rc::Vector;
use nested::{Held, Reach};
use std::ops::Range;

const WIDTH: usize = 128;
// Fill the space already needed by Vector<V> without growing a Santa
// value. Small integer rows can be copied, edited and hashed inline.
const SHORT: usize = 12;
const NIL: i32 = i32::MIN;
fn encode(x: &V) -> Option<i32> {
    match x {
        V::Nil => Some(NIL),
        V::Int(n) => n.to_i32().filter(|i| *i != NIL),
        _ => None,
    }
}
fn decode(i: i32) -> V {
    if i == NIL {
        V::Nil
    } else {
        int(i)
    }
}

#[derive(Clone)]
pub(super) enum Page {
    Integers([i32; WIDTH]),
    Pairs(Box<[[i32; 2]; WIDTH]>),
    // Identical values share a page until the first edit. This includes
    // non-numeric values and closures, which retain their capture identity.
    Repeated(V),
    Values(Vec<V>),
}

impl Page {
    fn fresh(first: &V) -> Self {
        if Items::coordinates(first).is_some() {
            Self::Pairs(Box::new([[0; 2]; WIDTH]))
        } else {
            Self::Integers([NIL; WIDTH])
        }
    }
    fn get(&self, i: usize) -> V {
        match self {
            Self::Integers(xs) => decode(xs[i]),
            Self::Pairs(xs) => V::List(Items::pair(xs[i])),
            Self::Repeated(x) => x.clone(),
            Self::Values(xs) => xs[i].clone(),
        }
    }
    fn write(&mut self, i: usize, x: V) {
        if let Self::Integers(xs) = self {
            if let Some(v) = encode(&x) {
                xs[i] = v;
                return;
            }
            *self = Self::Values(xs.iter().copied().map(decode).collect());
        }
        if let Self::Pairs(xs) = self {
            if let Some(pair) = Items::coordinates(&x) {
                xs[i] = pair;
                return;
            }
            *self = Self::Values(xs.iter().map(|&p| V::List(Items::pair(p))).collect());
        }
        if let Self::Repeated(value) = self {
            *self = Self::Values(vec![value.clone(); WIDTH]);
        }
        if let Self::Values(xs) = self {
            xs[i] = x;
        }
    }
}

// Repeated writes through a unique owner can amortize flattening an
// integer vector. Keep sparse and shared vectors paged. If a flat version
// escapes, materialize its persistent spine at most once; all of its
// descendants share those pages. Never copy the full array per edit.
type Spine = Vector<Rc<Page>>;
pub(super) enum Storage {
    Paged(Spine, usize),
    Dense(Vec<i32>, std::cell::OnceCell<Spine>),
}
impl Default for Storage {
    fn default() -> Self {
        Self::Paged(Spine::new(), 0)
    }
}
impl Storage {
    fn spine(&self) -> &Spine {
        match self {
            Self::Paged(xs, _) => xs,
            Self::Dense(words, cache) => cache.get_or_init(|| {
                words
                    .chunks(WIDTH)
                    .map(|chunk| {
                        let mut page = [NIL; WIDTH];
                        page[..chunk.len()].copy_from_slice(chunk);
                        Rc::new(Page::Integers(page))
                    })
                    .collect()
            }),
        }
    }
    fn edit(&mut self) -> &mut Spine {
        if let Self::Dense(..) = self {
            *self = Self::Paged(self.spine().clone(), 0);
        }
        let Self::Paged(xs, _) = self else {
            unreachable!()
        };
        xs
    }
    fn get(&self, at: usize) -> V {
        match self {
            Self::Paged(xs, _) => xs[at / WIDTH].get(at % WIDTH),
            Self::Dense(words, _) => decode(words[at]),
        }
    }
    // Expose at most the current page. Different slices of equal Lists
    // need not start on the same page boundary.
    fn words(&self, at: usize) -> Option<&[i32]> {
        match self {
            Self::Paged(xs, _) => match &*xs[at / WIDTH] {
                Page::Integers(page) => Some(&page[at % WIDTH..]),
                _ => None,
            },
            Self::Dense(words, _) => Some(&words[at..]),
        }
    }
    fn word(&self, at: usize) -> Option<i32> {
        match self {
            Self::Paged(xs, _) => {
                let Page::Integers(page) = &*xs[at / WIDTH] else {
                    return None;
                };
                Some(page[at % WIDTH])
            }
            Self::Dense(words, _) => Some(words[at]),
        }
    }
    fn promote(&mut self, len: usize) {
        let Self::Paged(_, count) = self else { return };
        if *count == usize::MAX {
            return;
        }
        *count += 1;
        if len < 4096 || *count < len / 16 {
            return;
        }
        *count = 0;
        self.flatten(len);
    }
    fn flatten(&mut self, len: usize) {
        let Self::Paged(xs, count) = self else { return };
        // A pair or widened page cannot narrow again. Avoid scanning the
        // same long integer prefix on every declined bulk invocation.
        if *count == usize::MAX || !xs.iter().all(|p| matches!(**p, Page::Integers(_))) {
            *count = usize::MAX;
            return;
        }
        let mut words = Vec::with_capacity(xs.len() * WIDTH);
        for page in xs.iter() {
            let Page::Integers(block) = &**page else {
                unreachable!()
            };
            words.extend_from_slice(block)
        }
        words.truncate(len);
        *self = Self::Dense(words, Default::default())
    }
}
impl Clone for Storage {
    fn clone(&self) -> Self {
        Self::Paged(self.spine().clone(), 0)
    }
}
#[derive(Clone)]
pub(super) struct Pages {
    data: Storage,
    start: usize,
    len: usize,
    // Conservative: only writes of non-packed values can add references.
    mixed: bool,
    reach: Reach,
}
impl Drop for Pages {
    fn drop(&mut self) {
        // Other pages hold plain words.
        if self.mixed {
            nested::release(std::mem::take(&mut self.data));
        }
    }
}
impl Pages {
    fn uniform(value: V, len: usize) -> Self {
        let reach = Reach::of([&value]);
        let page = Rc::new(if let Some(word) = encode(&value) {
            Page::Integers([word; WIDTH])
        } else if let Some(pair) = Items::coordinates(&value) {
            Page::Pairs(Box::new([pair; WIDTH]))
        } else {
            Page::Repeated(value)
        });
        let mixed = matches!(*page, Page::Repeated(_));
        Self {
            data: Storage::Paged(std::iter::repeat_n(page, len.div_ceil(WIDTH)).collect(), 0),
            start: 0,
            len,
            mixed,
            reach,
        }
    }
    // A read-only scan can borrow a dense slice even with other owners or
    // an existing cached spine. No entry in the slice can change on this path.
    pub fn scan_words(&self) -> Option<&[i32]> {
        match &self.data {
            Storage::Dense(words, _) => Some(&words[self.start..self.start + self.len]),
            _ => None,
        }
    }
    // A balanced concatenation can afford one linear copy. Copy only the
    // visible spans, preserving raw nil sentinels and never boxing the words.
    fn join_words(&self, rhs: &Self) -> Option<Self> {
        let len = self.len.checked_add(rhs.len)?;
        if self.mixed
            || rhs.mixed
            || rhs.len < WIDTH
            || rhs.len < self.len / 2
            || len > 1 << 26
            || (len > 1 << 17 && !matches!(self.data, Storage::Dense(..)))
        {
            return None;
        }
        let mut joined = Vec::with_capacity(len);
        for src in [self, rhs] {
            let mut i = 0;
            while i < src.len {
                let words = src.data.words(src.start + i)?;
                let n = words.len().min(src.len - i);
                joined.extend_from_slice(&words[..n]);
                i += n;
            }
        }
        Some(Self {
            data: Storage::Dense(joined, Default::default()),
            start: 0,
            len,
            mixed: false,
            reach: Reach::default(),
        })
    }
    // Grant an exclusive, contiguous edit window only when the traversal
    // can amortize flattening. A live snapshot or a cached spine must keep
    // its old words. Let the staged writer split shared pages first.
    pub fn edit_words(pages: &mut Rc<Self>, visits: usize) -> Option<&mut [i32]> {
        let p = Rc::get_mut(pages)?;
        if p.mixed || p.len == 0 {
            return None;
        }
        if matches!(p.data, Storage::Paged(..)) {
            if p.start != 0 || visits < p.len.div_ceil(4) {
                return None;
            }
            p.data.flatten(p.len);
        }
        match &mut p.data {
            Storage::Dense(words, cache) if cache.get().is_none() => {
                Some(&mut words[p.start..p.start + p.len])
            }
            _ => None,
        }
    }
    // NIL is a storage sentinel, never a representable packed integer.
    pub fn store(pages: &mut Rc<Self>, i: usize, value: Option<i64>) -> bool {
        let word = match value {
            None => NIL,
            Some(n) if n > i32::MIN as i64 && n <= i32::MAX as i64 => n as i32,
            _ => return false,
        };
        if i >= pages.len {
            return false;
        }
        let at = pages.start + i;
        if let Some(p) = Rc::get_mut(pages) {
            if let Storage::Dense(words, cache) = &mut p.data {
                if cache.get().is_none() {
                    words[at] = word;
                    return true;
                }
            }
        }
        let p = Rc::make_mut(pages);
        let page = Rc::make_mut(&mut p.data.edit()[at / WIDTH]);
        let Page::Integers(words) = page else {
            return false;
        };
        words[at % WIDTH] = word;
        if p.start == 0 && !p.mixed {
            p.data.promote(p.len)
        }
        true
    }
    fn same(&self, other: &Self, mut same: impl FnMut(&V, &V) -> bool) -> bool {
        if self.len != other.len {
            return false;
        }
        let mut i = 0;
        while i < self.len {
            let a = self.start + i;
            let b = other.start + i;
            let n = if let (Some(xs), Some(ys)) = (self.data.words(a), other.data.words(b)) {
                let n = (self.len - i).min(xs.len()).min(ys.len());
                if xs[..n] != ys[..n] {
                    return false;
                }
                n
            } else {
                // Pair, repeated and widened pages retain value equality.
                let n = (self.len - i).min(WIDTH - a % WIDTH).min(WIDTH - b % WIDTH);
                if !(0..n).all(|j| same(&self.data.get(a + j), &other.data.get(b + j))) {
                    return false;
                }
                n
            };
            i += n;
        }
        true
    }
    fn set(&mut self, i: usize, x: V) {
        let at = i + self.start;
        self.reach.join(&x);
        let page = Rc::make_mut(&mut self.data.edit()[at / WIDTH]);
        page.write(at % WIDTH, x);
        self.mixed |= matches!(page, Page::Values(_));
    }
}

#[derive(Clone)]
pub(super) enum Items {
    Words([i32; SHORT], usize),
    Small(Rc<Held<Vec<V>>>),
    Plain(Rc<Held<Vector<V>>>),
    Packed(Rc<Pages>),
}
impl FromIterator<V> for Items {
    fn from_iter<I: IntoIterator<Item = V>>(xs: I) -> Self {
        let mut out = Self::empty();
        for x in xs {
            out.push_back(x);
        }
        out
    }
}
impl Items {
    /// Compare element by element with a caller-supplied equality.
    pub fn same(&self, b: &Self, mut same: impl FnMut(&V, &V) -> bool) -> bool {
        if self.len() != b.len() {
            return false;
        }
        match (self, b) {
            (Self::Words(a, n), Self::Words(b, _)) => a[..*n] == b[..*n],
            (Self::Small(a), Self::Small(b)) => {
                Rc::ptr_eq(a, b) || a.iter().zip(b.iter()).all(|(x, y)| same(x, y))
            }
            (Self::Plain(a), Self::Plain(b)) => {
                Rc::ptr_eq(a, b) || a.iter().zip(b.iter()).all(|(x, y)| same(x, y))
            }
            (Self::Packed(a), Self::Packed(b)) => Rc::ptr_eq(a, b) || a.same(b, same),
            _ => self.iter().zip(b.iter()).all(|(x, y)| same(&x, &y)),
        }
    }
    pub fn plain(items: Vector<V>) -> Self {
        Self::Plain(Rc::new(Held::new(items)))
    }
    pub fn reach(&self) -> Reach {
        match self {
            Self::Words(..) => Reach::default(),
            Self::Small(xs) => xs.reach(),
            Self::Plain(xs) => xs.reach(),
            Self::Packed(p) => p.reach,
        }
    }
    pub fn pair([x, y]: [i32; 2]) -> Self {
        let mut words = [NIL; SHORT];
        words[..2].copy_from_slice(&[x, y]);
        Self::Words(words, 2)
    }
    // Inline words and the same values reached via widening, slicing or
    // ordinary list construction must always share one hash representation.
    pub fn short_words(&self) -> Option<[i32; SHORT]> {
        let n = self.len();
        if n > SHORT {
            return None;
        }
        let mut words = [NIL; SHORT];
        if let Self::Words(xs, _) = self {
            words[..n].copy_from_slice(&xs[..n]);
        } else {
            for (i, slot) in words.iter_mut().take(n).enumerate() {
                *slot = match self {
                    Self::Small(xs) => encode(&xs[i])?,
                    Self::Plain(xs) => encode(&xs[i])?,
                    _ => encode(&self.get(i)?)?,
                };
            }
        }
        Some(words)
    }
    // Use an otherwise unrepresentable final lane to distinguish a triple.
    pub fn vector_key(value: &V) -> Option<[i32; 4]> {
        let V::List(xs) = value else { return None };
        if !matches!(xs.len(), 3 | 4) {
            return None;
        }
        let words = xs.short_words()?;
        if words[..xs.len()].contains(&NIL) {
            return None;
        }
        Some([words[0], words[1], words[2], words[3]])
    }
    pub fn coordinates(value: &V) -> Option<[i32; 2]> {
        let V::List(xs) = value else { return None };
        if xs.len() != 2 {
            return None;
        }
        let read = |i| match xs.load(i) {
            Some(word) => word,
            None => encode(&xs.get(i)?).filter(|&v| v != NIL),
        };
        Some([read(0)?, read(1)?])
    }
    pub fn empty() -> Self {
        Self::Words([NIL; SHORT], 0)
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Words(_, n) => *n,
            Self::Small(xs) => xs.len(),
            Self::Plain(xs) => xs.len(),
            Self::Packed(p) => p.len,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    // Outer None requests the general path. Inner None represents Santa nil.
    pub fn load(&self, i: usize) -> Option<Option<i32>> {
        if i >= self.len() {
            return Some(None);
        }
        let n = match self {
            Self::Words(xs, _) => xs[i],
            Self::Packed(p) => {
                let at = p.start + i;
                p.data.word(at)?
            }
            _ => return None,
        };
        Some((n != NIL).then_some(n))
    }
    pub fn get(&self, i: usize) -> Option<V> {
        match self {
            Self::Words(buf, n) if i < *n => Some(decode(buf[i])),
            Self::Small(xs) => xs.get(i).cloned(),
            Self::Plain(xs) => xs.get(i).cloned(),
            Self::Packed(p) if i < p.len => {
                let at = p.start + i;
                Some(p.data.get(at))
            }
            _ => None,
        }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = V> + '_ {
        let (plain, packed) = match self {
            Self::Plain(xs) => (Some(xs.iter()), 0),
            _ => (None, self.len()),
        };
        plain
            .into_iter()
            .flatten()
            .cloned()
            .chain((0..packed).map(|i| self.get(i).unwrap()))
    }
    pub fn into_args(self) -> Vec<V> {
        match self {
            Self::Small(xs) => Rc::unwrap_or_clone(xs).take(),
            Self::Words(..) => self.iter().collect(),
            Self::Plain(xs) => Rc::unwrap_or_clone(xs).take().into_iter().collect(),
            Self::Packed(_) => self.iter().collect(),
        }
    }
    pub fn packed_only(&self) -> bool {
        matches!(self, Self::Words(..)) || matches!(self, Self::Packed(p) if !p.mixed)
    }
    pub fn contains(&self, x: &V) -> bool {
        match self {
            Self::Words(buf, n) => encode(x).is_some_and(|word| buf[..*n].contains(&word)),
            Self::Small(xs) => xs.contains(x),
            Self::Plain(xs) => xs.contains(x),
            _ => self.iter().any(|item| &item == x),
        }
    }
    pub fn visit_refs<'a>(&'a self, mut visit: impl FnMut(&'a V)) {
        match self {
            Self::Small(xs) => xs.iter().for_each(visit),
            Self::Plain(xs) => xs.iter().for_each(visit),
            Self::Packed(p) if p.mixed => {
                let mut prior = None;
                for (index, page) in p.data.spine().iter().enumerate() {
                    if let Page::Repeated(value) = page.as_ref() {
                        if prior != Some(Rc::as_ptr(page)) {
                            visit(value);
                            prior = Some(Rc::as_ptr(page));
                        }
                    } else if let Page::Values(xs) = page.as_ref() {
                        let offset = index * WIDTH;
                        let lo = p.start.saturating_sub(offset);
                        let hi = (p.start + p.len - offset).min(WIDTH);
                        xs[lo..hi].iter().for_each(&mut visit);
                    }
                }
            }
            _ => {}
        }
    }
    pub fn set(&mut self, i: usize, x: V) {
        match self {
            Self::Words(buf, n) => {
                if let Some(word) = encode(&x) {
                    buf[i] = word;
                } else {
                    let mut v: Vec<_> = buf[..*n].iter().copied().map(decode).collect();
                    v[i] = x;
                    *self = Self::Small(Rc::new(Held::new(v)));
                }
            }
            Self::Small(xs) => Rc::make_mut(xs).insert(x, |xs, x| xs[i] = x),
            Self::Plain(xs) => Rc::make_mut(xs).insert(x, |xs, x| {
                xs.set(i, x);
            }),
            Self::Packed(p) => Rc::make_mut(p).set(i, x),
        }
    }
    // Try once, when a growing vector could fill exactly one page.
    fn pack(&mut self) {
        let Self::Plain(xs) = self else { return };
        if xs.len() != WIDTH {
            return;
        }
        let page = if Items::coordinates(&xs[0]).is_some() {
            let mut page = Box::new([[0; 2]; WIDTH]);
            for (slot, item) in page.iter_mut().zip(xs.iter()) {
                let Some(pair) = Items::coordinates(item) else {
                    return;
                };
                *slot = pair;
            }
            Page::Pairs(page)
        } else {
            let mut page = [NIL; WIDTH];
            for (slot, item) in page.iter_mut().zip(xs.iter()) {
                let Some(word) = encode(item) else { return };
                *slot = word;
            }
            Page::Integers(page)
        };
        *self = Self::Packed(Rc::new(Pages {
            data: Storage::Paged(Vector::unit(Rc::new(page)), 0),
            start: 0,
            len: WIDTH,
            mixed: false,
            reach: Reach::default(),
        }));
    }
    pub fn push_back(&mut self, x: V) {
        match self {
            Self::Words(buf, n) if *n < SHORT => {
                if let Some(word) = encode(&x) {
                    buf[*n] = word;
                    *n += 1;
                } else {
                    let mut v = Vec::with_capacity((*n + 1).max(2));
                    v.extend(buf[..*n].iter().copied().map(decode));
                    v.push(x);
                    *self = Self::Small(Rc::new(Held::new(v)));
                }
            }
            Self::Small(xs) if xs.len() < SHORT => Rc::make_mut(xs).insert(x, Vec::push),
            Self::Words(..) | Self::Small(_) => {
                let old = std::mem::replace(self, Self::empty());
                let mut xs: Vector<V> = old.into_args().into_iter().collect();
                xs.push_back(x);
                *self = Self::plain(xs);
            }
            Self::Plain(xs) => {
                Rc::make_mut(xs).insert(x, Vector::push_back);
                self.pack();
            }
            Self::Packed(p) => {
                let p = Rc::make_mut(p);
                if p.start + p.len == p.data.spine().len() * WIDTH {
                    p.data.edit().push_back(Rc::new(Page::fresh(&x)));
                }
                p.set(p.len, x);
                p.len += 1;
            }
        }
    }
    fn push_front(&mut self, x: V) {
        match self {
            Self::Words(..) | Self::Small(_) => unreachable!("only long lists grow in front"),
            Self::Plain(xs) => {
                Rc::make_mut(xs).insert(x, Vector::push_front);
                self.pack();
            }
            Self::Packed(p) => {
                let p = Rc::make_mut(p);
                if p.start == 0 {
                    p.data.edit().push_front(Rc::new(Page::fresh(&x)));
                    p.start = WIDTH;
                }
                p.start -= 1;
                p.len += 1;
                p.set(0, x);
            }
        }
    }
    pub fn extend(&mut self, rhs: &Self) {
        // im-rc 15.1 tree merges can panic on repeated short appends. Grow
        // through the buffers at either end, including for aliased operands.
        if self.is_empty() {
            *self = rhs.clone();
            return;
        }
        // A short prefix joins the long operand, which keeps its nodes.
        if rhs.len() > SHORT && self.len() <= rhs.len() / 8 {
            let prefix = std::mem::replace(self, rhs.clone());
            for item in prefix.iter().rev() {
                self.push_front(item)
            }
            return;
        }
        if let (Self::Packed(a), Self::Packed(b)) = (&*self, rhs) {
            if let Some(joined) = a.join_words(b) {
                *self = Self::Packed(Rc::new(joined));
                return;
            }
        }
        for item in rhs.iter() {
            self.push_back(item)
        }
    }
    pub fn pop_front(&mut self) -> Option<V> {
        match self {
            Self::Words(buf, n) => {
                if *n == 0 {
                    return None;
                }
                let first = decode(buf[0]);
                buf.copy_within(1..*n, 0);
                *n -= 1;
                Some(first)
            }
            Self::Small(xs) => (!xs.is_empty()).then(|| Rc::make_mut(xs).shrink().remove(0)),
            Self::Plain(xs) => Rc::make_mut(xs).shrink().pop_front(),
            Self::Packed(p) => {
                let p = Rc::make_mut(p);
                if p.len == 0 {
                    return None;
                }
                let v = p.data.get(p.start);
                p.len -= 1;
                p.start += 1;
                if p.start == WIDTH || p.len == 0 {
                    p.data.edit().pop_front();
                    p.start = 0;
                }
                Some(v)
            }
        }
    }
    pub fn slice(&self, r: Range<usize>) -> Self {
        if r.len() <= SHORT {
            return r.map(|i| self.get(i).unwrap()).collect();
        }
        if r.start == 0 && r.end == self.len() {
            return self.clone();
        }
        match self {
            Self::Small(_) | Self::Words(..) => unreachable!(),
            Self::Plain(xs) => {
                let mut out = (**xs).clone();
                let items = out.shrink();
                if r.start != 0 {
                    *items = items.skip(r.start);
                }
                if items.len() > r.len() {
                    items.truncate(r.len());
                }
                Self::Plain(Rc::new(out))
            }
            Self::Packed(p) => {
                let at = p.start + r.start;
                let start = at % WIDTH;
                let mut data = if at < WIDTH {
                    p.data.spine().clone()
                } else {
                    p.data.spine().skip(at / WIDTH)
                };
                let count = (start + r.len()).div_ceil(WIDTH);
                if count < data.len() {
                    data.truncate(count)
                }
                Self::Packed(Rc::new(Pages {
                    data: Storage::Paged(data, 0),
                    start,
                    len: r.len(),
                    mixed: p.mixed,
                    reach: p.reach,
                }))
            }
        }
    }
    pub fn repeat(&self, n: &Integer) -> R<V> {
        let count = n.to_usize().ok_or(Flow::Code("Resource"))?;
        if self.len() == 1 && (WIDTH..=33_554_432).contains(&count) {
            let value = self.get(0).unwrap();
            if count <= 16_777_216 || encode(&value).is_some() {
                return Ok(V::List(Self::Packed(Rc::new(Pages::uniform(value, count)))));
            }
        }
        if count > 16_777_216 / self.len() {
            return fail("Resource");
        }
        Ok(list((0..count).flat_map(|_| self.iter())))
    }
}

// A bounded range (or bounded prefix of an open range) is pure and has
// known endpoints. Construct full pages without producing or re-decoding V
// for each element. Short lists keep their usual inline representation.
impl Items {
    pub(super) fn integer_range(xs: &V, limit: Option<usize>) -> Option<Self> {
        let V::Range(a, b, inclusive) = xs else {
            return None;
        };
        let start = a.to_i32().filter(|&n| n != NIL)?;
        let (len, step) = if let Some(b) = b {
            let end = b.to_i32().filter(|&n| n != NIL)?;
            let count = start.abs_diff(end) as usize + usize::from(*inclusive);
            (
                count.min(limit.unwrap_or(usize::MAX)),
                if end < start { -1i64 } else { 1i64 },
            )
        } else {
            let count = limit?;
            if count > (i64::from(i32::MAX) - i64::from(start) + 1) as usize {
                return None;
            }
            (count, 1)
        };
        if len < WIDTH {
            return None;
        }
        let data = (0..len)
            .step_by(WIDTH)
            .map(|offset| {
                let mut words = [NIL; WIDTH];
                let first = i64::from(start) + step * offset as i64;
                for (j, n) in words[..WIDTH.min(len - offset)].iter_mut().enumerate() {
                    *n = (first + step * j as i64) as i32;
                }
                Rc::new(Page::Integers(words))
            })
            .collect();
        Some(Self::Packed(Rc::new(Pages {
            data: Storage::Paged(data, 0),
            start: 0,
            len,
            mixed: false,
            reach: Reach::default(),
        })))
    }
}
