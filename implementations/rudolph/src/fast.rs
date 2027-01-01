//! Guarded native loops for the bundled Santa definitions.
//! Unsupported shapes use the compiled library
//! before any pull or effect, and only the reference break boundaries catch.
use super::*;
use native::Callback;
use nested::Reach;
use V::*;

#[derive(Clone, Copy, Debug)]
pub enum Transform {
    Map,
    Filter,
    FilterMap,
    Transform,
}

#[derive(Clone)]
pub enum StreamStep {
    User(V),
    View,
    Map(Transform, V),
    Flatten(V, V),
    Limit(Integer),
    Skip(Integer),
    Zip,
    Iterate(V, bool),
    Cycle(usize),
}

fn lazy(x: &V) -> bool {
    matches!(x, Lazy(_) | Range(..))
}
fn sequence(x: &V) -> bool {
    lazy(x) || matches!(x, List(_) | Set(_) | Str(_))
}

impl Transform {
    pub(super) fn apply(
        self,
        ctx: &mut Context,
        f: &Callback<1>,
        x: V,
        site: Site,
    ) -> R<Option<V>> {
        Ok(match self {
            Self::Map => Some(f.call(ctx, [x], site)?),
            Self::Filter => f.call(ctx, [x.clone()], site)?.truth().then_some(x),
            Self::FilterMap => match f.call(ctx, [x], site)? {
                Nil => None,
                y => Some(y),
            },
            Self::Transform => match f.call(ctx, [x], site)? {
                Nil => None,
                List(xs) if xs.len() == 1 => Some(xs.get(0).unwrap()),
                _ => return fail("Pattern"),
            },
        })
    }
}
impl StreamStep {
    /// The function that makes such a stream when the program calls it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::User(_) => "unfold",
            Self::View => "seq",
            Self::Map(Transform::Map, _) => "map",
            Self::Map(Transform::Filter, _) => "filter",
            Self::Map(Transform::FilterMap, _) => "filter_map",
            Self::Map(Transform::Transform, _) => "transform",
            Self::Flatten(..) => "flat_map",
            Self::Limit(_) => "limit",
            Self::Skip(_) => "skip",
            Self::Zip => "zip",
            Self::Iterate(..) => "iterate",
            Self::Cycle(_) => "cycle",
        }
    }
    // This method advances only the cloned continuation, never the source.
    pub fn advance(&mut self, ctx: &mut Context, seed: &mut V, site: Site) -> R<Option<V>> {
        match self {
            Self::User(f) => match ctx.invoke(f, [seed.clone()], site)? {
                Nil => Ok(None),
                List(pair) if pair.len() == 2 => {
                    *seed = pair.get(1).unwrap();
                    Ok(Some(pair.get(0).unwrap()))
                }
                _ => fail("Pattern"),
            },
            Self::View => ctx.pull(seed),
            Self::Map(kind, f) => {
                while let Some(x) = ctx.pull(seed)? {
                    if let Some(y) = kind.apply(ctx, &Callback::dynamic(f), x, site)? {
                        return Ok(Some(y));
                    }
                }
                Ok(None)
            }
            Self::Flatten(f, inner) => loop {
                if let Some(x) = ctx.pull(inner)? {
                    return Ok(Some(x));
                }
                let Some(v) = ctx.pull(seed)? else {
                    return Ok(None);
                };
                *inner = ctx.invoke(f, [v], site)?;
                if !matches!(inner, List(_) | Range(..) | Lazy(_)) {
                    return fail("Type");
                }
            },
            Self::Skip(n) => {
                // Discard the prefix only when the consumer demands a value.
                // Every continuation owns its remaining count and seed.
                while !n.is_zero() {
                    if ctx.pull(seed)?.is_none() {
                        return Ok(None);
                    }
                    *n -= 1;
                }
                ctx.pull(seed)
            }
            Self::Limit(n) => {
                if n.is_zero() {
                    return Ok(None);
                }
                *n -= 1;
                ctx.pull(seed)
            }
            Self::Zip => {
                let List(columns) = seed else { unreachable!() };
                // Zip seeds are lists of collections, never packed integers.
                let Items::Plain(columns) = columns else {
                    unreachable!()
                };
                let mut row = Items::empty();
                let complete = Rc::make_mut(columns)
                    .advance(|column| Ok(ctx.pull(column)?.map(|x| row.push_back(x))))?;
                Ok(complete.map(|()| List(row)))
            }
            Self::Iterate(f, started) => {
                if *started {
                    *seed = ctx.invoke(f, [seed.clone()], site)?
                }
                *started = true;
                Ok(Some(seed.clone()))
            }
            Self::Cycle(i) => {
                let List(xs) = seed else { unreachable!() };
                if xs.is_empty() {
                    return Ok(None);
                }
                let x = xs.get(*i).unwrap();
                *i = (*i + 1) % xs.len();
                Ok(Some(x))
            }
        }
    }
}

// A private consumer can advance an owned value directly. Public uncons
// and saved pattern remainders continue to return persistent tails.
impl Context {
    pub fn stream(&self, seed: V, step: StreamStep, site: Site) -> V {
        let mut reach = Reach::of([&seed]);
        match &step {
            StreamStep::User(f) | StreamStep::Map(_, f) | StreamStep::Iterate(f, _) => {
                reach.join(f)
            }
            StreamStep::Flatten(f, inner) => {
                reach.join(f);
                reach.join(inner);
            }
            StreamStep::View
            | StreamStep::Limit(_)
            | StreamStep::Skip(_)
            | StreamStep::Zip
            | StreamStep::Cycle(_) => (),
        }
        Lazy(Rc::new(Stream {
            seed,
            step,
            site,
            ended: false,
            prefix: Default::default(),
            owner: self.public.clone(),
            reach,
        }))
    }
    pub fn pull(&mut self, xs: &mut V) -> R<Option<V>> {
        match xs {
            List(xs) => Ok(xs.pop_front()),
            Set(xs) => Ok(Rc::make_mut(xs).pop_front().map(|p| p.0.clone())),
            Dict(xs) => Ok(Rc::make_mut(xs)
                .pop_front()
                .map(|p| list([p.0.clone(), p.1.clone()]))),
            Range(i, end, inclusive) => {
                let item = Int(i.clone());
                match end {
                    Some(b) if b == i => {
                        if !*inclusive {
                            return Ok(None);
                        }
                        *inclusive = false
                    }
                    Some(b) if b < i => *i -= 1,
                    _ => *i += 1,
                }
                Ok(Some(item))
            }
            Lazy(s) => {
                let tail = Rc::make_mut(s);
                self.pull_stream(tail)
            }
            _ => match self.probe(xs)? {
                Some((x, tail)) => {
                    *xs = tail;
                    Ok(Some(x))
                }
                None => Ok(None),
            },
        }
    }
    pub fn pull_stream(&mut self, tail: &mut Stream) -> R<Option<V>> {
        if let Some(v) = tail.prefix.pop_front() {
            return Ok(Some(v));
        }
        if tail.ended {
            return Ok(None);
        }
        self.descend(tail.site)?;
        let r = tail.step.advance(self, &mut tail.seed, tail.site);
        tail.reach.join(&tail.seed);
        if let StreamStep::Flatten(_, inner) = &tail.step {
            tail.reach.join(inner);
        }
        r.map_err(|e| self.delayed(e, tail))
    }
}

// Concrete collections can be enumerated by position. Enumeration of a
// Dictionary can request its values or its entries, as in the Santa source.
pub(super) struct Cursor {
    data: V,
    pos: usize,
    values: bool,
}
impl Cursor {
    pub(super) fn new(xs: &V, values: bool) -> Self {
        Self {
            data: xs.clone(),
            pos: 0,
            values,
        }
    }
    pub(super) fn next(&mut self, ctx: &mut Context) -> R<Option<V>> {
        let i = self.pos;
        Ok(match &self.data {
            Set(xs) => xs.next(&mut self.pos).map(|(k, _)| k.clone()),
            Dict(xs) => xs.next(&mut self.pos).map(|(k, v)| {
                if self.values {
                    v.clone()
                } else {
                    list([k.clone(), v.clone()])
                }
            }),
            List(xs) => {
                self.pos += 1;
                xs.get(i)
            }
            Str(t) => {
                self.pos += 1;
                (i < t.units()).then(|| t.slice(i..i + 1))
            }
            _ => return ctx.pull(&mut self.data),
        })
    }
}

fn push(out: &mut V, x: V) -> R<()> {
    match out {
        Dict(_) => {
            let List(pair) = x else {
                return fail("Pattern");
            };
            if pair.len() != 2 {
                return fail("Pattern");
            }
            pair.get(0).unwrap().hashable()?;
            out.put(pair.get(0).unwrap(), pair.get(1).unwrap());
            Ok(())
        }
        _ => out.push(x),
    }
}

impl Context {
    fn collect_into(&mut self, mut out: V, source: &V) -> R<V> {
        if matches!((&out,source), (List(t),List(_)) if t.is_empty())
            || matches!((&out,source), (Set(t),Set(_)) | (Dict(t),Dict(_)) if t.is_empty())
        {
            return Ok(source.clone());
        }
        if matches!(&out,List(xs) if xs.is_empty()) {
            if let Some(packed) = Items::integer_range(source, None) {
                return Ok(List(packed));
            }
        }
        if out.extend_collection(source) {
            return Ok(out);
        }
        let mut cur = Cursor::new(source, false);
        if let Str(t) = &out {
            let mut text = t.to_string();
            while let Some(x) = cur.next(self)? {
                match x {
                    Str(t) => text.push_str(&t),
                    _ => text.push_str(&x.text()),
                }
            }
            return Ok(string(text));
        }
        while let Some(x) = cur.next(self)? {
            push(&mut out, x)?;
        }
        Ok(out)
    }
    fn transform(&mut self, kind: Transform, f: &V, xs: &V, site: Site) -> R<V> {
        let fun = f.fun()?;
        if lazy(xs) {
            return Ok(self.stream(xs.clone(), StreamStep::Map(kind, f.clone()), site));
        }
        if let (Transform::Map, List(items)) = (kind, xs) {
            if self.row_fuel == 0
                && items.len() >= native::MAP_MIN_ITEMS
                && matches!(fun.target, Target::Builtin(_))
                && self.room() > 0
            {
                if let Some(result) = native::parallel_map(fun, items, parallel::pool()) {
                    return Ok(result);
                }
            }
        }
        if let List(items) = xs {
            if let Some(result) = self.row_pipeline(kind, f, items, site, rows::Terminal::Collect) {
                return Ok(result);
            }
        }
        let callback = Callback::new(f);
        if let Dict(entries) = xs {
            let mut out = Dict(Rc::default());
            for (k, v) in entries.iter() {
                if let Some(y) = kind.apply(self, &callback, v.clone(), site)? {
                    out.put(k.clone(), y)
                }
            }
            return Ok(out);
        }
        let mut out = if matches!(xs, Set(_)) {
            Set(Rc::default())
        } else {
            list([])
        };
        let mut cur = Cursor::new(xs, false);
        while let Some(x) = cur.next(self)? {
            if let Some(y) = kind.apply(self, &callback, x, site)? {
                out.push(y)?
            }
        }
        Ok(out)
    }
    // A side-effecting each must never replay. Check all eligibility before
    // the first callback and keep ordinary call boundaries for GC and errors.
    #[inline(never)]
    fn integer_each(&mut self, f: &V, xs: &V, site: Site) -> Option<R<V>> {
        let Range(start, Some(end), inclusive) = xs else {
            return None;
        };
        let mut i = start.to_i64()?;
        let last = end.to_i64()?;
        let fits = |x| (-(1i64 << 62)..(1i64 << 62)).contains(&x);
        if !fits(i) || !fits(last) || self.depth >= MAX_CALLS {
            return None;
        }
        let Fun(fun) = f else { return None };
        let Target::Closure {
            module,
            id,
            env,
            forward,
            slots,
            name,
            ..
        } = &fun.target
        else {
            return None;
        };
        if module.data.library || !module.data.functions[*id].direct_each {
            return None;
        }
        let step = if i <= last { 1 } else { -1 };
        if i == last && !inclusive {
            return Some(Ok(Nil));
        }
        let endpoint = if *inclusive { last } else { last - step };
        self.depth += 1;
        self.stack.push((name.clone(), site));
        let public = self.public.take();
        let mut frame = Frame::new(self, module.clone(), env.clone(), forward.clone(), site);
        frame.slots = slots.clone();
        let result = loop {
            let parent = frame.ctx.gc.enter(frame.ctx.next);
            let r = frame
                .visit_integer(*id, &mut i, endpoint)
                .map_err(|e| frame.ctx.anchor(e, site).seal());
            frame.ctx.gc.exit(parent, &mut frame.ctx.store, &r, None);
            match r {
                Err(Flow::Break(..)) => break Ok(Nil),
                Err(e) => break Err(e),
                _ => (),
            }
            if i == endpoint {
                break Ok(Nil);
            }
            i += step;
        };
        self.stack.pop();
        self.public = public;
        self.depth -= 1;
        Some(result)
    }
    fn reduction(&mut self, seed: Option<&V>, f: &V, xs: &V, each: bool, site: Site) -> R<V> {
        f.fun()?;
        if each {
            if let Some(result) = self.integer_each(f, xs, site) {
                return result;
            }
        }
        let mut cur = Cursor::new(xs, true);
        let callback = Callback::new(f);
        let result = (|| {
            let mut acc = match seed {
                Some(x) => x.clone(),
                None => cur.next(self)?.ok_or(Flow::Code("Empty"))?,
            };
            while let Some(x) = cur.next(self)? {
                if each {
                    self.invoke(f, [x], site)?;
                } else {
                    acc = callback.call(self, [acc, x], site)?;
                }
            }
            Ok(acc)
        })();
        match result {
            Err(Flow::Break(x, _)) => Ok(if each { Nil } else { x }),
            _ => result,
        }
    }
    fn aggregate(&mut self, name: &str, xs: &V) -> R<V> {
        if matches!(xs, Str(_)) {
            return fail("Type");
        }
        if let ("sum", Range(a, Some(b), inclusive)) = (name, xs) {
            // The number of terms times the sum of the first and last, halved.
            let step = Integer::from(if b < a { -1 } else { 1 });
            let count = &(b - a).abs() + &Integer::from(*inclusive as u8);
            let end = if *inclusive { b.clone() } else { b - &step };
            let twice = count.product(&(a + &end)).ok_or(Flow::Code("Resource"))?;
            return Ok(Int(&twice >> 1));
        }
        let mut cur = Cursor::new(xs, true);
        if name == "sum" {
            let mut sum = fusion::Sum::default();
            while let Some(x) = cur.next(self)? {
                sum.push(x)?
            }
            return sum.finish();
        }
        let Some(mut best) = cur.next(self)? else {
            return Ok(Nil);
        };
        while let Some(x) = cur.next(self)? {
            let cmp = x.order(&best)?;
            if (name == "min" && cmp.is_lt()) || (name == "max" && cmp.is_gt()) {
                best = x
            }
        }
        Ok(best)
    }

    // Deterministic bottom-up merge order, including the orientation of
    // comparator arguments and the shortcut once either run is exhausted.
    fn sorted(&mut self, f: &V, xs: &V, site: Site) -> R<V> {
        f.fun()?;
        let mut items = Vec::new();
        let mut cur = Cursor::new(xs, false);
        while let Some(x) = cur.next(self)? {
            items.push(x);
        }
        let callback = Callback::new(f);
        let mut width = 1;
        let mut out = Vec::with_capacity(items.len());
        while width < items.len() {
            for pair in items.chunks_mut(2 * width) {
                let (left, right) = pair.split_at_mut(width.min(pair.len()));
                let mut a = left.iter_mut().peekable();
                let mut b = right.iter_mut().peekable();
                while let (Some(l), Some(r)) = (a.peek(), b.peek()) {
                    let before = match callback.call(self, [(**r).clone(), (**l).clone()], site)? {
                        Bool(v) => v,
                        Int(n) => n.is_negative(),
                        _ => return fail("Type"),
                    };
                    let selected = if before { b.next() } else { a.next() };
                    out.push(std::mem::replace(selected.unwrap(), Nil));
                }
                for v in a.chain(b) {
                    out.push(std::mem::replace(v, Nil));
                }
            }
            std::mem::swap(&mut items, &mut out);
            out.clear();
            width *= 2;
        }
        Ok(list(items))
    }
    pub fn standard_fast(&mut self, name: &str, args: &mut [V], site: Site) -> R<Option<V>> {
        // Only move an argument after the final guard. An unhandled shape
        // must still reach the ordinary Santa body with its original args.
        let value = match (name, &*args) {
            ("uncons", [xs]) => self.probe(xs)?.map_or(Nil, |(x, tail)| list([x, tail])),
            ("join", [Str(sep), xs]) if sequence(xs) => {
                let mut text = String::new();
                let mut first = true;
                let mut cur = Cursor::new(xs, false);
                while let Some(x) = cur.next(self)? {
                    if !first {
                        text.push_str(sep);
                    }
                    first = false;
                    match x {
                        Str(t) => text.push_str(&t),
                        _ => text.push_str(&x.text()),
                    }
                }
                string(text)
            }
            ("replace", [Str(old), Str(new), Str(text)]) => {
                if old.is_empty() {
                    let mut out = new.to_string();
                    for unit in unicode::units(text) {
                        out.push_str(unit);
                        out.push_str(new);
                    }
                    string(out)
                } else {
                    string(text.replace(&**old, new))
                }
            }
            ("lines", [Str(text)]) => {
                let normalized = text.replace("\r\n", "\n");
                list(normalized.split_terminator('\n').map(string))
            }
            ("sort", [f, xs]) if sequence(xs) => self.sorted(f, xs, site)?,
            ("rotate", [Int(n), List(xs)]) => {
                if xs.is_empty() {
                    return Ok(Some(List(xs.clone())));
                }
                let pivot = xs.len() - n.mod_floor(&xs.len().into()).to_usize().unwrap();
                if pivot == xs.len() {
                    List(xs.clone())
                } else {
                    let mut right = xs.slice(pivot..xs.len());
                    right.extend(&xs.slice(0..pivot));
                    List(right)
                }
            }
            ("reverse", [Str(t)]) => {
                let mut out = String::with_capacity(t.len());
                for unit in unicode::units(t).into_iter().rev() {
                    out.push_str(unit);
                }
                string(out)
            }
            ("reverse", [List(xs)]) => list(xs.iter().rev()),
            ("skip" | "take", [Int(n), List(xs)]) if !n.is_negative() => {
                let k = n.to_usize().unwrap_or(usize::MAX).min(xs.len());
                list_slice(xs, if name == "skip" { k..xs.len() } else { 0..k })
            }
            ("skip" | "take", [Int(n), Str(t)]) if !n.is_negative() => {
                let k = n.to_usize().unwrap_or(usize::MAX).min(t.units());
                t.slice(if name == "skip" { k..t.units() } else { 0..k })
            }
            ("skip", [Int(n), Range(a, Some(b), inclusive)]) if !n.is_negative() => {
                // A fully consumed range ends at the original endpoint,
                // exclusive. An inclusive final item remains when n == span.
                let span = (b - a).abs();
                if n > &span {
                    Range(b.clone(), Some(b.clone()), false)
                } else {
                    Range(
                        if b < a { a - n } else { a + n },
                        Some(b.clone()),
                        *inclusive,
                    )
                }
            }
            ("skip", [Int(n), Range(a, None, _)]) if !n.is_negative() => {
                self.stream(Range(a + n, None, false), StreamStep::View, site)
            }
            ("skip", [Int(n), xs @ Lazy(_)]) if !n.is_negative() => {
                self.stream(xs.clone(), StreamStep::Skip(n.clone()), site)
            }
            ("skip", [Int(n), Set(xs)]) if !n.is_negative() => {
                let count = n.to_usize().unwrap_or(usize::MAX);
                if count >= xs.len() {
                    Set(Rc::default())
                } else {
                    let mut out = xs.clone();
                    for _ in 0..count {
                        Rc::make_mut(&mut out).pop_front();
                    }
                    Set(out)
                }
            }
            ("bit_and", [Int(a), Int(b)]) => Int(a & b),
            ("bit_or", [Int(a), Int(b)]) => Int(a | b),
            ("bit_xor", [Int(a), Int(b)]) => Int(a ^ b),
            ("bit_not", [Int(a)]) => Int(!a),
            ("bit_shift_right", [Int(a), Int(n)]) if !n.is_negative() => {
                if let Some(k) = n.to_usize() {
                    Int(a >> k)
                } else {
                    int(if a.is_negative() { -1 } else { 0 })
                }
            }
            ("bit_shift_left", [Int(a), Int(n)]) if !n.is_negative() => {
                Int(a.shifted(n).ok_or(Flow::Code("Resource"))?)
            }
            ("id", [x]) => x.clone(),
            ("number?", [x]) => Bool(x.numeric()),
            ("collection?", [x]) => Bool(matches!(x, List(_) | Set(_) | Dict(_) | Str(_))),
            ("sequence?", [x]) => Bool(sequence(x)),
            ("positional?", [x]) => Bool(lazy(x) || matches!(x, List(_))),
            ("abs", [Int(x)]) => Int(x.abs()),
            ("abs", [Dec(x)]) => Dec(x.abs()),
            ("signum", [x]) if x.numeric() => int(match x.order(&int(0))? {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }),
            ("vec_add", [List(xs), List(ys)]) => {
                if xs.len() != ys.len() {
                    return fail("Domain");
                }
                let mut out = Items::empty();
                for (x, y) in xs.iter().zip(ys.iter()) {
                    if !x.numeric() || !y.numeric() {
                        return fail("Type");
                    }
                    out.push_back(binary("+", &x, &y)?);
                }
                List(out)
            }
            ("last", [Set(xs)]) => xs.last().map_or(Nil, |pair| pair.0.clone()),
            ("last", [xs @ (Str(_) | List(_) | Range(_, Some(_), _))]) => self.get(xs, &int(-1))?,
            ("chunk", [Int(n), xs @ (List(_) | Str(_))]) if !n.is_negative() && !n.is_zero() => {
                let len = match xs {
                    List(v) => v.len(),
                    Str(s) => s.units(),
                    _ => unreachable!(),
                };
                let width = n.to_usize().unwrap_or(usize::MAX);
                list((0..len).step_by(width).map(|start| {
                    let r = start..start.saturating_add(width).min(len);
                    match xs {
                        List(v) => list_slice(v, r),
                        Str(s) => s.slice(r),
                        _ => unreachable!(),
                    }
                }))
            }
            ("min" | "max", [first, _, ..]) => {
                let mut best = first;
                for v in &args[1..] {
                    let cmp = v.order(best)?;
                    if (name == "min" && cmp.is_lt()) || (name == "max" && cmp.is_gt()) {
                        best = v
                    }
                }
                best.clone()
            }
            ("get", [k, xs]) => self.get(xs, k)?,
            ("size", [List(xs)]) => int(xs.len()),
            ("size", [Set(xs) | Dict(xs)]) => int(xs.len()),
            ("size", [Str(s)]) => int(s.units()),
            ("size", [Range(a, Some(b), inc)]) => Int(&(b - a).abs() + &Integer::from(*inc as u8)),
            ("lazy?", [x]) => Bool(lazy(x)),
            ("iterable?", [x]) => Bool(sequence(x) || matches!(x, Dict(_))),
            ("includes?" | "excludes?", [Range(a, b, inc), k]) => {
                let found = if let Int(i) = k {
                    match b {
                        None => i >= a,
                        Some(b) if b < a => i <= a && (i > b || *inc && i == b),
                        Some(b) => i >= a && (i < b || *inc && i == b),
                    }
                } else {
                    false
                };
                Bool(found == (name == "includes?"))
            }
            ("includes?" | "excludes?", [Set(xs) | Dict(xs), k]) => {
                k.hashable()?;
                Bool(xs.contains(k) == (name == "includes?"))
            }
            ("includes?" | "excludes?", [List(xs), k]) => {
                Bool(xs.contains(k) == (name == "includes?"))
            }
            ("includes?" | "excludes?", [Str(xs), Str(k)]) => {
                Bool(xs.contains(&**k) == (name == "includes?"))
            }
            ("keys", [Dict(xs)]) => list(xs.iter().map(|(k, _)| k.clone())),
            ("values", [Dict(xs)]) => list(xs.iter().map(|(_, v)| v.clone())),
            ("values", [xs]) if sequence(xs) => xs.clone(),
            ("push", [_, Set(_) | List(_) | Dict(_)]) => {
                let mut out = std::mem::replace(&mut args[1], Nil);
                push(&mut out, std::mem::replace(&mut args[0], Nil))?;
                out
            }
            ("update", [Int(i), f @ Fun(_), List(xs)]) => {
                let j = if i.is_negative() {
                    i + &xs.len().into()
                } else {
                    i.clone()
                };
                if j.is_negative() {
                    return fail("Domain");
                }
                let Some(j) = j.to_usize().filter(|&j| j < xs.len()) else {
                    return Ok(None);
                };
                let value = self.invoke(f, [xs.get(j).unwrap()], site)?;
                let List(mut out) = std::mem::replace(&mut args[2], Nil) else {
                    unreachable!()
                };
                out.set(j, value);
                List(out)
            }
            ("update", [k, Fun(_), Dict(d)]) => {
                k.hashable()?;
                let old = d.get(k).cloned().unwrap_or(Nil);
                let value = self.invoke(&args[1], [old], site)?;
                let mut out = std::mem::replace(&mut args[2], Nil);
                out.put(std::mem::replace(&mut args[0], Nil), value);
                out
            }
            ("assoc", [k, _, Dict(_)]) => {
                k.hashable()?;
                let mut out = std::mem::replace(&mut args[2], Nil);
                out.put(
                    std::mem::replace(&mut args[0], Nil),
                    std::mem::replace(&mut args[1], Nil),
                );
                out
            }
            ("assoc", [Int(i), _, List(xs)]) => {
                let j = if i.is_negative() {
                    i + &xs.len().into()
                } else {
                    i.clone()
                };
                if j.is_negative() {
                    return fail("Domain");
                }
                let Some(j) = j.to_usize().filter(|j| *j <= xs.len() + 16_777_216) else {
                    return Ok(None);
                };
                let List(mut out) = std::mem::replace(&mut args[2], Nil) else {
                    unreachable!()
                };
                let x = std::mem::replace(&mut args[1], Nil);
                if j < out.len() {
                    out.set(j, x);
                } else {
                    while out.len() < j {
                        out.push_back(Nil);
                    }
                    out.push_back(x);
                }
                List(out)
            }
            ("into", [target @ (List(_) | Set(_) | Dict(_) | Str(_)), source]) => {
                self.collect_into(target.clone(), source)?
            }
            ("seq", [xs]) if sequence(xs) || matches!(xs, Dict(_)) => {
                self.stream(xs.clone(), StreamStep::View, site)
            }
            ("limit", [Int(n), xs])
                if !n.is_negative() && (sequence(xs) || matches!(xs, Dict(_))) =>
            {
                self.stream(xs.clone(), StreamStep::Limit(n.clone()), site)
            }
            ("take", [Int(n), xs]) if !n.is_negative() && sequence(xs) && !matches!(xs, Str(_)) => {
                if let Some(packed) =
                    Items::integer_range(xs, Some(n.to_usize().unwrap_or(usize::MAX)))
                {
                    return Ok(Some(List(packed)));
                }
                let mut out = list([]);
                let mut left = n.clone();
                let mut cur = Cursor::new(xs, false);
                while !left.is_zero() {
                    let Some(x) = cur.next(self)? else { break };
                    out.push(x)?;
                    left -= 1;
                }
                out
            }
            ("map", [f, xs]) => self.transform(Transform::Map, f, xs, site)?,
            ("filter", [f, xs]) => self.transform(Transform::Filter, f, xs, site)?,
            ("filter_map", [f, xs]) => self.transform(Transform::FilterMap, f, xs, site)?,
            ("transform", [f, xs]) => self.transform(Transform::Transform, f, xs, site)?,
            ("flat_map", [f, xs]) => {
                f.fun()?;
                if lazy(xs) {
                    self.stream(xs.clone(), StreamStep::Flatten(f.clone(), list([])), site)
                } else {
                    let callback = Callback::new(f);
                    let mut outer = Cursor::new(xs, true);
                    let mut out = list([]);
                    while let Some(x) = outer.next(self)? {
                        let group = callback.call(self, [x], site)?;
                        if !matches!(group, List(_) | Lazy(_) | Range(..)) {
                            return fail("Type");
                        }
                        let mut inner = Cursor::new(&group, false);
                        while let Some(y) = inner.next(self)? {
                            out.push(y)?;
                        }
                    }
                    out
                }
            }
            ("zip", columns) if columns.iter().all(sequence) => {
                // Keep columns mutable behind a persistent seed even for short rows.
                let seed = List(Items::plain(columns.iter().cloned().collect()));
                let s = self.stream(seed, StreamStep::Zip, site);
                if columns.iter().any(lazy) {
                    s
                } else {
                    self.collect_into(list([]), &s)?
                }
            }
            ("iterate", [f, x]) => {
                f.fun()?;
                self.stream(x.clone(), StreamStep::Iterate(f.clone(), false), site)
            }
            ("cycle", [xs]) if sequence(xs) => {
                let items = if matches!(xs, List(_)) {
                    xs.clone()
                } else {
                    self.collect_into(list([]), xs)?
                };
                self.stream(items, StreamStep::Cycle(0), site)
            }
            ("fold", [seed, f, xs]) => self.reduction(Some(seed), f, xs, false, site)?,
            ("reduce", [f, xs]) => self.reduction(None, f, xs, false, site)?,
            ("each", [f, xs]) => self.reduction(Some(&Nil), f, xs, true, site)?,
            ("sum" | "min" | "max", [xs]) => self.aggregate(name, xs)?,
            ("count" | "find_map" | "find" | "any?" | "all?", [f, xs]) => {
                f.fun()?;
                if let ("count", List(items)) = (name, &*xs) {
                    if let Some(n) =
                        self.row_pipeline(Transform::Filter, f, items, site, rows::Terminal::Size)
                    {
                        return Ok(Some(n));
                    }
                }
                let mut cur = Cursor::new(xs, true);
                let callback = Callback::new(f);
                let mut n = Integer::zero();
                loop {
                    let Some(x) = cur.next(self)? else {
                        break match name {
                            "count" => Int(n),
                            "all?" => Bool(true),
                            "any?" => Bool(false),
                            _ => Nil,
                        };
                    };
                    let v = callback.call(self, [x.clone()], site)?;
                    match name {
                        "count" if v.truth() => n += 1,
                        "find" if v.truth() => break x,
                        "find_map" if !matches!(v, Nil) => break v,
                        "any?" if v.truth() => break Bool(true),
                        "all?" if !v.truth() => break Bool(false),
                        _ => {}
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
