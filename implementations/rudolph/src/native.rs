//! ABI for the compiler's pure scalar specializations. All inputs are
//! guarded before entry. A miss leaves the original arguments intact.
use super::*;
use V::*;
/// What became of the calls that tried a function's direct entry. The work of
/// one that misses is repeated by ordinary calls. If each of those tried again,
/// a deep recursion would repeat it at every level. So a miss makes the next
/// calls go without, four times as many as after the miss before it. That is
/// forgotten once as many calls in a row have succeeded, because shallow calls
/// may succeed between the misses of a deep recursion.
#[derive(Default)]
pub(super) struct Attempts {
    // Calls that still go without, of so many after the latest miss.
    left: usize,
    pause: usize,
    missed: bool,
    // Calls that succeeded since the latest miss.
    won: usize,
}
impl Attempts {
    fn allow(&mut self) -> bool {
        if self.left > 0 {
            self.left -= 1;
            return false;
        }
        if !std::mem::take(&mut self.missed) {
            self.won += 1;
            if self.won >= self.pause {
                self.pause = 0;
            }
        }
        true
    }
    pub fn miss(&mut self) {
        self.missed = true;
        self.won = 0;
        self.pause = (4 * self.pause).clamp(16, 1 << 16);
        self.left = self.pause;
    }
}
pub(super) type Kernel = unsafe extern "C" fn(i64, i64, i64, i64) -> usize;

fn small(x: &V) -> Option<i64> {
    let Int(n) = x else { return None };
    n.to_i64()
        .filter(|v| (-(1i64 << 62)..(1i64 << 62)).contains(v))
}
pub(super) fn element(xs: &Items, i: usize) -> Option<i64> {
    match xs {
        Items::Small(buf) => return small(buf.get(i)?),
        Items::Plain(buf) => return small(buf.get(i)?),
        _ => (),
    }
    match xs.load(i) {
        Some(n) => n.map(i64::from),
        None => small(&xs.get(i)?),
    }
}
impl Context {
    /// How deep the direct entry of this declaration may nest. Zero means that
    /// the call should not try it.
    pub(super) fn budget(&mut self, id: usize) -> usize {
        if !self.attempts.entry(id).or_default().allow() {
            return 0;
        }
        let nested = (self.room() / self.frame).min(512);
        nested.min(MAX_CALLS - self.depth)
    }
    pub(super) fn specialized(&self, fun: &V, args: &[V]) -> Option<V> {
        let Fun(call) = fun else { return None };
        let Target::Closure {
            kernel: Some(kernel),
            module,
            id,
            env,
            forward,
            slots,
            ..
        } = &call.target
        else {
            return None;
        };
        let desc = &module.data.functions[*id];
        if args.len() != desc.params.len() {
            return None;
        }
        let mut data = [0; 4];
        let mut lanes = data.iter_mut();
        for ((p, _), value) in desc.params.iter().zip(args) {
            if matches!(value, Hole) {
                return None;
            }
            match &p.kind {
                Pat::Name(_) => *lanes.next()? = small(value)?,
                Pat::Wild => (),
                Pat::List(fields) => {
                    let List(xs) = value else { return None };
                    if xs.len() != fields.len() {
                        return None;
                    }
                    for (i, field) in fields.iter().enumerate() {
                        if !matches!(field.kind, Pat::Wild) {
                            *lanes.next()? = element(xs, i)?
                        }
                    }
                }
                _ => return None,
            }
        }
        for name in &desc.scalar.as_ref()?.captures {
            let binding = if desc.indexed {
                let i = desc.slots.iter().position(|n| n == name)?;
                slots.as_ref()?[i].as_ref()?
            } else {
                env.get(name).or_else(|| forward.get(name))?
            };
            let value = match binding {
                Slot::Value(v) => v,
                Slot::Cell(i, _) => self.store.cells.get(i)?,
                Slot::Service(_) => return None,
            };
            *lanes.next()? = small(value)?;
        }
        execute(*kernel, data)
    }
}
fn execute(kernel: Kernel, data: [i64; 4]) -> Option<V> {
    // The closure belongs to the loaded image. The compiler only
    // supplies addresses of functions with this exact C signature.
    match unsafe { kernel(data[0], data[1], data[2], data[3]) } {
        2 => Some(Bool(false)),
        3 => Some(Bool(true)),
        word if word >> 63 != 0 => Some(int(((word << 1) as i64) >> 1)),
        _ => None,
    }
}

// Repeated consumers can resolve a scalar signature, partial slots and
// immutable integer captures before the first call. Values from mutable
// locations and forward edge cells must always be read at application time.
// The borrowed callable keeps the module and entry point alive.
pub(super) struct Callback<'a, const N: usize> {
    fun: &'a V,
    scalar: Option<Prepared<N>>,
}
struct Prepared<const N: usize> {
    kernel: Kernel,
    data: [i64; 4],
    arguments: [usize; N],
}
impl<const N: usize> Prepared<N> {
    fn new(fun: &V) -> Option<Self> {
        let call = fun.fun().ok()?;
        let (target, bound) = match &call.target {
            Target::Partial(f, slots) if N == call.min => (f.fun().ok()?, Some(slots)),
            Target::Closure { .. } if N == call.min => (call, None),
            _ => return None,
        };
        let Target::Closure {
            module,
            id,
            kernel: Some(kernel),
            slots,
            ..
        } = &target.target
        else {
            return None;
        };
        let desc = &module.data.functions[*id];
        if !desc.indexed
            || !desc
                .params
                .iter()
                .all(|(p, _)| matches!(p.kind, Pat::Name(_)))
        {
            return None;
        }
        let mut data = [0; 4];
        let mut arguments = [0; N];
        let mut args = arguments.iter_mut();
        for i in 0..desc.params.len() {
            match bound.map(|v| &v[i]) {
                None | Some(Hole) => *args.next()? = i,
                Some(x) => *data.get_mut(i)? = small(x)?,
            }
        }
        if args.next().is_some() {
            return None;
        }
        for (lane, name) in desc.scalar.as_ref()?.captures.iter().enumerate() {
            let pos = desc.slots.iter().position(|n| n == name)?;
            let Slot::Value(v) = slots.as_ref()?[pos].as_ref()? else {
                return None;
            };
            *data.get_mut(desc.params.len() + lane)? = small(v)?;
        }
        Some(Self {
            kernel: *kernel,
            data,
            arguments,
        })
    }
    fn run(&self, args: &[V; N]) -> Option<V> {
        let mut data = self.data;
        for (lane, arg) in self.arguments.iter().zip(args) {
            data[*lane] = small(arg)?;
        }
        execute(self.kernel, data)
    }
}
impl<'a, const N: usize> Callback<'a, N> {
    pub fn new(fun: &'a V) -> Self {
        Self {
            fun,
            scalar: Prepared::new(fun),
        }
    }
    pub fn dynamic(fun: &'a V) -> Self {
        Self { fun, scalar: None }
    }
    #[inline]
    pub fn call(&self, ctx: &mut Context, args: [V; N], site: Site) -> R<V> {
        if let Some(kernel) = &self.scalar {
            if let Some(v) = kernel.run(&args) {
                return Ok(v);
            }
        }
        ctx.invoke(self.fun, args, site)
    }
}
