use super::{text::Text, vm::Function, *};
use crate::items::Items;
use im_rc::{HashMap, Vector};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{FromPrimitive, Signed, ToPrimitive, Zero};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
};

// A completed numeric loop may publish a compact base. Future edits still
// use the persistent hash trie, including stored nil values and mixed keys.
#[derive(Clone)]
struct Packed {
    cells: Rc<Vec<i32>>,
    removed: im_rc::HashSet<usize>,
}
pub(crate) const EMPTY: i32 = i32::MIN;
impl Packed {
    fn get(&self, key: &Value) -> Option<i32> {
        let Int(n) = key else { return None };
        let i = n.to_usize()?;
        let x = *self.cells.get(i)?;
        (x != EMPTY && !self.removed.contains(&i)).then_some(x)
    }
}
#[derive(Clone, Default)]
pub struct Table {
    pub order: Vector<Value>,
    pub data: HashMap<Value, Value>,
    base: Option<Box<Packed>>,
}
impl Table {
    pub(crate) fn packed(keys: Vec<u32>, cells: Vec<i32>) -> Self {
        Self {
            order: keys.into_iter().map(|i| Int(i.into())).collect(),
            data: HashMap::new(),
            base: Some(Box::new(Packed {
                cells: Rc::new(cells),
                removed: Default::default(),
            })),
        }
    }
    fn packed_value(&self, key: &Value) -> Option<i32> {
        self.base.as_ref()?.get(key)
    }
    pub fn get(&self, key: &Value) -> Option<Value> {
        self.data
            .get(key)
            .cloned()
            .or_else(|| self.packed_value(key).map(|v| Int(v.into())))
    }
    pub fn contains(&self, key: &Value) -> bool {
        self.data.contains_key(key) || self.packed_value(key).is_some()
    }
    pub fn insert(&mut self, key: Value, value: Value) {
        if let Some(v) = self.data.get_mut(&key) {
            *v = value;
        } else {
            if self.packed_value(&key).is_none() {
                self.order.push_back(key.clone());
            }
            self.data.insert(key, value);
        }
    }
    pub fn remove_first(&mut self) {
        if let Some(key) = self.order.pop_front() {
            self.data.remove(&key);
            if let (Some(base), Int(i)) = (&mut self.base, key) {
                if let Some(i) = i.to_usize().filter(|i| *i < base.cells.len()) {
                    base.removed.insert(i);
                }
            }
        }
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        if !self.data.is_empty() {
            discard(std::mem::take(&mut self.data), |data| {
                Dict(Rc::new(Table {
                    data,
                    order: Vector::new(),
                    base: None,
                }))
            });
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct RangeDesc {
    pub start: BigInt,
    pub end: Option<BigInt>,
    pub inclusive: bool,
}
impl RangeDesc {
    pub fn len(&self) -> Option<BigInt> {
        self.end
            .as_ref()
            .map(|e| (e - &self.start).abs() + u8::from(self.inclusive))
    }
    pub fn nth(&self, i: &BigInt) -> Value {
        let n = self.len();
        let adjusted = if i.is_negative() {
            let Some(n) = n.as_ref() else {
                return Value::Nil;
            };
            n + i
        } else {
            i.clone()
        };
        if adjusted.is_negative() || n.is_some_and(|n| adjusted >= n) {
            return Value::Nil;
        }
        Value::Int(if self.end.as_ref().is_some_and(|e| e < &self.start) {
            &self.start - adjusted
        } else {
            &self.start + adjusted
        })
    }
    pub fn advance(&self, n: usize) -> Self {
        let mut tail = self.clone();
        if self.len().is_some_and(|len| len <= BigInt::from(n)) {
            tail.start = self.end.clone().unwrap();
            tail.inclusive = false;
        } else if self.end.as_ref().is_some_and(|e| e < &self.start) {
            tail.start -= n;
        } else {
            tail.start += n
        }
        tail
    }
}
#[derive(Clone, Copy)]
pub enum Transform {
    Map,
    Filter,
    FilterMap,
    One,
}

#[derive(Clone)]
pub enum Pipeline {
    Transform(Transform, Value),
    FlatMap(Value, Value),
    Zip(Vec<Value>),
    Iterate(bool, Value),
    Cycle(usize),
    Limit(BigInt),
    Skip(BigInt),
}
#[derive(Clone)]
pub enum Stream {
    Pipeline(Value, Pipeline, Pos),
    // The last field names the library function that built it, if any.
    Unfold(Value, Value, Pos, Option<Name>),
    Replay(Vector<Value>, Option<Value>),
}

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Nil,
    Bool(bool),
    Int(BigInt),
    Dec(f64),
    Str(Text),
    List(Rc<Items>),
    Set(Rc<Table>),
    Dict(Rc<Table>),
    Range(Rc<RangeDesc>),
    Lazy(Rc<Stream>),
    Func(Rc<Function>),
}
use Value::*;
impl Value {
    pub fn string(s: impl Into<String>) -> Self {
        Str(Text::new(s))
    }
    pub fn list(items: impl IntoIterator<Item = Value>) -> Self {
        List(Rc::new(items.into_iter().collect()))
    }
    pub fn tag(&self) -> &'static str {
        match self {
            Nil => "Nil",
            Bool(_) => "Boolean",
            Int(_) => "Integer",
            Dec(_) => "Decimal",
            Str(_) => "String",
            List(_) => "List",
            Set(_) => "Set",
            Dict(_) => "Dictionary",
            Range(r) if r.end.is_some() => "BoundedRange",
            Range(_) => "UnboundedRange",
            Lazy(_) => "LazySequence",
            Func(_) => "Function",
        }
    }
    pub fn truth(&self) -> bool {
        match self {
            Nil => false,
            Bool(b) => *b,
            Int(i) => !i.is_zero(),
            Dec(d) => *d != 0.,
            Str(s) => !s.is_empty(),
            List(v) => !v.is_empty(),
            Set(t) | Dict(t) => !t.order.is_empty(),
            _ => true,
        }
    }
    pub fn as_string(&self, p: Pos) -> Result<&Text> {
        if let Str(s) = self {
            Ok(s)
        } else {
            Err(Error::new("Type", p))
        }
    }
    pub fn function(&self, p: Pos) -> Result<&Rc<Function>> {
        if let Func(f) = self {
            Ok(f)
        } else {
            Err(Error::new("Type", p).because(format!("Cannot call {}.", message::kind(self))))
        }
    }
    pub fn check_hash<'a>(&'a self, p: Pos) -> Result<()> {
        let mut todo = Vec::new();
        let mut deepest = 0;
        let mut next = Some((self, 0usize));
        while let Some((value, sets)) = next {
            let mut check = |x: &'a Self, sets: usize| {
                match x {
                    List(_) | Set(_) => todo.push((x, sets)),
                    Func(_) | Dict(_) | Lazy(_) | Range(_) => {
                        let kind = message::kind(x);
                        let text = format!("Cannot use {kind} as a key or a Set member.");
                        return Err(Error::new("Hash", p).because(text));
                    }
                    _ => (),
                }
                Ok(())
            };
            match value {
                List(v) => v.iter().try_for_each(|x| check(x, sets))?,
                Set(t) => {
                    deepest = deepest.max(sets);
                    t.order.iter().try_for_each(|x| check(x, sets + 1))?
                }
                x => check(x, sets)?,
            }
            next = todo.pop();
        }
        if deepest > MAX_SETS {
            return Err(Error::new("Resource", p));
        }
        Ok(())
    }
    pub fn text(&self) -> String {
        if let Str(s) = self {
            s.to_string()
        } else {
            self.to_string()
        }
    }
    /// Appends the text of a value. Shared parts can make a display
    /// exponentially longer than the value itself.
    pub(crate) fn append_to(&self, out: &mut String, p: Pos) -> Result<()> {
        struct Writer<'a>(&'a mut String);
        impl fmt::Write for Writer<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                memory::need(s.len(), Pos::START).map_err(|_| fmt::Error)?;
                self.0.push_str(s);
                Ok(())
            }
        }
        use fmt::Write;
        let mut out = Writer(out);
        match self {
            Str(s) => out.write_str(s),
            x => write!(out, "{x}"),
        }
        .map_err(|_| memory::exhausted(p))
    }
    pub fn order(&self, b: &Self, p: Pos) -> Result<Ordering> {
        fn mixed(i: &BigInt, d: f64) -> Ordering {
            i.cmp(&BigInt::from_f64(d).unwrap())
                .then_with(|| 0f64.partial_cmp(&d.fract()).unwrap())
        }
        Ok(match (self, b) {
            (Str(a), Str(b)) => (**a).cmp(b),
            (Int(a), Int(b)) => a.cmp(b),
            (Dec(a), Dec(b)) => a.partial_cmp(b).unwrap(),
            (Int(a), Dec(b)) => mixed(a, *b),
            (Dec(a), Int(b)) => mixed(b, *a).reverse(),
            _ => return Err(Error::new("Type", p)),
        })
    }
    pub fn unary(&self, op: &str, p: Pos) -> Result<Self> {
        match (op, self) {
            ("!", v) => Ok(Bool(!v.truth())),
            ("-", Int(x)) => Ok(Int(-x)),
            ("-", Dec(x)) => decimal(-x, p),
            _ => {
                let text = format!("Cannot use `{op}` on {}.", message::kind(self));
                Err(Error::new("Type", p).because(text))
            }
        }
    }
    pub fn plus(self, right: Self, p: Pos) -> Result<Self> {
        match (self, right) {
            (Str(s), x) => {
                memory::need(s.len(), p)?;
                let mut bytes = s.into_string();
                x.append_to(&mut bytes, p)?;
                Ok(Value::string(bytes))
            }
            (List(mut a), List(b)) => {
                let out = Rc::make_mut(&mut a);
                out.extend_from(&b, p)?;
                Ok(List(a))
            }
            (Set(mut a), Set(b)) => {
                for key in &b.order {
                    Rc::make_mut(&mut a).insert(key.clone(), Nil)
                }
                Ok(Set(a))
            }
            (Dict(mut a), Dict(b)) => {
                for key in &b.order {
                    Rc::make_mut(&mut a).insert(key.clone(), b.get(key).unwrap())
                }
                Ok(Dict(a))
            }
            (left, right) => left.binary("+", &right, p),
        }
    }
    pub fn binary(&self, op: &str, r: &Self, p: Pos) -> Result<Self> {
        let order = || {
            self.order(r, p)
                .map_err(|_| message::misuse("Type", op, self, r, p))
        };
        Ok(match (op, self, r) {
            ("==", a, b) => Bool(a == b),
            ("!=", a, b) => Bool(a != b),
            ("<", ..) => Bool(order()?.is_lt()),
            ("<=", ..) => Bool(order()?.is_le()),
            (">", ..) => Bool(order()?.is_gt()),
            (">=", ..) => Bool(order()?.is_ge()),
            ("..=" | "..", Int(a), Int(b)) => Range(Rc::new(RangeDesc {
                start: a.clone(),
                end: Some(b.clone()),
                inclusive: op == "..=",
            })),
            ("+", Int(a), Int(b)) => Int(a + b),
            ("-", Int(a), Int(b)) => Int(a - b),
            ("*", Int(a), Int(b)) => {
                // Splitting the operands takes about as much as the product.
                let words = a.iter_u64_digits().len() + b.iter_u64_digits().len();
                if words > 4096 {
                    memory::need(16 * words, p)?;
                }
                Int(a * b)
            }
            ("/" | "%", Int(a), Int(b)) => {
                if b.is_zero() {
                    return Err(Error::new("ZeroDivision", p));
                }
                Int(if op == "/" {
                    a.div_floor(b)
                } else {
                    a.mod_floor(b)
                })
            }
            ("+" | "-" | "*" | "/", a @ (Int(_) | Dec(_)), b @ (Int(_) | Dec(_))) => {
                if op == "/" && !b.truth() {
                    return Err(Error::new("ZeroDivision", p));
                }
                let f = |v: &Self| match v {
                    Int(i) => i
                        .to_f64()
                        .filter(|d| d.is_finite())
                        .ok_or_else(|| Error::new("Numeric", p)),
                    Dec(d) => Ok(*d),
                    _ => unreachable!(),
                };
                let (x, y) = (f(a)?, f(b)?);
                decimal(
                    match op {
                        "+" => x + y,
                        "-" => x - y,
                        "*" => x * y,
                        _ => x / y,
                    },
                    p,
                )?
            }
            ("+", Str(_), _)
            | ("+", List(_), List(_))
            | ("+", Set(_), Set(_))
            | ("+", Dict(_), Dict(_)) => return self.clone().plus(r.clone(), p),
            ("-", Set(a), Set(b)) => {
                let mut t = Table::default();
                for k in &a.order {
                    if !b.contains(k) {
                        t.insert(k.clone(), Nil)
                    }
                }
                Set(Rc::new(t))
            }
            ("*", a @ (List(_) | Str(_)), Int(b)) => {
                if b.is_negative() {
                    return Err(message::misuse("Domain", op, self, r, p));
                }
                if !a.truth() {
                    return Ok(a.clone());
                }
                let n = b.to_usize().ok_or_else(|| Error::new("Resource", p))?;
                if let List(xs) = a {
                    if xs.len() == 1 && (1024..=67_108_864).contains(&n) {
                        return Ok(List(Rc::new(Items::Filled(
                            n,
                            xs[0].clone(),
                            Default::default(),
                        ))));
                    }
                }
                let size = match a {
                    List(xs) => xs.len().saturating_mul(std::mem::size_of::<Value>()),
                    Str(t) => t.len(),
                    _ => unreachable!(),
                };
                if n.saturating_mul(size) > 256 << 20 {
                    return Err(Error::new("Resource", p));
                }
                memory::need(n * size, p)?;
                match a {
                    List(xs) => Self::list((0..n).flat_map(|_| xs.iter().cloned())),
                    Str(s) => Self::string(s.repeat(n)),
                    _ => unreachable!(),
                }
            }
            _ => return Err(message::misuse("Type", op, self, r, p)),
        })
    }
}
fn decimal(d: f64, p: Pos) -> Result<Value> {
    if !d.is_finite() {
        Err(Error::new("Numeric", p))
    } else {
        Ok(Dec(if d == 0. { 0. } else { d }))
    }
}
// Programs build chains a million values deep, such as the parent links of a
// search. Traverse them with an explicit list of pending work.
impl PartialEq for Value {
    fn eq(&self, r: &Self) -> bool {
        let mut todo = Vec::new();
        let mut next = Some((self, r));
        while let Some((a, b)) = next {
            if !a.equal(b, &mut todo) {
                return false;
            }
            next = todo.pop();
        }
        true
    }
}
impl Eq for Value {}
impl Value {
    fn equal<'a>(&'a self, r: &'a Self, todo: &mut Vec<(&'a Self, &'a Self)>) -> bool {
        // Leave nested collections for later and settle everything else now.
        let mut same = |x: &'a Self, y: &'a Self| match (x, y) {
            (List(_), List(_)) | (Dict(_), Dict(_)) => {
                todo.push((x, y));
                true
            }
            _ => x == y,
        };
        match (self, r) {
            (Nil, Nil) => true,
            (Bool(a), Bool(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Dec(a), Dec(b)) => a == b,
            (Str(a), Str(b)) => **a == **b,
            (List(a), List(b)) => Rc::ptr_eq(a, b) || a.matches(b, same),
            (Set(a), Set(b)) => {
                Rc::ptr_eq(a, b)
                    || a.order.len() == b.order.len() && a.order.iter().all(|k| b.contains(k))
            }
            (Dict(a), Dict(b)) => {
                Rc::ptr_eq(a, b)
                    || a.order.len() == b.order.len()
                        && a.order
                            .iter()
                            .all(|k| match (a.data.get(k), b.data.get(k)) {
                                (Some(x), Some(y)) => same(x, y),
                                _ => b.get(k).is_some_and(|y| a.get(k) == Some(y)),
                            })
            }
            (Range(a), Range(b)) => a == b,
            (Lazy(a), Lazy(b)) => Rc::ptr_eq(a, b),
            (Func(a), Func(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Hash for Value {
    fn hash<H: Hasher>(&self, h: &mut H) {
        let mut outer = Vec::new();
        let mut value = self;
        loop {
            std::mem::discriminant(value).hash(h);
            match value {
                Bool(b) => b.hash(h),
                Int(i) => i.hash(h),
                Dec(d) => {
                    if *d == 0. {
                        0u64.hash(h)
                    } else {
                        d.to_bits().hash(h)
                    }
                }
                Str(s) => s.hash(h),
                List(xs) => {
                    xs.len().hash(h);
                    outer.push((xs, 0));
                }
                // The nesting of sets has a limit, because looking up a
                // member of a member is a native call of the hash trie.
                Set(t) => {
                    let mut total = 0;
                    for v in &t.order {
                        let mut item = std::collections::hash_map::DefaultHasher::new();
                        v.hash(&mut item);
                        total ^= item.finish()
                    }
                    total.hash(h)
                }
                _ => (),
            }
            loop {
                let Some((xs, i)) = outer.last_mut() else {
                    return;
                };
                if let Some(x) = xs.get(*i) {
                    *i += 1;
                    value = x;
                    break;
                }
                outer.pop();
            }
        }
    }
}

const MAX_SETS: usize = 200;

thread_local! {
    static DROPPING: Cell<usize> = const { Cell::new(0) };
    static LATER: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}
/// Releases what a node owns. The compiler would release a chain of nodes
/// recursively, so a deep one leaves its tail for the outermost call.
pub(crate) fn discard<T>(content: T, node: impl FnOnce(T) -> Value) {
    let depth = DROPPING.get();
    if depth == 64 {
        LATER.with_borrow_mut(|later| later.push(node(content)));
        return;
    }
    DROPPING.set(depth + 1);
    drop(content);
    if depth == 0 {
        while let Some(rest) = LATER.with_borrow_mut(Vec::pop) {
            drop(rest);
        }
    }
    DROPPING.set(depth);
}
impl Drop for Stream {
    fn drop(&mut self) {
        match self {
            Self::Pipeline(source, op, p) => {
                let (p, op) = (*p, std::mem::replace(op, Pipeline::Cycle(0)));
                discard((std::mem::take(source), op), |(source, op)| {
                    Lazy(Rc::new(Self::Pipeline(source, op, p)))
                })
            }
            Self::Unfold(state, step, p, _) => {
                let p = *p;
                discard((std::mem::take(state), std::mem::take(step)), |(a, b)| {
                    Lazy(Rc::new(Self::Unfold(a, b, p, None)))
                })
            }
            Self::Replay(items, tail) => {
                discard((std::mem::take(items), tail.take()), |(items, tail)| {
                    Lazy(Rc::new(Self::Replay(items, tail)))
                })
            }
        }
    }
}

fn decimal_text(d: f64) -> String {
    if d == 0. {
        return "0.0".into();
    }
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(d.abs());
    let mut out = String::from(if d < 0. { "-" } else { "" });
    if let Some((m, e)) = s.split_once('e') {
        let shift = e.parse::<i32>().unwrap() + 1;
        let digits = m.replace('.', "");
        if shift <= 0 {
            out.push_str("0.");
            out.push_str(&"0".repeat((-shift) as usize));
            out.push_str(&digits)
        } else if shift as usize >= digits.len() {
            out.push_str(&digits);
            out.push_str(&"0".repeat(shift as usize - digits.len()));
            out.push_str(".0")
        } else {
            let (a, b) = digits.split_at(shift as usize);
            out.push_str(a);
            out.push('.');
            out.push_str(b)
        }
    } else {
        out.push_str(s)
    }
    out
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.open(f)?;
        let mut outer = vec![];
        if self.has_items() {
            outer.push((self.clone(), 0));
        }
        while let Some((node, at)) = outer.last_mut() {
            let i = *at;
            *at += 1;
            let entry;
            let mut before = if i == 0 { "" } else { ", " };
            let item = match node {
                List(xs) => xs.get(i),
                Set(t) => t.order.get(i),
                Dict(t) if i % 2 == 0 => t.order.get(i / 2),
                Dict(t) => {
                    before = ": ";
                    entry = t.get(&t.order[i / 2]);
                    entry.as_ref()
                }
                _ => unreachable!(),
            };
            if let Some(x) = item {
                f.write_str(before)?;
                x.open(f)?;
                if x.has_items() {
                    let x = x.clone();
                    outer.push((x, 0));
                }
            } else {
                f.write_str(if matches!(node, Dict(_)) { "}" } else { "]" })?;
                outer.pop();
            }
        }
        Ok(())
    }
}
impl Value {
    fn has_items(&self) -> bool {
        matches!(self, List(_) | Set(_) | Dict(_))
    }
    // The whole of a scalar, or the opening bracket of a collection.
    fn open(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Nil => f.write_str("nil"),
            Bool(b) => write!(f, "{b}"),
            Int(n) => write!(f, "{n}"),
            Dec(d) => f.write_str(&decimal_text(*d)),
            Str(s) => {
                f.write_str("\"")?;
                for c in s.chars() {
                    f.write_str(match c {
                        '"' => "\\\"",
                        '\\' => "\\\\",
                        '\n' => "\\n",
                        '\r' => "\\r",
                        '\t' => "\\t",
                        '\x08' => "\\b",
                        '\x0c' => "\\f",
                        c => {
                            write!(f, "{c}")?;
                            continue;
                        }
                    })?
                }
                f.write_str("\"")
            }
            Range(r) => {
                write!(f, "{}..", r.start)?;
                if r.inclusive {
                    f.write_str("=")?
                }
                if let Some(e) = &r.end {
                    write!(f, "{e}")?
                }
                Ok(())
            }
            Lazy(_) => f.write_str("<LazySequence>"),
            Func(_) => f.write_str("<Function>"),
            List(_) => f.write_str("["),
            Set(_) => f.write_str("#["),
            Dict(_) => f.write_str("#{"),
        }
    }
}
impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
