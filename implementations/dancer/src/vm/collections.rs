//! Guarded implementations for saturated standard library functions.
//! A guard must fall through *before* making any observations. Callbacks are
//! always dispatched normally, with private builder state in the root chain.
use super::pipeline::stream;
use super::*;
use crate::items::Items;
use num_integer::Integer;
use num_traits::{Signed, ToPrimitive, Zero};

fn failure(p: Pos) -> Error {
    Error::new("Type", p)
}

/// An edit owns its temporary. Rc::make_mut and the persistent container
/// separately enforce copy-on-write at the outer and inner levels.
fn assoc(mut xs: Value, k: Value, v: Value, p: Pos) -> Result<Value> {
    edit(&mut xs, k, v, p)?;
    Ok(xs)
}

// Validate the key and bounds before mutating anything. This operation
// cannot run user code, so the caller may lend it a live cell directly.
fn edit(xs: &mut Value, k: Value, v: Value, p: Pos) -> Result<()> {
    match xs {
        Dict(t) => {
            k.check_hash(p)?;
            Rc::make_mut(t).insert(k, v);
        }
        List(items) => {
            let Int(i) = k else { return Err(failure(p)) };
            let i = if i.is_negative() { i + items.len() } else { i };
            if i.is_negative() {
                return Err(Error::new("Domain", p));
            }
            let index = i.to_usize().ok_or_else(|| Error::new("Resource", p))?;
            if index
                .saturating_sub(items.len())
                .saturating_mul(std::mem::size_of::<Value>())
                > 256 << 20
            {
                return Err(Error::new("Resource", p));
            }
            let out = Rc::make_mut(items);
            if index < out.len() {
                out.set(index, v)
            } else {
                while out.len() < index {
                    out.push_back(Nil)
                }
                out.push_back(v)
            }
        }
        _ => return Err(failure(p)),
    }
    Ok(())
}

struct Builder {
    out: Value,
    text: Option<String>,
}
impl Trace for Builder {
    fn trace(&self, m: &mut Marker) {
        self.out.trace(m)
    }
}
impl Builder {
    fn new(target: Value, p: Pos) -> Result<Self> {
        let text = match &target {
            List(_) | Set(_) | Dict(_) => None,
            Str(s) => Some(s.to_string()),
            _ => return Err(failure(p)),
        };
        Ok(Self { out: target, text })
    }
    fn put(&mut self, x: Value, p: Pos) -> Result<()> {
        memory::need(0, p)?;
        match &mut self.out {
            Dict(t) => {
                let List(pair) = x else {
                    return Err(Error::new("Pattern", p));
                };
                if pair.len() != 2 {
                    return Err(Error::new("Pattern", p));
                }
                pair[0].check_hash(p)?;
                Rc::make_mut(t).insert(pair[0].clone(), pair[1].clone());
            }
            Str(_) => x.append_to(self.text.as_mut().unwrap(), p)?,
            _ => Vm::append(&mut self.out, x, p)?,
        }
        Ok(())
    }
    fn finish(self) -> Value {
        self.text.map_or(self.out, Value::string)
    }
}

fn membership(xs: &Value, key: &Value, p: Pos) -> Result<bool> {
    Ok(match xs {
        Set(t) | Dict(t) => {
            key.check_hash(p)?;
            t.contains(key)
        }
        Str(text) => text.contains(&**key.as_string(p)?),
        Range(r) => {
            if let Int(i) = key {
                match &r.end {
                    None => i >= &r.start,
                    Some(end) if end < &r.start => {
                        i <= &r.start && (i > end || r.inclusive && i == end)
                    }
                    Some(end) => i >= &r.start && (i < end || r.inclusive && i == end),
                }
            } else {
                false
            }
        }
        List(items) => items.iter().any(|x| x == key),
        _ => return Err(failure(p)),
    })
}

impl Vm<'_> {
    // A saturated call to the original assoc followed immediately by a
    // store can edit the cell in place if its value is still the same
    // object as the final argument. Other aliases still force a copy.
    pub(super) fn assign_assoc(
        &mut self,
        callee: &Value,
        args: &mut Slots,
        id: Id,
        p: Pos,
    ) -> Option<Result<Value>> {
        let Func(f) = callee else { return None };
        if !matches!(&f.target, Target::Code(proto, _, name) if proto.library && &**name == "assoc")
        {
            return None;
        }
        let [Some(_), Some(_), Some(input)] = args.as_slice() else {
            return None;
        };
        let current = self.store.cells[id].as_mut()?;
        match (&*current, input) {
            (List(a), List(b)) if Rc::ptr_eq(a, b) => (),
            (Dict(a), Dict(b)) if Rc::ptr_eq(a, b) => (),
            _ => return None,
        }
        args[2] = None;
        if self.stats {
            self.library_shortcuts += 1;
        }
        Some(
            edit(current, args[0].take().unwrap(), args[1].take().unwrap(), p)
                .map(|()| current.clone())
                .map_err(|e| e.blame("assoc", 0)),
        )
    }

    /// Returns None only for a pre-dispatch miss. In particular the list,
    /// set and dict bindings are partial applications of into.
    pub(super) fn specialized(
        &mut self,
        name: &str,
        args: &mut Slots,
        p: Pos,
        roots: &dyn Trace,
    ) -> Option<Result<Value>> {
        let a = args.first()?.as_ref()?;
        let b = args.get(1).and_then(Option::as_ref);
        match name {
            "uncons" => {
                return Some(self.probe(a, p, &(roots, a)).map(|step| match step {
                    None => Nil,
                    Some((x, xs)) => Value::list([x, xs]),
                }))
            }
            "size" => return stored_length(a).map(|n| Ok(Int(n))),
            "sum" => return Some(self.sum_items(args.pop().unwrap().unwrap(), p, roots)),
            "each" | "reduce" | "fold" | "find" | "find_map" | "any?" | "all?" | "count" => {
                return Some(self.reduce_items(name, args, p, roots))
            }
            "scan" if matches!(args[2].as_ref(), Some(List(_) | Set(_) | Dict(_) | Str(_))) => {
                return Some(self.reduce_items(name, args, p, roots))
            }
            "id" => return Some(Ok(args.pop()?.unwrap())),
            "update" if matches!(b, Some(Func(_))) => {
                let xs = args[2].as_ref()?;
                match (xs, a) {
                    (List(items), Int(i)) => {
                        if i.is_negative() && (i + items.len()).is_negative() {
                            return Some(Err(Error::new("Domain", p)));
                        }
                    }
                    (Dict(_), _) => (),
                    _ => return None,
                }
                let active = &(roots, &*args);
                let new = self
                    .index(xs, a, p, active)
                    .and_then(|old| self.apply(b.unwrap().clone(), vec![Some(old)], p, active));
                // Release the input slot before the copy-on-write edit.
                return Some(new.and_then(|value| {
                    assoc(args[2].take().unwrap(), args[0].take().unwrap(), value, p)
                }));
            }
            "get" => return Some(self.index(b?, a, p, &(roots, &*args))),
            "max" | "min" => {
                let source = if args.len() == 1 {
                    if matches!(a, Str(_)) {
                        return Some(Err(failure(p)));
                    }
                    args.pop()?.unwrap()
                } else {
                    Value::list(args.drain(..).flatten())
                };
                return Some(self.extreme(name == "max", source, p, roots));
            }
            "take" | "skip" if matches!(b, Some(List(_) | Str(_))) => {
                let Int(i) = a else { return None };
                if i.is_negative() {
                    return Some(Err(Error::new("Domain", p)));
                }
                let n = i.to_usize().unwrap_or(usize::MAX);
                let bounds = |len: usize| {
                    if name == "take" {
                        (0, n.min(len))
                    } else {
                        (n.min(len), len)
                    }
                };
                return Some(Ok(match b? {
                    List(xs) => {
                        let (from, to) = bounds(xs.len());
                        if (from, to) == (0, xs.len()) {
                            List(xs.clone())
                        } else {
                            List(Rc::new(xs.slice(from, to)))
                        }
                    }
                    Str(s) => {
                        let (from, to) = bounds(s.count());
                        Str(s.slice(from, to))
                    }
                    _ => unreachable!(),
                }));
            }
            "take" | "limit" | "skip" => {
                let Int(n) = a else { return None };
                let xs = b?;
                if !matches!(xs, Range(_) | Lazy(_) | List(_) | Set(_) | Str(_))
                    && !(name == "limit" && matches!(xs, Dict(_)))
                {
                    return None;
                }
                if n.is_negative() {
                    return Some(Err(Error::new("Domain", p)));
                }
                if name == "skip" {
                    if let Range(r) = xs {
                        if r.end.is_some() {
                            return Some(Ok(Range(Rc::new(if n >= &r.len().unwrap() {
                                value::RangeDesc {
                                    start: r.end.clone().unwrap(),
                                    end: r.end.clone(),
                                    inclusive: false,
                                }
                            } else {
                                let mut tail = (**r).clone();
                                if r.end.as_ref()? < &r.start {
                                    tail.start -= n
                                } else {
                                    tail.start += n
                                }
                                tail
                            }))));
                        }
                    }
                    if !matches!(xs, Range(_) | Lazy(_)) {
                        return None;
                    }
                    return Some(Ok(stream(xs.clone(), Pipeline::Skip(n.clone()), p)));
                }
                let limited = stream(xs.clone(), Pipeline::Limit(n.clone()), p);
                if name == "limit" {
                    return Some(Ok(limited));
                }
                return Some(self.construct(List(Rc::default()), limited, p, roots));
            }
            "last" => match a {
                List(xs) => {
                    return Some(Ok(xs
                        .len()
                        .checked_sub(1)
                        .and_then(|i| xs.get(i))
                        .cloned()
                        .unwrap_or(Nil)))
                }
                Set(t) => return Some(Ok(t.order.back().cloned().unwrap_or(Nil))),
                Range(r) if r.end.is_some() => return Some(Ok(r.nth(&(-1).into()))),
                _ => return None,
            },
            "iterate" if matches!(a, Func(_)) => {
                return Some(Ok(stream(
                    b?.clone(),
                    Pipeline::Iterate(true, a.clone()),
                    p,
                )))
            }
            "cycle" if matches!(a, List(_) | Set(_) | Str(_) | Range(_) | Lazy(_)) => {
                let source = args.pop()?.unwrap();
                return Some(
                    self.construct(List(Rc::default()), source, p, roots)
                        .map(|xs| stream(xs, Pipeline::Cycle(0), p)),
                );
            }
            "zip" => {
                if args
                    .iter()
                    .flatten()
                    .any(|x| !matches!(x, List(_) | Set(_) | Str(_) | Range(_) | Lazy(_)))
                {
                    return Some(Err(failure(p)));
                }
                let lazy = args
                    .iter()
                    .flatten()
                    .any(|x| matches!(x, Range(_) | Lazy(_)));
                let seq = stream(Nil, Pipeline::Zip(args.drain(..).flatten().collect()), p);
                return Some(if lazy {
                    Ok(seq)
                } else {
                    self.construct(List(Rc::default()), seq, p, roots)
                });
            }
            "flat_map" if matches!(a, Func(_)) => {
                let source = b?;
                if matches!(source, Range(_) | Lazy(_)) {
                    return Some(Ok(stream(
                        source.clone(),
                        Pipeline::FlatMap(a.clone(), List(Rc::default())),
                        p,
                    )));
                }
                if matches!(source, List(_) | Set(_) | Str(_) | Dict(_)) {
                    return Some(self.flat_map(a, source.clone(), p, &(roots, a)));
                }
                return None;
            }
            "map" | "filter" | "filter_map" | "transform"
                if matches!(a, Func(_)) && matches!(b, Some(Range(_) | Lazy(_))) =>
            {
                return Some(Ok(stream(
                    b?.clone(),
                    Pipeline::Transform(Transform::named(name), a.clone()),
                    p,
                )))
            }
            "includes?" | "excludes?" if !matches!(a, Lazy(_)) => {
                return Some(membership(a, b?, p).map(|hit| Bool(hit == (name == "includes?"))))
            }
            "keys" => {
                if let Dict(t) = a {
                    return Some(Ok(List(Rc::new(Items::General(t.order.clone())))));
                } else {
                    return None;
                }
            }
            "values" => {
                if let Dict(t) = a {
                    return Some(Ok(Value::list(t.order.iter().map(|k| t.get(k).unwrap()))));
                } else {
                    return None;
                }
            }
            "rotate" if matches!(b, Some(List(_))) => {
                let (Int(n), List(items)) = (a, b?) else {
                    return None;
                };
                if items.is_empty() {
                    return Some(Ok(List(items.clone())));
                }
                let offset = n.mod_floor(&BigInt::from(items.len())).to_usize().unwrap();
                if offset == 0 {
                    return Some(Ok(List(items.clone())));
                }
                let split = items.len() - offset;
                let mut tail = items.skip(split);
                let joined = tail.extend_from(&items.take(split), p);
                return Some(joined.map(|()| List(Rc::new(tail))));
            }
            "vec_add" => {
                let (List(xs), List(ys)) = (a, b?) else {
                    return None;
                };
                if xs.len() != ys.len() {
                    return Some(Err(Error::new("Domain", p)));
                }
                if let Err(e) = memory::need(xs.len() * size_of::<Value>(), p) {
                    return Some(Err(e));
                }
                return Some(
                    xs.iter()
                        .zip(ys.iter())
                        .map(|(x, y)| match (x, y) {
                            (Int(_) | Dec(_), Int(_) | Dec(_)) => x.binary("+", y, p),
                            _ => Err(failure(p)),
                        })
                        .collect::<Result<Items>>()
                        .map(|items| List(Rc::new(items))),
                );
            }
            "bit_not" => {
                if let Int(x) = a {
                    return Some(Ok(Int(!x)));
                } else {
                    return None;
                }
            }
            "bit_and" | "bit_or" | "bit_xor" | "bit_shift_right" | "bit_shift_left" => {
                let (Int(x), Int(y)) = (a, b?) else {
                    return None;
                };
                let v = match name {
                    "bit_and" => x & y,
                    "bit_or" => x | y,
                    "bit_xor" => x ^ y,
                    _ if y.is_negative() => return Some(Err(Error::new("Domain", p))),
                    _ if x.is_zero() => BigInt::zero(),
                    "bit_shift_right" => x >> y.to_usize().unwrap_or(usize::MAX),
                    _ => {
                        let Some(bits) = y.to_usize().filter(|&n| n < 1 << 31) else {
                            return Some(Err(Error::new("Resource", p)));
                        };
                        if let Err(e) = memory::need(bits / 8 + (x.bits() / 8) as usize, p) {
                            return Some(Err(e));
                        }
                        x << bits
                    }
                };
                return Some(Ok(Int(v)));
            }
            "replace" => {
                let (Str(old), Str(new), Str(s)) = (a, b?, args[2].as_ref()?) else {
                    return None;
                };
                // Each match can become a long text. Count them only if the
                // most there could be would not fit.
                let need =
                    |n: usize| memory::need(s.len().saturating_add(n.saturating_mul(new.len())), p);
                let fits = need(s.len() / old.len().max(1) + 1)
                    .or_else(|_| need(s.matches(&**old).count()));
                if let Err(e) = fits {
                    return Some(Err(e));
                }
                if !old.is_empty() {
                    return Some(Ok(Value::string(s.replace(&**old, new))));
                }
                let mut out = new.to_string();
                for i in 0..s.count() {
                    out.push_str(&s.slice(i, i + 1));
                    out.push_str(new)
                }
                return Some(Ok(Value::string(out)));
            }
            "map" | "filter" | "filter_map" | "transform"
                if matches!(b, Some(List(_) | Set(_) | Dict(_) | Str(_))) => {}
            "into" | "push" | "join" | "assoc" | "sort" => {}
            _ => return None,
        }
        let mut vals = args.drain(..).flatten();
        let first = vals.next().unwrap();
        let second = vals.next().unwrap();
        Some(match name {
            "into" => self.construct(first, second, p, roots),
            "assoc" => assoc(vals.next().unwrap(), first, second, p),
            "push" => Builder::new(second, p).and_then(|mut output| {
                output.put(first, p)?;
                Ok(output.finish())
            }),
            "join" => self.join(first, second, p, roots),
            "sort" => self.sort(first, second, p, roots),
            _ => self.transform(name, first, second, p, roots),
        })
    }
    fn construct(
        &mut self,
        mut dst: Value,
        src: Value,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Value> {
        match (&mut dst, &src) {
            (List(a), List(b)) => {
                if a.is_empty() {
                    return Ok(src);
                }
                Rc::make_mut(a).extend_from(b, p)?;
                return Ok(dst);
            }
            (List(a), Range(r)) if a.is_empty() => {
                if let (Some(start), Some(end), Some(count)) = (
                    r.start.to_i32(),
                    r.end.as_ref().and_then(ToPrimitive::to_i32),
                    r.len().and_then(|n| n.to_usize()),
                ) {
                    if (1024..=1 << 26).contains(&count) && start.min(end) > EMPTY {
                        memory::need(4 * count, p)?;
                        let step = if end < start { -1 } else { 1 };
                        let data = (0..count).map(|i| start + step * i as i32).collect();
                        return Ok(List(Rc::new(Items::packed(data))));
                    }
                }
            }
            (List(a), Set(t)) => {
                Rc::make_mut(a).extend_from(&Items::General(t.order.clone()), p)?;
                return Ok(dst);
            }
            (Set(a), Set(_)) if a.order.is_empty() => return Ok(src),
            (Dict(a), Dict(_)) if a.order.is_empty() => return Ok(src),
            _ => (),
        }
        let mut out = Builder::new(dst, p)?;
        match src {
            List(xs) => {
                for item in xs.iter() {
                    out.put(item.clone(), p)?
                }
            }
            Set(t) => {
                for key in &t.order {
                    out.put(key.clone(), p)?
                }
            }
            Dict(t) => {
                for key in &t.order {
                    out.put(Value::list([key.clone(), t.get(key).unwrap()]), p)?
                }
            }
            Str(s) => {
                for i in 0..s.count() {
                    out.put(Str(s.slice(i, i + 1)), p)?
                }
            }
            mut cursor => {
                while let Some((item, tail)) = self.probe(&cursor, p, &(roots, &out))? {
                    out.put(item, p)?;
                    cursor = tail;
                    if memory::due() {
                        self.reclaim(p, &(roots, &out, &cursor))?;
                    }
                }
            }
        }
        Ok(out.finish())
    }
    fn join(&mut self, sep: Value, src: Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        sep.as_string(p)?;
        if matches!(src, Dict(_)) {
            return Err(failure(p));
        }
        // Preserve the source definition's materialization boundary.
        let List(items) = self.construct(List(Rc::default()), src, p, roots)? else {
            unreachable!()
        };
        let mut text = String::new();
        for (i, x) in items.iter().enumerate() {
            if i != 0 {
                sep.append_to(&mut text, p)?
            }
            x.append_to(&mut text, p)?
        }
        Ok(Value::string(text))
    }
    fn transform(
        &mut self,
        name: &str,
        f: Value,
        src: Value,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Value> {
        f.function(p)?;
        let mut out = match src {
            Dict(_) => Dict(Rc::default()),
            Set(_) => Set(Rc::default()),
            _ => List(Rc::default()),
        };
        let kind = Transform::named(name);
        let mut emit = |key: Option<&Value>, x: &Value| -> Result<()> {
            let v = self.apply(
                f.clone(),
                vec![Some(x.clone())],
                p,
                &(roots, &f, (&src, &out)),
            )?;
            let Some(value) = kind.item(x, v, p)? else {
                return Ok(());
            };
            if let Dict(t) = &mut out {
                Rc::make_mut(t).insert(key.unwrap().clone(), value)
            } else {
                Self::append(&mut out, value, p)?
            }
            Ok(())
        };
        match &src {
            Dict(t) => {
                for k in &t.order {
                    emit(Some(k), &t.get(k).unwrap())?
                }
            }
            Set(t) => {
                for k in &t.order {
                    emit(None, k)?
                }
            }
            List(xs) => {
                for x in xs.iter() {
                    emit(None, x)?
                }
            }
            Str(s) => {
                for i in 0..s.count() {
                    emit(None, &Str(s.slice(i, i + 1)))?
                }
            }
            _ => unreachable!(),
        }
        Ok(out)
    }

    // Bottom-up stable pairwise merge. The right head is always the
    // comparator's first argument, even for the last incomplete run.
    fn sort(&mut self, f: Value, src: Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        f.function(p)?;
        if matches!(src, Dict(_)) {
            return Err(failure(p));
        }
        let List(xs) = self.construct(List(Rc::default()), src, p, &(roots, &f))? else {
            unreachable!()
        };
        if xs.len() < 2 {
            return Ok(List(xs));
        }
        memory::need(2 * xs.len() * size_of::<Value>(), p)?;
        let mut a: Vec<_> = xs.iter().cloned().collect();
        drop(xs);
        let n = a.len();
        let mut b = Vec::with_capacity(n);
        let mut width = 1;
        while width < n {
            for start in (0..n).step_by(width * 2) {
                let mid = n.min(start + width);
                let end = n.min(mid + width);
                let (mut left, mut right) = (start, mid);
                while left < mid || right < end {
                    let take_right = if left == mid {
                        true
                    } else if right == end {
                        false
                    } else {
                        match self.apply(
                            f.clone(),
                            vec![Some(a[right].clone()), Some(a[left].clone())],
                            p,
                            &(roots, &f, (&a, &b)),
                        )? {
                            Bool(answer) => answer,
                            Int(answer) => answer.is_negative(),
                            _ => return Err(failure(p)),
                        }
                    };
                    let pos = if take_right { &mut right } else { &mut left };
                    b.push(std::mem::take(&mut a[*pos]));
                    *pos += 1;
                }
            }
            std::mem::swap(&mut a, &mut b);
            b.clear();
            width *= 2;
        }
        Ok(Value::list(a))
    }
}

// One local cursor per eager reduction. The source is retained only while
// needed. A lazy cursor advances to the saved continuation on each pull.
struct Cursor {
    source: Value,
    pos: usize,
}
impl Cursor {
    fn next(&mut self, vm: &mut Vm, p: Pos, roots: &dyn Trace) -> Result<Option<Value>> {
        let i = self.pos;
        let value = match &self.source {
            Range(range) if i != usize::MAX => {
                let descending = range.end.as_ref().is_some_and(|e| e < &range.start);
                let x = if descending {
                    &range.start - i
                } else {
                    &range.start + i
                };
                if let Some(end) = range.end.as_ref() {
                    if (&x == end && !range.inclusive)
                        || if descending { &x < end } else { &x > end }
                    {
                        return Ok(None);
                    }
                }
                Some(Int(x))
            }
            Range(range) => {
                self.source = Range(Rc::new(range.advance(i)));
                self.pos = 0;
                return self.next(vm, p, roots);
            }
            List(xs) => xs.get(i).cloned(),
            Set(t) => t.order.get(i).cloned(),
            Dict(t) => t.order.get(i).map(|key| t.get(key).unwrap()),
            Str(s) => (i < s.count()).then(|| Str(s.slice(i, i + 1))),
            _ => {
                let Some((x, tail)) = vm.probe(&self.source, p, roots)? else {
                    return Ok(None);
                };
                self.source = tail;
                return Ok(Some(x));
            }
        };
        self.pos += 1;
        Ok(value)
    }
}
impl Vm<'_> {
    fn reduce_items(
        &mut self,
        name: &str,
        args: &mut Slots,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Value> {
        let mut cursor = Cursor {
            source: args.pop().unwrap().unwrap(),
            pos: 0,
        };
        let f = args.pop().unwrap().unwrap();
        f.function(p)?;
        let mut acc = args.pop().flatten();
        if matches!(name, "each" | "fold") {
            if let Some(value) = self.numeric_range(&cursor.source, &f, acc.as_ref()) {
                return Ok(value);
            }
        }
        let roots = &(roots, &f);
        let mut history = Vec::new();
        if name == "scan" {
            history.push(acc.as_ref().unwrap().clone())
        }
        let mut count = BigInt::zero();
        let result: Result<Value> = (|| {
            while let Some(x) = cursor.next(self, p, &(roots, &history, &acc))? {
                let active = &(roots, &history, &cursor.source);
                match name {
                    "reduce" if acc.is_none() => acc = Some(x),
                    "fold" | "reduce" | "scan" => {
                        let new = self.apply(f.clone(), vec![acc.take(), Some(x)], p, active)?;
                        if name == "scan" {
                            history.push(new.clone())
                        }
                        acc = Some(new)
                    }
                    _ => {
                        let answer =
                            self.apply(f.clone(), vec![Some(x.clone())], p, &(active, &x))?;
                        match name {
                            "find_map" if !matches!(answer, Nil) => return Ok(answer),
                            "find" if answer.truth() => return Ok(x),
                            "any?" if answer.truth() => return Ok(Bool(true)),
                            "all?" if !answer.truth() => return Ok(Bool(false)),
                            "count" if answer.truth() => count += 1,
                            _ => (),
                        }
                    }
                }
            }
            Ok(match name {
                "fold" | "reduce" => acc.ok_or_else(|| Error::new("Empty", p))?,
                "scan" => Value::list(history),
                "any?" => Bool(false),
                "all?" => Bool(true),
                "count" => Int(count),
                _ => Nil,
            })
        })();
        match result {
            Err(mut err) if matches!(name, "fold" | "reduce" | "scan" | "each") => {
                if let Some(v) = err.payload.take() {
                    Ok(if name == "each" { Nil } else { v })
                } else {
                    Err(err)
                }
            }
            other => other,
        }
    }
    fn extreme(&mut self, max: bool, source: Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        let mut cursor = Cursor { source, pos: 0 };
        let Some(mut best) = cursor.next(self, p, roots)? else {
            return Ok(Nil);
        };
        while let Some(x) = cursor.next(self, p, &(roots, &best))? {
            let cmp = x.order(&best, p)?;
            if if max { cmp.is_gt() } else { cmp.is_lt() } {
                best = x
            }
        }
        Ok(best)
    }
    fn flat_map(&mut self, f: &Value, source: Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        let mut cursor = Cursor { source, pos: 0 };
        let mut out = List(Rc::default());
        while let Some(x) = cursor.next(self, p, &(roots, &out))? {
            let active = &(roots, &cursor.source);
            let group = self.apply(f.clone(), vec![Some(x)], p, &(active, &out))?;
            if !matches!(group, List(_) | Lazy(_) | Range(_)) {
                return Err(failure(p));
            }
            out = self.construct(out, group, p, active)?;
        }
        Ok(out)
    }
    fn sum_items(&mut self, source: Value, p: Pos, roots: &dyn Trace) -> Result<Value> {
        if let List(xs) = &source {
            if let Some(total) = xs.integer_sum() {
                return Ok(Int(total));
            }
        }
        if let Range(r) = &source {
            if let Some(n) = r.len() {
                if n.is_zero() {
                    return Ok(Int(n));
                }
                let Int(last) = r.nth(&(-1).into()) else {
                    unreachable!()
                };
                return Ok(Int((&r.start + last) * n / 2));
            }
        }
        if matches!(source, Str(_)) {
            return Err(failure(p));
        }
        let mut cursor = Cursor { source, pos: 0 };
        let mut items = vec![];
        let mut decimal = false;
        while let Some(item) = cursor.next(self, p, roots)? {
            match item {
                Dec(_) => decimal = true,
                Int(_) => (),
                _ => return Err(failure(p)),
            }
            items.push(item);
            if memory::due() {
                self.reclaim(p, &(roots, &cursor.source))?;
            }
        }
        if !decimal {
            let mut sum = BigInt::zero();
            for item in items {
                let Int(i) = item else { unreachable!() };
                sum += i
            }
            Ok(Int(sum))
        } else {
            items
                .into_iter()
                .try_fold(Dec(0.), |sum, item| sum.binary("+", &item, p))
        }
    }
}
