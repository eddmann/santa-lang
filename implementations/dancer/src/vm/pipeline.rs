//! Lightweight immutable continuations for the canonical standard library.
//! A pull reads just the source prefix requested by the consumer. The
//! continuation never caches a callback result for a later traversal.
use super::*;
use num_traits::Zero;

pub(super) fn stream(source: Value, op: Pipeline, origin: Pos) -> Value {
    Lazy(Rc::new(Stream::Pipeline(source, op, origin)))
}

impl Pipeline {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Transform(Transform::Map, _) => "map",
            Self::Transform(Transform::Filter, _) => "filter",
            Self::Transform(Transform::FilterMap, _) => "filter_map",
            Self::Transform(Transform::One, _) => "transform",
            Self::FlatMap(..) => "flat_map",
            Self::Zip(_) => "zip",
            Self::Iterate(..) => "iterate",
            Self::Cycle(_) => "cycle",
            Self::Limit(_) => "limit",
            Self::Skip(_) => "skip",
        }
    }
}
impl Transform {
    pub(super) fn named(name: &str) -> Self {
        match name {
            "map" => Self::Map,
            "filter" => Self::Filter,
            "filter_map" => Self::FilterMap,
            "transform" => Self::One,
            _ => unreachable!(),
        }
    }
    pub(super) fn item(self, x: &Value, result: Value, p: Pos) -> Result<Option<Value>> {
        Ok(match self {
            Self::Map => Some(result),
            Self::Filter => result.truth().then(|| x.clone()),
            Self::FilterMap => (!matches!(result, Nil)).then_some(result),
            Self::One => match result {
                Nil => None,
                List(xs) if xs.len() == 1 => Some(xs[0].clone()),
                _ => return Err(Error::new("Pattern", p)),
            },
        })
    }
}
impl Vm<'_> {
    pub(crate) fn pull_pipeline(
        &mut self,
        source: &Value,
        op: &Pipeline,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Option<(Value, Value)>> {
        // The ordinary path consumes an application frame for each unfold.
        // Preserve a depth limit for deeply nested native pipelines as well.
        if self.depth >= MAX_CALLS {
            return Err(Error::new("Resource", p));
        }
        self.depth += 1;
        let result = self.next_item(source, op, p, roots);
        self.depth -= 1;
        result
    }
    fn next_item(
        &mut self,
        source: &Value,
        op: &Pipeline,
        p: Pos,
        roots: &dyn Trace,
    ) -> Result<Option<(Value, Value)>> {
        let mut rest = source.clone();
        match op {
            Pipeline::Transform(kind, f) => {
                while let Some((x, tail)) = self.probe(&rest, p, roots)? {
                    let v = self.apply(f.clone(), vec![Some(x.clone())], p, &(roots, &x, &tail))?;
                    if let Some(y) = kind.item(&x, v, p)? {
                        return Ok(Some((y, stream(tail, op.clone(), p))));
                    }
                    rest = tail;
                }
                Ok(None)
            }
            Pipeline::FlatMap(f, inner) => {
                let mut group = inner.clone();
                loop {
                    if let Some((x, tail)) = self.probe(&group, p, &(roots, &rest))? {
                        return Ok(Some((
                            x,
                            stream(rest, Pipeline::FlatMap(f.clone(), tail), p),
                        )));
                    }
                    let Some((x, tail)) = self.probe(&rest, p, roots)? else {
                        return Ok(None);
                    };
                    rest = tail;
                    group = self.apply(f.clone(), vec![Some(x)], p, &(roots, &rest))?;
                    if !matches!(group, List(_) | Lazy(_) | Range(_)) {
                        return Err(Error::new("Type", p));
                    }
                }
            }
            Pipeline::Zip(columns) => {
                let mut items = Vec::with_capacity(columns.len());
                let mut tails = Vec::with_capacity(columns.len());
                for column in columns {
                    let Some((x, tail)) = self.probe(column, p, &(roots, &items, &tails))? else {
                        return Ok(None);
                    };
                    items.push(x);
                    tails.push(tail);
                }
                Ok(Some((
                    Value::list(items),
                    stream(Nil, Pipeline::Zip(tails), p),
                )))
            }
            Pipeline::Cycle(i) => {
                let List(xs) = source else { unreachable!() };
                let Some(x) = xs.get(*i) else { return Ok(None) };
                let next = if *i + 1 == xs.len() { 0 } else { *i + 1 };
                Ok(Some((x.clone(), stream(rest, Pipeline::Cycle(next), p))))
            }
            Pipeline::Iterate(first, f) => {
                let x = if *first {
                    rest
                } else {
                    self.apply(f.clone(), vec![Some(rest)], p, roots)?
                };
                Ok(Some((
                    x.clone(),
                    stream(x, Pipeline::Iterate(false, f.clone()), p),
                )))
            }
            Pipeline::Limit(left) => {
                if left.is_zero() {
                    return Ok(None);
                }
                Ok(self
                    .probe(&rest, p, roots)?
                    .map(|(x, tail)| (x, stream(tail, Pipeline::Limit(left - 1), p))))
            }
            Pipeline::Skip(left) => {
                let mut n = left.clone();
                while let Some((x, tail)) = self.probe(&rest, p, roots)? {
                    if n.is_zero() {
                        return Ok(Some((x, stream(tail, Pipeline::Skip(n), p))));
                    }
                    rest = tail;
                    n -= 1;
                }
                Ok(None)
            }
        }
    }
}
