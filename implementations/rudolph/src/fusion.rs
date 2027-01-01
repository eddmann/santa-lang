//! Fused eager producers. The terminal has no user callbacks. Its errors
//! are deferred until the producer succeeds, including all remaining effects.
use super::*;
use fast::{Cursor, Transform};
use V::*;

#[derive(Default)]
pub(super) struct Sum {
    exact: Integer,
    floating: Option<R<V>>,
    decimal: bool,
}
impl Sum {
    pub fn push(&mut self, x: V) -> R<()> {
        if !x.numeric() {
            return fail("Type");
        }
        // A late Decimal changes the rounding of the entire prefix. Start
        // the parallel sum before the first potentially inexact addition.
        self.decimal |= matches!(x, Dec(_));
        if self.floating.is_none()
            && (self.decimal || self.exact.bits() > 52 || matches!(&x,Int(n) if n.bits()>52))
        {
            self.floating = Some(Ok(Dec(self.exact.to_f64().unwrap())));
        }
        if let Some(total) = self.floating.take() {
            self.floating = Some(total.and_then(|v| binary("+", &v, &x)));
        }
        if !self.decimal {
            if let Int(n) = x {
                self.exact += n
            }
        }
        Ok(())
    }
    pub fn finish(self) -> R<V> {
        if self.decimal {
            self.floating.unwrap()
        } else {
            Ok(Int(self.exact))
        }
    }
}
enum Sink {
    Sum(Sum),
    Size(usize),
    Best(bool, Option<V>),
    Failed(Flow),
}
impl Sink {
    fn push(&mut self, x: V) {
        let result = match self {
            Self::Sum(total) => total.push(x),
            Self::Size(n) => {
                *n += 1;
                Ok(())
            }
            Self::Best(max, best) => match best {
                None => {
                    *best = Some(x);
                    Ok(())
                }
                Some(v) => x.order(v).map(|ord| {
                    if if *max { ord.is_gt() } else { ord.is_lt() } {
                        *v = x
                    }
                }),
            },
            Self::Failed(_) => return,
        };
        if let Err(error) = result {
            *self = Self::Failed(error)
        }
    }
    fn finish(self) -> R<V> {
        match self {
            Self::Sum(total) => total.finish(),
            Self::Size(n) => Ok(int(n)),
            Self::Best(_, best) => Ok(best.unwrap_or(Nil)),
            Self::Failed(error) => Err(error),
        }
    }
}
pub(super) fn standard(v: &V) -> Option<&str> {
    match &v.fun().ok()?.target {
        Target::Closure {
            module,
            name,
            origin: 0,
            ..
        } if module.specialize_library => Some(name),
        _ => None,
    }
}
impl Context {
    // None means the guard failed before the first effect. The parent
    // application region must keep escaping handles from the selected value.
    pub(super) fn fused(
        &mut self,
        fun: &V,
        args: &[V],
        sink: &V,
        at: Site,
        site: Site,
    ) -> Option<R<V>> {
        let (target, f, xs) = match (&fun.fun().ok()?.target, args) {
            (Target::Partial(target, slots), [xs]) => {
                let [f, Hole] = slots.as_slice() else {
                    return None;
                };
                (target, f, xs)
            }
            (_, [f, xs]) => (fun, f, xs),
            _ => return None,
        };
        if !matches!(xs, List(_) | Str(_)) || !matches!(f, Fun(_)) {
            return None;
        }
        let kind = match standard(target)? {
            "map" => Some(Transform::Map),
            "filter" => Some(Transform::Filter),
            "filter_map" => Some(Transform::FilterMap),
            "transform" => Some(Transform::Transform),
            "flat_map" => None,
            _ => return None,
        };
        let (Fun(producer), Fun(consumer)) = (target, sink) else {
            return None;
        };
        let (mut output, terminal) = match standard(sink)? {
            "sum" => (Sink::Sum(Sum::default()), rows::Terminal::Sum),
            "size" => (Sink::Size(0), rows::Terminal::Size),
            "min" => (Sink::Best(false, None), rows::Terminal::Min),
            "max" => (Sink::Best(true, None), rows::Terminal::Max),
            _ => return None,
        };
        // Workers return only data without references into a Santa store.
        // An abandoned batch has no effect on the ordinary producer below.
        if let (Some(stage), List(items)) = (kind, xs) {
            if let Some(result) = self.row_pipeline(stage, f, items, at, terminal) {
                return Some(Ok(result));
            }
        }
        let parent = self.gc.enter(self.next);
        let callback = native::Callback::new(f);
        let mut input = Cursor::new(xs, false);
        let result = (|| {
            while let Some(x) = input.next(self)? {
                if let Some(stage) = kind {
                    if let Some(y) = stage.apply(self, &callback, x, at)? {
                        output.push(y)
                    }
                } else {
                    let group = callback.call(self, [x], at)?;
                    if !matches!(group, List(_) | Lazy(_) | Range(..)) {
                        return fail("Type");
                    }
                    let mut inner = Cursor::new(&group, false);
                    while let Some(y) = inner.next(self)? {
                        output.push(y)
                    }
                }
            }
            Ok(())
        })()
        .map_err(|e| {
            let given = report::Kinds::of(&[f.clone(), xs.clone()]);
            self.blame(self.anchor(e, at), producer, None, given)
        })
        .and_then(|_| {
            // Eager producers always pass on a List, which every sink accepts.
            let finished = output.finish();
            finished
                .map_err(|e| self.blame(self.anchor(e, site), consumer, None, Default::default()))
        });
        self.gc.exit(parent, &mut self.store, &result, None);
        Some(result)
    }
}
