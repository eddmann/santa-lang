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
        _ => NAMES
            .iter()
            .enumerate()
            .filter_map(|(i, n)| (t & (1 << i) != 0).then_some(*n))
            .collect::<Vec<_>>()
            .join(" | "),
    }
}

#[derive(Clone)]
pub struct Ty<'a>(pub Tags, pub Option<Rc<Detail<'a>>>);
pub enum Detail<'a> {
    Int(i64),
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
impl Function<'_> {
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
    if xs.len() == 1 {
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
impl<'a> Ty<'a> {
    pub fn narrow(&self, tags: Tags) -> Self {
        if self.0 & tags == self.0 {
            self.clone()
        } else if self.0 & tags != 0 {
            ty(self.0 & tags)
        } else {
            ty(tags)
        }
    }
    pub fn truth(&self) -> Option<bool> {
        match self.1.as_deref() {
            Some(Detail::Boolean(x)) => Some(*x),
            Some(Detail::Text(s)) => Some(!s.is_empty()),
            Some(Detail::Fields { keys }) => Some(!keys.is_empty()),
            Some(Detail::Int(i)) => Some(*i != 0),
            Some(Detail::Items(xs)) if self.0 == LIST => Some(!xs.is_empty()),
            _ if self.0 == NIL => Some(false),
            _ if self.0 & !(STREAM | FUN) == 0 => Some(true),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        if let Some(Detail::Int(i)) = self.1.as_deref() {
            Some(*i)
        } else {
            None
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
    pub fn describe(&self) -> String {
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
        if self.0 == LIST || self.0 == LAZY || self.0 == SET {
            let item = self.item();
            if item.0 != ANY {
                return format!("{}<{}>", display(self.0), item.describe());
            }
        }
        display(self.0)
    }
}
