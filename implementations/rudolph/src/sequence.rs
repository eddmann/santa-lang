//! A probe consumes no state in the original value. The continuation is
//! itself a value. Match may prepend a fixed prefix from a saved traversal.
use super::*;
use V::*;

#[derive(Clone)]
pub struct Stream {
    pub ended: bool,
    pub site: Site,
    pub seed: V,
    pub step: StreamStep,
    pub prefix: im_rc::Vector<V>,
    /// The library call whose Santa body made this stream.
    pub owner: Option<Rc<Rc<str>>>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        let step = std::mem::replace(&mut self.step, StreamStep::View);
        let seed = std::mem::replace(&mut self.seed, Nil);
        let prefix = std::mem::take(&mut self.prefix);
        nested::release(nested::Detached::Stream(seed, step, prefix));
    }
}
impl Stream {
    // Pulling an item replaces the seed in place, so nothing is recorded.
    pub fn reach(&self) -> nested::Reach {
        let step = match &self.step {
            StreamStep::User(f) | StreamStep::Map(_, f) | StreamStep::Iterate(f, _) => [f, &Nil],
            StreamStep::Flatten(f, x) => [f, x],
            StreamStep::View
            | StreamStep::Limit(_)
            | StreamStep::Skip(_)
            | StreamStep::Zip
            | StreamStep::Cycle(_) => [&Nil, &Nil],
        };
        nested::Reach::of(self.prefix.iter().chain(step).chain([&self.seed]))
    }
}
fn normalized(n: &Integer, i: &Integer) -> Integer {
    if i.is_negative() {
        n + i
    } else {
        i.clone()
    }
}
fn slice(n: usize, a: &Integer, b: &Option<Integer>, inc: bool) -> std::ops::Range<usize> {
    let n = Integer::from(n);
    let clip = |v: Integer| v.clamp(Integer::zero(), n.clone()).to_usize().unwrap();
    let lo = clip(normalized(&n, a));
    let hi = clip(b.as_ref().map_or_else(
        || n.clone(),
        |v| &normalized(&n, v) + &Integer::from(inc as u8),
    ));
    lo..hi.max(lo)
}
pub(super) fn list_slice(v: &Items, r: std::ops::Range<usize>) -> V {
    List(v.slice(r))
}
impl Context {
    pub fn probe(&mut self, xs: &V) -> R<Option<(V, V)>> {
        Ok(match xs {
            List(v) => {
                let mut tail = v.clone();
                tail.pop_front().map(|x| (x, List(tail)))
            }
            Set(v) => v.uncons().map(|(entry, tail)| (entry.0.clone(), Set(tail))),
            Dict(v) => v
                .uncons()
                .map(|(entry, tail)| (list([entry.0.clone(), entry.1.clone()]), Dict(tail))),
            Str(s) => (!s.is_empty()).then(|| (s.slice(0..1), s.slice(1..s.units()))),
            Range(a, b, c) => {
                let next = match b {
                    Some(end) if end == a && !*c => return Ok(None),
                    Some(end) if end == a => Range(a.clone(), b.clone(), false),
                    Some(end) if end < a => Range(a - &1.into(), b.clone(), *c),
                    _ => Range(a + &1.into(), b.clone(), *c),
                };
                Some((Int(a.clone()), next))
            }
            Lazy(s) => {
                let mut tail = (**s).clone();
                self.pull_stream(&mut tail)?
                    .map(|x| (x, Lazy(Rc::new(tail))))
            }
            _ => return fail("Type"),
        })
    }
    pub fn get(&mut self, xs: &V, k: &V) -> R<V> {
        match (xs, k) {
            (Dict(v), _) => {
                k.hashable()?;
                return Ok(v.get(k).cloned().unwrap_or(Nil));
            }
            (Set(v), _) => {
                k.hashable()?;
                return Ok(if v.contains(k) { k.clone() } else { Nil });
            }
            (List(v), Range(a, b, c)) => return Ok(list_slice(v, slice(v.len(), a, b, *c))),
            (Str(v), Range(a, b, c)) => {
                return Ok(v.slice(slice(v.units(), a, b, *c)));
            }
            _ => {}
        }
        let i = k.int()?;
        if matches!(xs, Lazy(_) | Range(_, None, _)) && i.is_negative() {
            // Keep just the suffix needed for the requested position.
            let width = (-i).to_usize().unwrap_or(usize::MAX);
            let mut data = std::collections::VecDeque::new();
            let mut cur = xs.clone();
            while let Some(x) = self.pull(&mut cur)? {
                if data.len() == width {
                    data.pop_front();
                }
                data.push_back(x);
            }
            return Ok(if data.len() == width {
                data.pop_front().unwrap()
            } else {
                Nil
            });
        }
        if let Lazy(_) = xs {
            let mut cur = xs.clone();
            let mut j = i.clone();
            while let Some(x) = self.pull(&mut cur)? {
                if j.is_zero() {
                    return Ok(x);
                }
                j -= 1;
            }
            return Ok(Nil);
        }
        match xs {
            Range(a, None, _) => Ok(Int(a + i)),
            Range(a, Some(b), inclusive) => {
                let n = &(b - a).abs() + &Integer::from(*inclusive as u8);
                let j = normalized(&n, i);
                if j.is_negative() || j >= n {
                    return Ok(Nil);
                }
                Ok(Int(if b < a { a - &j } else { a + &j }))
            }
            List(v) => {
                let index = if i.is_negative() {
                    (i + &v.len().into()).to_usize()
                } else {
                    i.to_usize()
                };
                Ok(index.and_then(|j| v.get(j)).unwrap_or(Nil))
            }
            Str(s) => {
                let len = s.units();
                Ok(normalized(&len.into(), i)
                    .to_usize()
                    .filter(|j| *j < len)
                    .map_or(Nil, |j| s.slice(j..j + 1)))
            }
            _ => fail("Type"),
        }
    }
}
