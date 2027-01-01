//! Isolate a bounded eager List pipeline. Only owned data, immutable
//! descriptors and addresses in the caller's loaded module cross threads.
//! An unsupported operation, resource guard or error abandons the private
//! run. Ordinary dispatch still owns all diagnostics and control transfers.
use super::*;
use fast::Transform;
use std::sync::Arc;
use V::*;

const MIN_ROWS: usize = 16;
const MAX_ROWS: usize = 8192;
const MAX_WIDTH: usize = 8192;
const FUEL: usize = 1 << 21;
const INPUT_BYTES: usize = 4 << 20;
const OUTPUT_BYTES: usize = 4 << 20;
const CAPTURE_BYTES: usize = 128 << 10;

fn guard(condition: bool) -> R<()> {
    if condition {
        Ok(())
    } else {
        fail("Resource")
    }
}
pub(super) fn scalar(v: &V) -> R<()> {
    guard(match v {
        Nil | Bool(_) | Dec(_) => true,
        Int(n) => n.to_i64().is_some(),
        Str(s) => s.len() <= MAX_WIDTH,
        _ => false,
    })
}
pub(super) fn width(v: &V) -> R<usize> {
    let n = match v {
        List(xs) => xs.len(),
        Str(s) => s.len(),
        Range(a, Some(b), inclusive) => (b - a)
            .abs()
            .to_usize()
            .and_then(|n| n.checked_add(*inclusive as usize))
            .ok_or(Flow::Code("Resource"))?,
        _ => return fail("Resource"),
    };
    guard(n <= MAX_WIDTH)?;
    Ok(n)
}

// Limit work *before* entering a bulk operation, including through aliases,
// partials and tail calls. No user-supplied regex or arbitrary conversion
// of a nested value to text. Only scalar equality can be observed.
impl Context {
    pub(super) fn charge(&mut self, cost: usize) -> R<()> {
        guard(cost != 0 && cost < self.row_fuel)?;
        self.row_fuel -= cost;
        Ok(())
    }
    pub(super) fn row_binary(&mut self, op: &str, a: &V, b: &V) -> R<()> {
        if let ("*", List(xs), Int(n)) = (op, a, b) {
            let len = n
                .to_usize()
                .and_then(|n| n.checked_mul(xs.len()))
                .ok_or(Flow::Code("Resource"))?;
            guard(len <= MAX_WIDTH)?;
            return self.charge(1 + len * 8);
        }
        scalar(a)?;
        scalar(b)?;
        if let Str(s) = a {
            let Str(t) = b else {
                return guard(matches!(op, "==" | "!="));
            };
            guard(s.len() + t.len() <= MAX_WIDTH)?;
            self.charge(1 + s.len() + t.len())?;
        }
        Ok(())
    }

    pub(super) fn row_service(&mut self, name: &str, args: &[V], site: Site) -> R<Option<V>> {
        match (name, args) {
            (
                op @ ("+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | "<=" | ">" | ">="),
                [a, b],
            ) => {
                self.row_binary(op, a, b)?;
                return Ok(None);
            }
            ("memoize", [Fun(f)]) if matches!(f.target, Target::Closure { .. }) => return Ok(None),
            ("int", [v]) => {
                scalar(v)?;
                if let Str(s) = v {
                    guard(s.len() <= 32)?;
                }
                return Ok(None);
            }
            ("md5" | "upper" | "lower", [x]) => {
                self.charge(1 + width(x)?)?;
                return Ok(None);
            }
            ("split", [sep, x]) => {
                scalar(sep)?;
                self.charge(1 + width(x)? * 16)?;
                return Ok(None);
            }
            ("regex_match_all", [Str(pattern), x]) if &**pattern == "-?[0-9]+" => {
                self.charge(1 + width(x)? * 32)?;
                return Ok(None);
            }
            ("fold", [_, _, xs]) | ("reduce" | "map", [_, xs]) => {
                // Lazy maps would introduce another mutable boundary.
                if name == "map" {
                    guard(matches!(xs, List(_)))?;
                }
                self.charge(1 + width(xs)? * 8)?;
            }
            ("join", [Str(sep), List(xs)]) => {
                let mut n = 0;
                for x in xs.iter() {
                    n += sep.len() + x.string()?.len();
                    guard(n <= MAX_WIDTH)?;
                }
                self.charge(1 + n + xs.len())?;
            }
            ("push", [_, List(xs)]) => {
                guard(xs.len() < MAX_WIDTH)?;
                self.charge(16 + xs.len())?;
            }
            ("size" | "last", [xs]) => {
                width(xs)?;
            }
            ("includes?", [Dict(_), x]) => scalar(x)?,
            ("get", [Int(_), List(_)]) => (),
            ("take", [Int(_), List(xs)]) => self.charge(1 + xs.len())?,
            _ => return fail("Resource"),
        }
        self.standard_fast(name, &mut args.to_vec(), site)?
            .map(Some)
            .ok_or(Flow::Code("Resource"))
    }
}

// A short flat collection is useful as an argument or result. Deliberately
// stop at its leaves. No hidden callable, stream, cell or memo can cross.
enum Owned {
    Null,
    Flag(bool),
    Number(i64),
    Decimal(f64),
    Text(String),
    Array(Vec<Owned>),
    Table(Vec<(Owned, Owned)>),
}
fn debit(bytes: &mut usize, amount: usize) -> Option<()> {
    *bytes = bytes.checked_sub(amount)?;
    Some(())
}
impl Owned {
    fn copy(v: &V, bytes: &mut usize, root: bool) -> Option<Self> {
        debit(bytes, 64)?;
        Some(match v {
            Nil => Self::Null,
            Bool(b) => Self::Flag(*b),
            Int(i) => Self::Number(i.to_i64()?),
            Dec(x) => Self::Decimal(*x),
            Str(s) if s.len() <= MAX_WIDTH => {
                debit(bytes, s.len())?;
                Self::Text(s.to_string())
            }
            List(xs) if root && xs.len() <= MAX_WIDTH => Self::Array(
                xs.iter()
                    .map(|v| Self::copy(&v, bytes, false))
                    .collect::<Option<_>>()?,
            ),
            Dict(d) if root && d.len() <= MAX_WIDTH => Self::Table(
                d.iter()
                    .map(|(k, v)| {
                        Some((Self::copy(k, bytes, false)?, Self::copy(v, bytes, false)?))
                    })
                    .collect::<Option<_>>()?,
            ),
            _ => return None,
        })
    }
    fn value(&self) -> V {
        match self {
            Self::Null => Nil,
            Self::Flag(b) => Bool(*b),
            Self::Number(n) => int(*n),
            Self::Decimal(x) => Dec(*x),
            Self::Text(s) => string(s.as_str()),
            Self::Array(xs) => list(xs.iter().map(Self::value)),
            Self::Table(d) => Dict(Rc::new(
                d.iter().map(|(k, v)| (k.value(), v.value())).collect(),
            )),
        }
    }
}

enum Binding {
    Data(Owned),
    Gap,
    Function(usize, usize, Code),
}
enum Code {
    Service(&'static str),
    Compose(Box<Binding>, Box<Binding>),
    Partial(Box<Binding>, Vec<Binding>),
    User(usize, Vec<(String, bool, Binding)>),
}
struct Snapshot<'a> {
    store: &'a Store,
    module: Option<&'a Module>,
    bytes: usize,
    costly: bool,
}
impl<'a> Snapshot<'a> {
    // Follow the actual capture graph. An initialized immutable location
    // can supply a value (the standard library has forward references).
    // Mutable cells and existing memo tables have no representation. Local
    // recursion is rebuilt by ordinary reserve/bind in the private frame.
    fn copy(&mut self, v: &'a V, depth: usize) -> Option<Binding> {
        debit(&mut self.bytes, 128)?;
        let next = depth.checked_sub(1)?;
        let Fun(f) = v else {
            return Some(if matches!(v, Hole) {
                Binding::Gap
            } else {
                Binding::Data(Owned::copy(v, &mut self.bytes, true)?)
            });
        };
        let code = match &f.target {
            Target::Memo(..) => return None,
            Target::Partial(target, args) => Code::Partial(
                Box::new(self.copy(target, next)?),
                args.iter()
                    .map(|x| self.copy(x, next))
                    .collect::<Option<_>>()?,
            ),
            Target::Compose(a, b) => {
                Code::Compose(Box::new(self.copy(a, next)?), Box::new(self.copy(b, next)?))
            }
            Target::Builtin(
                n @ ("memoize" | "split" | "int" | "md5" | "upper" | "lower" | "regex_match_all"
                | "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | "<=" | ">" | ">="),
            ) => Code::Service(n),
            Target::Builtin(_) => return None,
            Target::Closure { module, .. } if module.data.library => {
                let name = fusion::standard(v)?;
                let service = [
                    "map",
                    "fold",
                    "reduce",
                    "size",
                    "join",
                    "push",
                    "last",
                    "includes?",
                    "get",
                    "take",
                ]
                .into_iter()
                .find(|n| *n == name)?;
                Code::Service(service)
            }
            Target::Closure {
                module,
                id,
                slots,
                env,
                forward,
                ..
            } => {
                let desc = &module.data.functions[*id];
                if desc.row_cost == 0
                    || !forward.is_empty()
                    || self.module.is_some_and(|m| !std::ptr::eq(m, &**module))
                {
                    return None;
                }
                self.module = Some(module);
                let mut bindings = vec![];
                let mut add = |name: &String, slot: &'a Slot| {
                    debit(&mut self.bytes, name.len())?;
                    let value = match slot {
                        Slot::Cell(_, true) => return None,
                        Slot::Cell(id, false) => self.store.cells.get(id)?,
                        Slot::Value(x) | Slot::Service(x) => x,
                    };
                    bindings.push((
                        name.clone(),
                        matches!(slot, Slot::Service(_)),
                        self.copy(value, next)?,
                    ));
                    Some(())
                };
                if desc.indexed {
                    for (i, name) in desc.slots.iter().enumerate() {
                        add(name, slots.as_ref()?[i].as_ref()?)?;
                    }
                } else {
                    for (name, slot) in env.iter() {
                        add(name, slot)?;
                    }
                }
                Code::User(*id, bindings)
            }
        };
        self.costly |= matches!(
            code,
            Code::Service("memoize" | "fold" | "reduce" | "md5" | "upper" | "lower")
        );
        Some(Binding::Function(f.min, f.max, code))
    }
}

impl Binding {
    fn restore(&self, module: &Rc<Module>) -> V {
        let restore = |x: &Binding| x.restore(module);
        match self {
            Self::Data(x) => x.value(),
            Self::Gap => Hole,
            Self::Function(min, max, code) => callable(
                *min,
                *max,
                match code {
                    Code::Service(n) => Target::Builtin(n),
                    Code::Compose(a, b) => Target::Compose(restore(a), restore(b)),
                    Code::Partial(f, args) => {
                        Target::Partial(restore(f), args.iter().map(restore).collect())
                    }
                    Code::User(id, bindings) => {
                        let desc = &module.data.functions[*id];
                        let env: Env = Rc::new(
                            bindings
                                .iter()
                                .map(|(name, service, b)| {
                                    let value = restore(b);
                                    (
                                        name.clone(),
                                        if *service {
                                            Slot::Service(value)
                                        } else {
                                            Slot::Value(value)
                                        },
                                    )
                                })
                                .collect(),
                        );
                        let slots = (!desc.slots.is_empty())
                            .then(|| desc.slots.iter().map(|n| env.get(n).cloned()).collect());
                        Target::Closure {
                            module: module.clone(),
                            id: *id,
                            slots,
                            env,
                            forward: module.empty.clone(),
                            kernel: None,
                            name: module.names[*id].clone(),
                            origin: 0,
                        }
                    }
                },
            ),
        }
    }
}

// Every terminal must consume the complete eager producer. Short-circuiting
// operations and arbitrary user reducers never enter a speculative batch.
#[derive(Clone, Copy, Debug)]
pub(super) enum Terminal {
    Collect,
    Sum,
    Min,
    Max,
    Size,
}

// Workers cannot return a Santa Value. Only snapshots and exact integer
// summaries cross threads. Even MAX_ROWS signed i64 values fit in i128.
#[derive(Default)]
struct Part {
    rows: Vec<Owned>,
    total: Option<i128>,
}
impl Part {
    fn combine(&mut self, terminal: Terminal, x: i128) {
        self.total = Some(match (terminal, self.total) {
            (_, None) => x,
            (Terminal::Sum | Terminal::Size, Some(n)) => n + x,
            (Terminal::Min, Some(n)) => n.min(x),
            (Terminal::Max, Some(n)) => n.max(x),
            (Terminal::Collect, Some(_)) => unreachable!(),
        });
    }

    fn emit(&mut self, terminal: Terminal, x: V, bytes: &mut usize) -> Option<()> {
        match terminal {
            Terminal::Collect => self.rows.push(Owned::copy(&x, bytes, true)?),
            Terminal::Size => self.combine(terminal, 1),
            // A late Decimal requires the left-to-right prefix, including
            // rounding. Replay the entire producer in that case.
            _ => self.combine(terminal, i128::from(x.int().ok()?.to_i64()?)),
        }
        Some(())
    }

    fn finish(self, terminal: Terminal) -> V {
        match terminal {
            Terminal::Collect => list(self.rows.iter().map(Owned::value)),
            Terminal::Size | Terminal::Sum => int(self.total.unwrap_or(0)),
            Terminal::Min | Terminal::Max => self.total.map_or(Nil, int),
        }
    }
}

struct Batch {
    stage: Transform,
    terminal: Terminal,
    data: Arc<Data>,
    code: Vec<Native>,
    callback: Binding,
    input: Vec<Owned>,
    depth: usize,
    room: usize,
    frame: usize,
    site: Site,
}
impl Batch {
    fn run(&self, range: std::ops::Range<usize>, budget: usize) -> Option<(Part, usize)> {
        let literals = self.data.literals.iter().map(literal).collect();
        let module = Module::instantiate(self.data.clone(), self.code.clone(), literals, false);
        let callback = self.callback.restore(&module);
        let mut bytes = budget;
        let mut results = Part::default();
        let mut work = 0;
        for row in &self.input[range] {
            let output = runner::Output {
                base: Default::default(),
                mock: true,
                format: String::new(),
                start: std::time::Instant::now(),
                sources: Default::default(),
                doc: Json::Null,
            };
            let mut ctx = Context::empty(output, self.frame);
            ctx.row_fuel = FUEL;
            ctx.depth = self.depth;
            ctx.floor = ctx.floor.max(stack::pointer().saturating_sub(self.room));
            let f = native::Callback::dynamic(&callback);
            if let Some(y) = self
                .stage
                .apply(&mut ctx, &f, row.value(), self.site)
                .ok()?
            {
                results.emit(self.terminal, y, &mut bytes)?;
            }
            work += FUEL - ctx.row_fuel;
        }
        Some((results, work))
    }
}

impl Context {
    pub(super) fn row_pipeline(
        &self,
        stage: Transform,
        f: &V,
        xs: &Items,
        site: Site,
        terminal: Terminal,
    ) -> Option<V> {
        let len = xs.len();
        if self.row_fuel != 0
            || !(MIN_ROWS..=MAX_ROWS).contains(&len)
            || self.room() < 4 << 20
            || !parallel::pool().enabled()
        {
            return None;
        }
        let fun = f.fun().ok()?;
        if fun.min != 1 || fun.max != 1 {
            return None;
        }
        let mut plan = Snapshot {
            bytes: CAPTURE_BYTES,
            costly: false,
            store: &self.store,
            module: None,
        };
        let callback = plan.copy(f, 16)?;
        let module = plan.module?;
        if !plan.costly || module.data.functions.len() > 2048 || module.literals.len() > 4096 {
            return None;
        }
        let mut bytes = CAPTURE_BYTES;
        for literal in &module.literals {
            Owned::copy(literal, &mut bytes, false)?;
        }
        let mut bytes = INPUT_BYTES;
        let input = xs
            .iter()
            .map(|x| Owned::copy(&x, &mut bytes, true))
            .collect::<Option<Vec<_>>>()?;
        let batch = Batch {
            stage,
            terminal,
            data: module.data.clone(),
            code: module.code.clone(),
            callback,
            input,
            depth: self.depth,
            room: self.room() - (1 << 20),
            frame: self.frame,
            site,
        };
        // A retained, isolated prefix estimates work, never purity. Keep
        // small jobs serial, including cheap maps nested in other maps.
        let output = OUTPUT_BYTES / len;
        let (mut first, cost) = batch.run(0..1, output)?;
        if cost * len < 100_000 {
            return None;
        }
        let stats = std::env::var_os("SANTA_RUDOLPH_ROW_STATS").is_some();
        let caller = std::thread::current().id();
        let chunks = parallel::pool().chunks(len - 1, 1, move |r| {
            let budget = r.len() * output;
            let (values, _) = batch.run(r.start + 1..r.end + 1, budget)?;
            Some((values, std::thread::current().id() != caller))
        });
        if stats {
            eprintln!(
                "row_map rows={len} copied={} helper_chunks={} committed={} stage={stage:?} terminal={terminal:?}",
                INPUT_BYTES - bytes,
                chunks.as_ref().map_or(0, |parts| parts
                    .iter()
                    .filter(|(_, helper)| *helper)
                    .count()),
                chunks.is_ok()
            );
        }
        for (part, _) in chunks.ok()? {
            first.rows.extend(part.rows);
            if let Some(value) = part.total {
                first.combine(terminal, value);
            }
        }
        Some(first.finish(terminal))
    }
}
