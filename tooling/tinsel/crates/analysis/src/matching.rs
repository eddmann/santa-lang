//! What a pattern accepts (§6.2). A matching pattern requires every position
//! and key to be present, so an arm can be ruled out before its guard or body
//! is considered. An if let supplies nil for a missing one instead.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    Never,
    Maybe,
    Always,
}
use Verdict::{Always, Maybe, Never};

fn all(verdicts: impl Iterator<Item = Verdict>) -> Verdict {
    let mut result = Always;
    for v in verdicts {
        match v {
            Never => return Never,
            Maybe => result = Maybe,
            Always => {}
        }
    }
    result
}
/// The pattern within a Dictionary field.
fn slot(x: &Node) -> &Node {
    if x.kind == Entry {
        last(x)
    } else {
        x
    }
}
impl<'a> Analyzer<'a> {
    /// A Rest shares its node kind with the minus sign of a literal.
    pub(super) fn rest(&self, p: &Node) -> bool {
        p.kind == Prefix && self.word(p) == ".."
    }
    /// The item that slot i of a list pattern takes from a List of this
    /// length. Items after a Rest count from the end.
    pub(super) fn position(&self, p: &Node, i: usize, len: usize) -> Option<usize> {
        let rest = p.kids.iter().position(|x| self.rest(x));
        match rest.filter(|&r| i > r) {
            Some(r) => len.checked_sub(p.kids.len() - i).filter(|&j| j >= r),
            None => Some(i),
        }
    }
    pub(super) fn literal(&self, n: &Node) -> bool {
        n.kind == Atom
            && (matches!(self.word(n), "true" | "false" | "nil")
                || matches!(self.tokens[n.start].class, Class::Number | Class::String))
    }
    /// The value of a literal or of an immutable variable.
    pub(super) fn known(&self, n: &Node, env: &Env<'a>) -> Option<Ty<'a>> {
        let n = ungroup(n);
        let w = self.word(n);
        if n.kind == Prefix && w == "-" && self.literal(&n.kids[0]) {
            let v = self.known(&n.kids[0], env)?;
            return Some(v.negated());
        }
        if !self.literal(n) {
            return self.variable(n, env).map(|(_, v)| v);
        }
        Some(match w {
            "true" | "false" => boolean(w == "true"),
            "nil" => ty(NIL),
            _ if self.tokens[n.start].class == Class::String => {
                if w.contains('\\') {
                    ty(STR)
                } else {
                    detail(STR, Detail::Text(&w[1..w.len() - 1]))
                }
            }
            _ if w.contains('.') => {
                // The lexer has rejected a literal that is not finite.
                detail(DEC, Detail::Decimal(w.replace('_', "").parse().unwrap()))
            }
            _ => w
                .replace('_', "")
                .parse()
                .map_or(ty(INT), |i| detail(INT, Detail::Int(i))),
        })
    }
    /// The value of a literal pattern.
    pub(super) fn constant(&self, p: &Node) -> Option<Ty<'a>> {
        self.known(p, &Env::default())
    }
    /// The tags a pattern can accept. A name or wildcard accepts any value.
    pub(super) fn accepts(&self, p: &Node) -> Tags {
        match p.kind {
            Tag => tag(self.word(p)),
            List => LIST | STREAM,
            Dictionary => DICT,
            Range => INT,
            _ => self.constant(p).map_or(ANY, |v| v.0),
        }
    }
    /// The tags for which a pattern accepts every value, so that an unguarded
    /// arm leaves none of them for later arms.
    pub(super) fn covers(&self, p: &Node, mode: Mode) -> Tags {
        let matching = mode == Mode::Matching;
        // Outside matching mode a name accepts the nil for a missing slot.
        let open = || {
            p.kids
                .iter()
                .all(|x| self.rest(x) || !matching && self.covers(slot(x), mode) == ANY)
        };
        match p.kind {
            Tag => self.accepts(p) & self.covers(&p.kids[0], mode),
            List if matching && p.kids.is_empty() => 0,
            List if open() => LIST | STREAM,
            Dictionary if open() => DICT,
            _ if matches!(self.accepts(p), ANY | NIL) => self.accepts(p),
            _ => 0,
        }
    }
    pub(super) fn verdict(&self, p: &Node, v: &Ty<'a>, mode: Mode) -> Verdict {
        let accepted = self.accepts(p);
        if v.0 & accepted == 0 {
            return Never;
        }
        if v.0 & !self.covers(p, mode) == 0 {
            return Always;
        }
        let inner = match p.kind {
            Tag => self.verdict(&p.kids[0], &v.narrow(accepted), mode),
            List => self.positions(p, v, mode),
            Dictionary => all(p.kids.iter().filter(|x| x.kind != Prefix).map(|x| {
                let key = self.word(x);
                let Some(Detail::Fields { keys }) = v.1.as_deref() else {
                    return Maybe;
                };
                if key.contains('\\') {
                    return Maybe;
                }
                match keys.get(key.trim_matches('"')) {
                    None if mode == Mode::Matching => Never,
                    None => self.verdict(slot(x), &ty(NIL), mode),
                    Some(value) => self.verdict(slot(x), value, mode),
                }
            })),
            Range => self.interval(p, v),
            _ => match self.constant(p).and_then(|x| x.equals(v)) {
                Some(true) => Always,
                Some(false) => Never,
                None => Maybe,
            },
        };
        if inner == Always && v.0 & !accepted != 0 {
            Maybe
        } else {
            inner
        }
    }
    /// An Integer lies within the bounds in either direction.
    fn interval(&self, p: &Node, v: &Ty<'a>) -> Verdict {
        let bound = |x| self.constant(x)?.int();
        let (Some(i), Some(a)) = (v.int(), bound(&p.kids[0])) else {
            return Maybe;
        };
        let inside = match p.kids.get(1).map(bound) {
            None => i >= a,
            Some(None) => return Maybe,
            Some(Some(b)) if i == b => self.tokens[p.kids[0].end].text == "..=",
            Some(Some(b)) if a <= b => (a..b).contains(&i),
            Some(Some(b)) => b < i && i <= a,
        };
        if inside {
            Always
        } else {
            Never
        }
    }
    fn positions(&self, p: &Node, v: &Ty<'a>, mode: Mode) -> Verdict {
        let matching = mode == Mode::Matching;
        let children = || p.kids.iter().enumerate().filter(|(_, x)| !self.rest(x));
        if let Some(items) = v.items().filter(|_| matches!(v.0, LIST | LAZY)) {
            let slots = children().count();
            if matching && (items.len() < slots || slots == p.kids.len() && items.len() != slots) {
                return Never;
            }
            return all(children().map(|(i, x)| {
                match self.position(p, i, items.len()).and_then(|j| items.get(j)) {
                    Some(item) => self.verdict(x, item, mode),
                    None => self.verdict(x, &ty(NIL), mode),
                }
            }));
        }
        let mut item = v.item();
        if !matching && v.0 != OPEN {
            item = ty(item.0 | NIL)
        }
        let shape = all(children().map(|(_, x)| self.verdict(x, &item, mode)));
        if matching && shape == Always {
            Maybe // The length is unknown.
        } else {
            shape
        }
    }
}

/// Values that several arms cover only between them, such as a match on [] and
/// [x, ..rest], or on true and false.
#[derive(Default)]
pub(super) struct Cover {
    lists: Lengths,
    streams: Lengths,
    booleans: [bool; 2],
}
#[derive(Default)]
struct Lengths {
    exact: HashSet<usize>,
    from: Option<usize>,
}
impl Lengths {
    fn add(&mut self, slots: usize, open: bool) {
        if open {
            self.from = Some(self.from.map_or(slots, |n| n.min(slots)))
        } else {
            self.exact.insert(slots);
        }
    }
    fn full(&self) -> bool {
        self.from
            .is_some_and(|n| (0..n).all(|i| self.exact.contains(&i)))
    }
}
impl Cover {
    /// Count an unguarded arm and return the tags with nothing left.
    pub fn add(&mut self, a: &Analyzer, p: &Node) -> Tags {
        self.note(a, p, ANY);
        let full = |tag, full| if full { tag } else { 0 };
        full(LIST, self.lists.full())
            | full(STREAM, self.streams.full())
            | full(BOOL, self.booleans == [true; 2])
    }
    fn note(&mut self, a: &Analyzer, p: &Node, tags: Tags) {
        match p.kind {
            Tag => self.note(a, &p.kids[0], tags & a.accepts(p)),
            List => {
                let mut items = p.kids.iter().filter(|x| !a.rest(x));
                if !items.all(|x| a.covers(x, Mode::Matching) == ANY) {
                    return;
                }
                let open = p.kids.iter().any(|x| a.rest(x));
                let slots = p.kids.len() - usize::from(open);
                if tags & LIST != 0 {
                    self.lists.add(slots, open)
                }
                if tags & STREAM == STREAM {
                    self.streams.add(slots, open)
                }
            }
            Atom if tags & BOOL != 0 && matches!(a.word(p), "true" | "false") => {
                self.booleans[usize::from(a.word(p) == "true")] = true
            }
            _ => {}
        }
    }
}
