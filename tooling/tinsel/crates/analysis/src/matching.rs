//! What a match arm accepts (§6.2). Unlike a binding, a matching pattern
//! requires every position and key to be present, so an arm can be ruled out
//! before its guard or body is considered.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    Never,
    Maybe,
    Always,
}
use Verdict::*;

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

impl<'a> Analyzer<'a> {
    fn literal(&self, p: &Node) -> bool {
        p.kind == Atom && self.word(p) != "_" && self.tokens[p.start].class != Class::Name
    }
    /// The tags a pattern can accept. A name or wildcard accepts any value.
    pub(super) fn accepts(&self, p: &Node) -> Tags {
        let w = self.word(p);
        match p.kind {
            Tag => tag(w),
            List => LIST | STREAM,
            Dictionary => DICT,
            Range => INT,
            // The only prefix outside a list or dictionary is a minus sign.
            Prefix if self.word(&p.kids[0]).contains('.') => DEC,
            Prefix => INT,
            _ if !matches!(w, "true" | "false" | "nil") && !self.literal(p) => ANY,
            _ => match w {
                "true" | "false" => BOOL,
                "nil" => NIL,
                _ if self.tokens[p.start].class == Class::String => STR,
                _ if w.contains('.') => DEC,
                _ => INT,
            },
        }
    }
    /// The tags for which a pattern accepts every value, so that an unguarded
    /// arm leaves none of them for later arms.
    pub(super) fn covers(&self, p: &Node) -> Tags {
        let open = |n: &Node| n.kids.iter().all(|x| x.kind == Prefix);
        match p.kind {
            Tag => self.accepts(p) & self.covers(&p.kids[0]),
            List if !p.kids.is_empty() && open(p) => LIST | STREAM,
            Dictionary if open(p) => DICT,
            _ if matches!(self.accepts(p), ANY | NIL) => self.accepts(p),
            _ => 0,
        }
    }
    pub(super) fn verdict(&self, p: &Node, v: &Ty<'a>) -> Verdict {
        let accepted = self.accepts(p);
        if v.0 & accepted == 0 {
            return Never;
        }
        if v.0 & !self.covers(p) == 0 {
            return Always;
        }
        let inner = match p.kind {
            Tag => self.verdict(&p.kids[0], &v.narrow(accepted)),
            List => self.positions(p, v),
            Dictionary => all(p.kids.iter().filter(|x| x.kind != Prefix).map(|x| {
                let key = self.word(x);
                let Some(Detail::Fields { keys }) = v.1.as_deref() else {
                    return Maybe;
                };
                if key.contains('\\') {
                    return Maybe;
                }
                match keys.get(key.trim_matches('"')) {
                    None => Never,
                    Some(_) if x.kind == Atom => Always,
                    Some(value) => self.verdict(last(x), value),
                }
            })),
            Atom => self.constant(self.word(p), v),
            _ => Maybe,
        };
        if inner == Always && v.0 & !accepted != 0 {
            Maybe
        } else {
            inner
        }
    }
    fn constant(&self, w: &str, v: &Ty<'a>) -> Verdict {
        let equal = match v.1.as_deref() {
            Some(Detail::Boolean(b)) => (w == "true") == *b,
            Some(Detail::Text(s)) if !w.contains('\\') => w[1..w.len() - 1] == **s,
            Some(Detail::Int(i)) => match w.replace('_', "").parse::<i64>() {
                Ok(n) => n == *i,
                Err(_) => false,
            },
            _ => return Maybe,
        };
        if equal {
            Always
        } else {
            Never
        }
    }
    fn positions(&self, p: &Node, v: &Ty<'a>) -> Verdict {
        let rest = p.kids.iter().position(|x| x.kind == Prefix);
        let slots = p.kids.len() - usize::from(rest.is_some());
        if let Some(items) = v.items().filter(|_| v.0 == LIST) {
            if items.len() < slots || rest.is_none() && items.len() != slots {
                return Never;
            }
            return all(p.kids.iter().enumerate().filter_map(|(i, child)| {
                let index = match rest {
                    Some(r) if i == r => return None,
                    Some(r) if i > r => items.len() - (p.kids.len() - i),
                    _ => i,
                };
                Some(self.verdict(child, &items[index]))
            }));
        }
        let item = v.item();
        all(p
            .kids
            .iter()
            .filter(|x| x.kind != Prefix)
            .map(|x| self.verdict(x, &item)))
        .at_most_maybe()
    }
}

impl Verdict {
    /// The shape itself is unknown, so the parts can only rule a match out.
    fn at_most_maybe(self) -> Self {
        if self == Never {
            Never
        } else {
            Maybe
        }
    }
}
