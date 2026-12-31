//! A finite tag union plus optional evidence about a specific value.
use super::*;
pub type Tags = u16;
pub const NIL: Tags = 1;
pub const BOOL: Tags = 2;
pub const INT: Tags = 4;
pub const DEC: Tags = 8;
pub const STR: Tags = 16;
pub const LIST: Tags = 32;
pub const SET: Tags = 64;
pub const DICT: Tags = 128;
pub const BOUND: Tags = 256;
pub const OPEN: Tags = 512;
pub const LAZY: Tags = 1024;
pub const FUN: Tags = 2048;
pub const NUM: Tags = INT | DEC;
pub const STREAM: Tags = BOUND | OPEN | LAZY;
pub const SEQUENCE: Tags = STREAM | LIST | SET | STR;
pub const ITER: Tags = SEQUENCE | DICT;
pub const ANY: Tags = 4095;
const NAMES: [&str; 12] = [
    "Nil",
    "Boolean",
    "Integer",
    "Decimal",
    "String",
    "List",
    "Set",
    "Dictionary",
    "BoundedRange",
    "UnboundedRange",
    "LazySequence",
    "Function",
];
pub fn tag(s: &str) -> Tags {
    match s {
        "Number" => NUM,
        "Sequence" => SEQUENCE,
        "Iterable" => ITER,
        "Lazy" => LAZY,
        "Range" => BOUND | OPEN,
        "Value" => ANY,
        _ => {
            1 << NAMES
                .iter()
                .position(|&n| n == s)
                .expect("known catalog tag")
        }
    }
}
pub fn display(t: Tags) -> String {
    match t {
        ANY => "Unknown".into(),
        ITER => "Iterable".into(),
        SEQUENCE => "Sequence".into(),
        NUM => "Number".into(),
        _ if vague(t) => "Unknown".into(),
        _ => NAMES
            .iter()
            .enumerate()
            .filter_map(|(i, n)| (t & (1 << i) != 0).then_some(*n))
            .collect::<Vec<_>>()
            .join(" | "),
    }
}
/// Ruling out a few tags says nothing worth reporting.
pub fn vague(t: Tags) -> bool {
    t.count_ones() > ITER.count_ones()
}
/// The tags for which a library tag test holds.
pub fn predicate(name: &str) -> Option<Tags> {
    Some(match name {
        "number?" => NUM,
        "collection?" => LIST | STR | SET | DICT,
        "sequence?" => SEQUENCE,
        "iterable?" => ITER,
        "positional?" => LIST | STREAM,
        "lazy?" => STREAM,
        _ => return None,
    })
}

#[derive(Clone)]
pub struct Ty<'a>(pub Tags, pub Option<Rc<Detail<'a>>>);
pub enum Detail<'a> {
    Int(i64),
    Decimal(f64),
    Text(&'a str),
    Fields { keys: HashMap<&'a str, Ty<'a>> },
    Boolean(bool),
    Missing(&'a str, usize),
    Items(Vec<Ty<'a>>),
    Element(Ty<'a>),
    Deferred(Ty<'a>, Ty<'a>),
    Callable(Function<'a>),
}
#[derive(Clone)]
pub struct Function<'a> {
    /// What a stack frame calls it (§11.3), if it is not a library function.
    pub name: Option<&'a str>,
    pub min: usize,
    pub variadic: bool,
    pub slots: Vec<Option<Ty<'a>>>,
    pub target: Target<'a>,
}
#[derive(Clone)]
pub enum Target<'a> {
    Named(&'a str),
    Lambda(&'a Node, Rc<Env<'a>>),
    Compose(Ty<'a>, Ty<'a>),
    // Shared readiness lets an early call see the reservation without
    // constructing a cyclic graph of closure environments.
    Forward(Rc<std::cell::Cell<bool>>),
}
impl<'a> Function<'a> {
    pub fn name(&self) -> Option<&'a str> {
        match self.target {
            Target::Named(name) => Some(name),
            _ => self.name,
        }
    }
    pub fn remaining(&self) -> usize {
        self.min.saturating_sub(self.slots.len())
            + self.slots.iter().filter(|x| x.is_none()).count()
    }
}
pub fn unknown<'a>() -> Ty<'a> {
    Ty(ANY, None)
}
pub fn ty<'a>(tags: Tags) -> Ty<'a> {
    Ty(tags, None)
}
pub fn detail<'a>(tags: Tags, d: Detail<'a>) -> Ty<'a> {
    Ty(tags, Some(Rc::new(d)))
}
pub fn callable<'a>(min: usize, variadic: bool, target: Target<'a>) -> Ty<'a> {
    detail(
        FUN,
        Detail::Callable(Function {
            name: None,
            min,
            variadic,
            slots: vec![],
            target,
        }),
    )
}
pub fn list<'a>(items: Vec<Ty<'a>>) -> Ty<'a> {
    if items.len() > 64 {
        return element(LIST, union(&items));
    }
    detail(LIST, Detail::Items(items))
}
pub fn element<'a>(tag: Tags, item: Ty<'a>) -> Ty<'a> {
    detail(tag, Detail::Element(item))
}
pub fn union<'a>(xs: &[Ty<'a>]) -> Ty<'a> {
    if xs.is_empty() {
        return unknown();
    }
    // Joining two branches that leave a value alone keeps all evidence.
    let same = |x: &Ty| match (&x.1, &xs[0].1) {
        (Some(a), Some(b)) => x.0 == xs[0].0 && Rc::ptr_eq(a, b),
        _ => false,
    };
    if xs.len() == 1 || xs.iter().all(same) {
        return xs[0].clone();
    }
    // Keep one level of nested element information without expanding
    // arbitrarily deep trees of shared containers.
    let tags = xs.iter().fold(0, |all, x| all | x.0);
    if tags == LIST {
        let mut inner = 0;
        for x in xs {
            inner |= match x.1.as_deref() {
                Some(Detail::Items(items)) => items.iter().fold(0, |all, item| all | item.0),
                Some(Detail::Element(item)) => item.0,
                _ => ANY,
            };
        }
        if inner != 0 {
            return element(LIST, ty(inner));
        }
    }
    ty(tags)
}
pub fn boolean<'a>(b: bool) -> Ty<'a> {
    detail(BOOL, Detail::Boolean(b))
}
impl<'a> Ty<'a> {
    pub fn vague(&self) -> bool {
        vague(self.0)
    }
    pub fn narrow(&self, tags: Tags) -> Self {
        if self.0 & tags == self.0 {
            self.clone()
        } else if self.0 & tags != 0 {
            ty(self.0 & tags)
        } else {
            ty(tags)
        }
    }
    /// The value once it is known to have one of these tags, if it can.
    pub fn keep(&self, tags: Tags) -> Option<Self> {
        (self.0 & tags != 0).then(|| self.narrow(tags))
    }
    /// The value once its truth is known, if it can have it.
    pub fn assume(&self, truth: bool) -> Option<Self> {
        if let Some(known) = self.truth() {
            return (known == truth).then(|| self.clone());
        }
        let tags = self.0 & if truth { !NIL } else { !(STREAM | FUN) };
        Some(match tags {
            BOOL => boolean(truth),
            INT if !truth => detail(INT, Detail::Int(0)),
            STR if !truth => detail(STR, Detail::Text("")),
            LIST if !truth => list(vec![]),
            DICT if !truth => detail(
                DICT,
                Detail::Fields {
                    keys: HashMap::new(),
                },
            ),
            _ => self.narrow(tags),
        })
    }
    /// The `==` of two values (§4.3), when their evidence decides it.
    pub fn equals(&self, other: &Self) -> Option<bool> {
        self.compare(other, &mut 256)
    }
    /// Membership as in `includes?`, which looks for a Dictionary's keys.
    pub fn contains(&self, x: &Self) -> Option<bool> {
        match self.1.as_deref()? {
            Detail::Fields { keys } => match x.1.as_deref() {
                Some(Detail::Text(name)) => Some(keys.contains_key(name)),
                _ => (x.0 & STR == 0).then_some(false),
            },
            Detail::Items(items) => {
                let mut result = Some(false);
                for item in items {
                    match item.equals(x) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => result = None,
                    }
                }
                result
            }
            _ => None,
        }
    }
    fn compare(&self, other: &Self, fuel: &mut usize) -> Option<bool> {
        *fuel = fuel.checked_sub(1)?;
        if self.0 & other.0 == 0 {
            return Some(false);
        }
        if self.0 | other.0 == NIL {
            return Some(true);
        }
        match (self.1.as_deref()?, other.1.as_deref()?) {
            (Detail::Int(a), Detail::Int(b)) => Some(a == b),
            (Detail::Decimal(a), Detail::Decimal(b)) => Some(a == b),
            (Detail::Text(a), Detail::Text(b)) => Some(a == b),
            (Detail::Boolean(a), Detail::Boolean(b)) => Some(a == b),
            (Detail::Items(a), Detail::Items(b)) if self.0 | other.0 == LIST => {
                if a.len() != b.len() {
                    return Some(false);
                }
                let mut result = Some(true);
                for (x, y) in a.iter().zip(b) {
                    match x.compare(y, fuel) {
                        Some(true) => {}
                        Some(false) => return Some(false),
                        None => result = None,
                    }
                }
                result
            }
            (Detail::Fields { keys: a }, Detail::Fields { keys: b }) => {
                if a.len() != b.len() {
                    return Some(false);
                }
                let mut result = Some(true);
                for (key, x) in a {
                    match b.get(key).map_or(Some(false), |y| x.compare(y, fuel)) {
                        Some(true) => {}
                        Some(false) => return Some(false),
                        None => result = None,
                    }
                }
                result
            }
            _ => None,
        }
    }
    pub fn truth(&self) -> Option<bool> {
        match self.1.as_deref() {
            Some(Detail::Boolean(x)) => Some(*x),
            Some(Detail::Text(s)) => Some(!s.is_empty()),
            Some(Detail::Fields { keys }) => Some(!keys.is_empty()),
            Some(Detail::Int(i)) => Some(*i != 0),
            Some(Detail::Decimal(x)) => Some(*x != 0.),
            Some(Detail::Items(xs)) if self.0 == LIST => Some(!xs.is_empty()),
            _ if self.0 == NIL => Some(false),
            _ if self.0 & !(STREAM | FUN) == 0 => Some(true),
            _ => None,
        }
    }
    pub fn negated(&self) -> Self {
        match self.1.as_deref() {
            Some(Detail::Int(i)) => i
                .checked_neg()
                .map_or(ty(INT), |i| detail(INT, Detail::Int(i))),
            Some(Detail::Decimal(x)) => detail(DEC, Detail::Decimal(-x)),
            _ => ty(if self.0 & NUM == 0 { NUM } else { self.0 & NUM }),
        }
    }
    pub fn int(&self) -> Option<i64> {
        if let Some(Detail::Int(i)) = self.1.as_deref() {
            Some(*i)
        } else {
            None
        }
    }
    /// A function bound directly to a name.
    pub fn named(self, name: &'a str) -> Self {
        match self.function() {
            Some(f) => {
                let name = Some(name);
                detail(FUN, Detail::Callable(Function { name, ..f.clone() }))
            }
            None => self,
        }
    }
    pub fn function(&self) -> Option<&Function<'a>> {
        if let Some(Detail::Callable(f)) = self.1.as_deref() {
            Some(f)
        } else {
            None
        }
    }
    pub fn items(&self) -> Option<&[Self]> {
        if let Some(Detail::Items(v)) = self.1.as_deref() {
            Some(v)
        } else {
            None
        }
    }
    /// What a traversal in order yields (§8). Callbacks receive only the
    /// value of a Dictionary entry, so `item` describes that instead.
    pub fn entry(&self) -> Self {
        if self.0 == DICT {
            list(vec![unknown(), self.item()])
        } else if self.0 & DICT != 0 {
            unknown()
        } else {
            self.item()
        }
    }
    pub fn item(&self) -> Self {
        match self.1.as_deref() {
            Some(Detail::Items(v)) => union(v),
            Some(Detail::Element(v)) => v.clone(),
            _ => match self.0 {
                STR => ty(STR),
                BOUND | OPEN => ty(INT),
                _ => unknown(),
            },
        }
    }
    /// Why a pattern left a name without a value.
    pub fn missing(&self) -> String {
        match self.1.as_deref() {
            Some(Detail::Missing(name, len)) => {
                let items = if *len == 1 { "item" } else { "items" };
                format!(" `{name}` is missing from a group of {len} {items}.")
            }
            _ => String::new(),
        }
    }
    /// Its type in a message.
    pub fn phrase(&self) -> String {
        phrase(self.0)
    }
    pub fn describe(&self) -> String {
        self.describe_to(8)
    }
    /// Nested sequences are described down to some depth.
    fn describe_to(&self, depth: usize) -> String {
        if let Some(Detail::Missing(name, len)) = self.1.as_deref() {
            return format!("Nil (`{name}` is missing from a group of length {len})");
        }
        if let Some(f) = self.function() {
            return format!(
                "Function ({}{} open)",
                f.remaining(),
                if f.variadic { "+" } else { "" }
            );
        }
        if depth > 0 && matches!(self.0, LIST | LAZY | SET) {
            let item = self.item();
            if !item.vague() {
                return format!("{}<{}>", display(self.0), item.describe_to(depth - 1));
            }
        }
        display(self.0)
    }
}
