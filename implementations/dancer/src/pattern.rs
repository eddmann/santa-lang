//! Traversal is a single probe of a persistent value. Only match keeps an
//! observation tree, keyed by absolute position or field along each path.
use super::{
    syntax::{Pattern, P},
    value::*,
    vm::{Marker, Trace, Vm},
    *,
};
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use Value::*;

type Bindings = Vec<(Name, Value)>;

/// Conditional probes can fail normally. A required bind instead reports
/// the first failing subpattern, or its public call site in library code.
#[derive(Clone, Copy)]
pub enum PatternMode {
    Bind { origin: Option<Pos> },
    IfLet,
    Match,
}

impl PatternMode {
    fn mismatch(self, pat: &Pattern, x: &Value) -> Result<bool> {
        match self {
            Self::Bind { origin } => {
                let (code, tag) = match &pat.1 {
                    P::Tag(tag, _) => ("Type", &**tag),
                    P::Dict(..) => ("Pattern", "Dictionary"),
                    _ => ("Pattern", "List"),
                };
                let error = Error::new(code, origin.unwrap_or(pat.0));
                Err(error.because(message::expected(tag, x)))
            }
            Self::IfLet | Self::Match => Ok(false),
        }
    }
}

#[derive(Default)]
pub struct Observations {
    saved: Vec<Value>,
    tail: Option<Value>,
    end: bool,
    positions: HashMap<usize, Observations>,
    fields: HashMap<Name, Observations>,
}
impl Trace for Observations {
    fn trace(&self, m: &mut Marker) {
        self.saved.trace(m);
        self.tail.trace(m);
        self.positions.trace(m);
        self.fields.trace(m);
    }
}
fn bounds(n: usize, r: &value::RangeDesc) -> (usize, usize) {
    let clip = |x: &BigInt, closed: bool| {
        let pos = if x.is_negative() { x + n } else { x.clone() } + u8::from(closed);
        if pos.is_negative() {
            0
        } else {
            pos.to_usize().unwrap_or(n).min(n)
        }
    };
    let start = clip(&r.start, false);
    let end = r.end.as_ref().map_or(n, |x| clip(x, r.inclusive));
    (start, start.max(end))
}
fn normalize(i: &BigInt, n: usize) -> Option<usize> {
    if i.is_negative() {
        (i + n).to_usize()
    } else {
        i.to_usize()
    }
    .filter(|&k| k < n)
}

impl Vm<'_> {
    /// A sequence can outlive the call that made it. A failure is then able to
    /// name the function only. Within the call its arguments are still known.
    fn deferred(&self, e: Error, name: &str, origin: Pos, site: Pos) -> Error {
        let running = self.public.as_ref().is_some_and(|(_, at)| *at == origin);
        if running || origin == site {
            e
        } else {
            e.blame(name, 0).settle()
        }
    }
    pub fn probe(
        &mut self,
        v: &Value,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Option<(Value, Value)>> {
        let mut v = v;
        // What a match has replayed in full leaves an empty layer behind, and
        // the next match can put another one on top.
        while let Lazy(s) = v {
            let Stream::Replay(items, Some(tail)) = &**s else {
                break;
            };
            if !items.is_empty() {
                break;
            }
            v = tail;
        }
        Ok(Some(match v {
            List(xs) => {
                let Some(first) = xs.front() else {
                    return Ok(None);
                };
                (first.clone(), List(Rc::new(xs.skip(1))))
            }
            Str(s) => {
                if s.is_empty() {
                    return Ok(None);
                }
                (Str(s.slice(0, 1)), Str(s.slice(1, s.count())))
            }
            Dict(t) | Set(t) => {
                let Some(k) = t.order.front() else {
                    return Ok(None);
                };
                let mut tail = (**t).clone();
                tail.remove_first();
                if matches!(v, Set(_)) {
                    (k.clone(), Set(Rc::new(tail)))
                } else {
                    (
                        Value::list([k.clone(), t.get(k).unwrap()]),
                        Dict(Rc::new(tail)),
                    )
                }
            }
            Range(r) => {
                if !r.inclusive && r.end.as_ref() == Some(&r.start) {
                    return Ok(None);
                }
                (Int(r.start.clone()), Range(Rc::new(r.advance(1))))
            }
            Lazy(s) => match &**s {
                Stream::Pipeline(source, op, origin) => {
                    return self
                        .nested(*origin, |vm| vm.next_item(source, op, *origin, &(roots, v)))
                        .map_err(|e| self.deferred(e, op.name(), *origin, p))
                }
                Stream::Unfold(seed, f, origin, name) => {
                    let maker = name.as_deref().unwrap_or("unfold");
                    let val = self
                        .apply(f.clone(), vec![Some(seed.clone())], *origin, &(roots, v))
                        .map_err(|e| self.deferred(e, maker, *origin, p))?;
                    match val {
                        Nil => return Ok(None),
                        List(xs) if xs.len() == 2 => {
                            let (state, f, name) = (xs[1].clone(), f.clone(), name.clone());
                            let tail = Stream::Unfold(state, f, *origin, name);
                            (xs[0].clone(), Lazy(Rc::new(tail)))
                        }
                        _ => {
                            let error = Error::new("Pattern", *origin);
                            return Err(self.deferred(error, maker, *origin, p));
                        }
                    }
                }
                Stream::Replay(items, tail) => {
                    let Some(first) = items.front() else {
                        return Ok(None);
                    };
                    let rest = Stream::Replay(items.skip(1), tail.clone());
                    (first.clone(), Lazy(Rc::new(rest)))
                }
            },
            _ => return Err(Error::new("Type", p)),
        }))
    }
    pub fn index(&mut self, v: &Value, k: &Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        Ok(match (v, k) {
            (Dict(t), key) => {
                key.check_hash(p)?;
                t.get(key).unwrap_or(Nil)
            }
            (Set(t), key) => {
                key.check_hash(p)?;
                if t.contains(key) {
                    key.clone()
                } else {
                    Nil
                }
            }
            (List(xs), Range(r)) => {
                let (a, b) = bounds(xs.len(), r);
                List(Rc::new(xs.slice(a, b)))
            }
            (Str(s), Range(r)) => {
                let (a, b) = bounds(s.count(), r);
                Str(s.slice(a, b))
            }
            (List(xs), Int(i)) => normalize(i, xs.len()).map_or(Nil, |idx| xs[idx].clone()),
            (Str(s), Int(i)) => {
                normalize(i, s.count()).map_or(Nil, |idx| Str(s.slice(idx, idx + 1)))
            }
            (Range(r), Int(i)) if r.end.is_some() || !i.is_negative() => r.nth(i),
            (Range(_) | Lazy(_), Int(i)) => {
                let mut source = v.clone();
                if i.is_negative() {
                    let mut window = VecDeque::new();
                    let len = (-i).to_usize().unwrap_or(usize::MAX);
                    while let Some((item, tail)) = self.probe(&source, p, &(roots, &window))? {
                        if window.len() == len {
                            window.pop_front();
                        }
                        window.push_back(item);
                        source = tail;
                        if memory::due() {
                            self.reclaim(p, &(roots, &window, &source))?;
                        }
                    }
                    if window.len() == len {
                        window.pop_front().unwrap()
                    } else {
                        Nil
                    }
                } else {
                    let mut left = i.clone();
                    while let Some((item, tail)) = self.probe(&source, p, roots)? {
                        if left.is_zero() {
                            return Ok(item);
                        }
                        left -= 1;
                        source = tail;
                    }
                    Nil
                }
            }
            _ => {
                let text = format!(
                    "Cannot look up {} in {}.",
                    message::kind(k),
                    message::kind(v)
                );
                return Err(Error::new("Type", p).because(text));
            }
        })
    }
    pub fn decompose(
        &mut self,
        pat: &Pattern,
        v: &Value,
        obs: &mut Observations,
        mode: PatternMode,
        current: &Cell<Pos>,
        roots: &dyn Trace,
    ) -> Result<Option<Bindings>> {
        let mut bindings = vec![];
        Ok(self
            .test(pat, v, obs, mode, current, &mut bindings, roots)?
            .then_some(bindings))
    }
    fn position(
        &mut self,
        sub: &Pattern,
        x: &Value,
        obs: &mut Observations,
        i: usize,
        mode: PatternMode,
        current: &Cell<Pos>,
        out: &mut Bindings,
        roots: &dyn Trace,
    ) -> Result<bool> {
        if matches!(sub.1, P::Wild) {
            return Ok(true);
        }
        if let P::Name(name) = &sub.1 {
            out.push((name.clone(), x.clone()));
            return Ok(true);
        }
        let mut child = obs.positions.remove(&i).unwrap_or_default();
        let roots = &(roots, &*obs);
        let ok = self.nested(current.get(), |vm| {
            vm.test(sub, x, &mut child, mode, current, out, roots)
        })?;
        if matches!(mode, PatternMode::Match) && child.has_data() {
            obs.positions.insert(i, child);
        }
        Ok(ok)
    }
    fn test(
        &mut self,
        pat: &Pattern,
        v: &Value,
        obs: &mut Observations,
        mode: PatternMode,
        current: &Cell<Pos>,
        out: &mut Bindings,
        roots: &dyn Trace,
    ) -> Result<bool> {
        let m = matches!(mode, PatternMode::Match);
        Ok(match &pat.1 {
            P::Wild => true,
            P::Name(n) => {
                out.push((n.clone(), v.clone()));
                true
            }
            P::Lit(x) => x == v,
            P::Interval(a, b, inc) => {
                let Int(x) = v else { return Ok(false) };
                match b {
                    None => x >= a,
                    Some(b) if b >= a => x >= a && (x < b || *inc && x == b),
                    Some(b) => x <= a && (x > b || *inc && x == b),
                }
            }
            P::Tag(t, sub) => {
                if v.tag() != &**t {
                    return mode.mismatch(pat, v);
                }
                self.nested(current.get(), |vm| {
                    vm.test(sub, v, obs, mode, current, out, roots)
                })?
            }
            P::Dict(fields, rest) => {
                let Dict(t) = v else {
                    return mode.mismatch(pat, v);
                };
                for (key, sub) in fields {
                    let item = t.data.get(&Value::string(&**key));
                    if item.is_none() && m {
                        return Ok(false);
                    }
                    let mut child = obs.fields.remove(key).unwrap_or_default();
                    let item = item.unwrap_or(&Nil);
                    let roots = &(roots, &*obs);
                    let ok = self.nested(current.get(), |vm| {
                        vm.test(sub, item, &mut child, mode, current, out, roots)
                    })?;
                    if m && child.has_data() {
                        obs.fields.insert(key.clone(), child);
                    }
                    if !ok {
                        return Ok(false);
                    }
                }
                if let Some(n) = rest.as_ref().filter(|s| &***s != "_") {
                    let mut tail = Table::default();
                    for k in &t.order {
                        if !matches!(k,Str(s) if fields.iter().any(|(name,_)|**name==**s)) {
                            tail.insert(k.clone(), t.get(k).unwrap())
                        }
                    }
                    out.push((n.clone(), Dict(Rc::new(tail))))
                }
                true
            }
            P::List(items, rest) => {
                if !matches!(v, List(_) | Range(_) | Lazy(_)) {
                    return mode.mismatch(pat, v);
                }
                if let List(xs) = v {
                    if m && (items.len() > xs.len() || rest.is_none() && items.len() != xs.len()) {
                        return Ok(false);
                    }
                }
                let before = rest.as_ref().map_or(items.len(), |r| r.0);
                for (i, sub) in items[..before].iter().enumerate() {
                    let x = obs.item(self, v, i, pat.0, current, &(roots, &*out))?;
                    if m && x.is_none() {
                        return Ok(false);
                    }
                    if !self.position(sub, &x.unwrap_or(Nil), obs, i, mode, current, out, roots)? {
                        return Ok(false);
                    }
                }
                let Some((_, n)) = rest else {
                    return Ok(!m
                        || obs
                            .item(self, v, before, pat.0, current, &(roots, &*out))?
                            .is_none());
                };
                let suffix = items.len() - before;
                if suffix == 0 {
                    if &**n != "_" {
                        let tail = match v {
                            List(xs) => List(Rc::new(xs.skip(before.min(xs.len())))),
                            Range(r) => Range(Rc::new(r.advance(before))),
                            Lazy(_) => obs.capture(v, before),
                            _ => unreachable!(),
                        };
                        out.push((n.clone(), tail))
                    }
                } else {
                    let size = if let List(xs) = v {
                        xs.len()
                    } else {
                        while obs
                            .item(self, v, obs.saved.len(), pat.0, current, &(roots, &*out))?
                            .is_some()
                        {}
                        obs.saved.len()
                    };
                    if m && size < items.len() {
                        return Ok(false);
                    }
                    if &**n != "_" {
                        let end = size.saturating_sub(suffix);
                        let middle = if let List(xs) = v {
                            List(Rc::new(
                                xs.skip(before.min(size)).take(end.saturating_sub(before)),
                            ))
                        } else {
                            Value::list(obs.saved[before.min(end)..end].iter().cloned())
                        };
                        out.push((n.clone(), middle));
                    }
                    for (j, sub) in items[before..].iter().enumerate() {
                        let i = size.checked_sub(suffix - j).filter(|&i| i >= before);
                        let x = if let Some(i) = i {
                            obs.item(self, v, i, pat.0, current, &(roots, &*out))?
                                .unwrap_or(Nil)
                        } else {
                            Nil
                        };
                        if !self.position(
                            sub,
                            &x,
                            obs,
                            i.unwrap_or(size + j),
                            mode,
                            current,
                            out,
                            roots,
                        )? {
                            return Ok(false);
                        }
                    }
                }
                true
            }
        })
    }
}
impl Observations {
    pub fn has_data(&self) -> bool {
        self.end || !self.saved.is_empty() || !self.fields.is_empty() || !self.positions.is_empty()
    }
    fn item(
        &mut self,
        vm: &mut Vm,
        v: &Value,
        i: usize,
        site: Pos,
        current: &Cell<Pos>,
        roots: &dyn Trace,
    ) -> Result<Option<Value>> {
        if let List(xs) = v {
            return Ok(xs.get(i).cloned());
        }
        while i >= self.saved.len() && !self.end {
            // The callback is entered by this list pattern, even when
            // it is nested under another pattern or a conditional.
            current.set(site);
            if let Some((item, tail)) =
                vm.probe(self.tail.as_ref().unwrap_or(v), site, &(roots, &*self, v))?
            {
                self.saved.push(item);
                self.tail = Some(tail);
                if memory::due() {
                    vm.reclaim(site, &(roots, &*self, v))?;
                }
            } else {
                self.end = true
            }
        }
        Ok(self.saved.get(i).cloned())
    }
    fn capture(&self, v: &Value, before: usize) -> Value {
        let rest = &self.saved[before.min(self.saved.len())..];
        let after = self.tail.as_ref().unwrap_or(v);
        if rest.is_empty() && !self.end {
            let Lazy(s) = after else { unreachable!() };
            return Lazy(Rc::new((**s).clone()));
        }
        Lazy(Rc::new(Stream::Replay(
            rest.iter().cloned().collect(),
            (!self.end).then(|| after.clone()),
        )))
    }
}
