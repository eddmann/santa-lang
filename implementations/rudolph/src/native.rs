//! ABI for the compiler's pure scalar specializations. All inputs are
//! guarded before entry. A miss leaves the original arguments intact.
use super::*;
use V::*;
/// What became of the calls that tried a function's direct entry. The work of
/// one that misses is repeated by ordinary calls. If each of those tried again,
/// a deep recursion would repeat it at every level. So a miss makes the next
/// calls go without, four times as many as after the miss before it.
#[derive(Default)]
pub(super) struct Attempts {
    // Calls that still go without, of so many after the latest miss.
    left: usize,
    pause: usize,
    missed: bool,
}
impl Attempts {
    fn allow(&mut self) -> bool {
        if self.left > 0 {
            self.left -= 1;
            return false;
        }
        if !std::mem::take(&mut self.missed) {
            self.pause = 0;
        }
        true
    }
    pub fn miss(&mut self) {
        self.missed = true;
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

pub(super) fn md5_hex(s: &str) -> [u8; 32] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut bytes = [0; 32];
    for (pair, byte) in bytes.chunks_exact_mut(2).zip(md5::compute(s.as_bytes()).0) {
        pair[0] = HEX[(byte >> 4) as usize];
        pair[1] = HEX[(byte & 15) as usize];
    }
    bytes
}

pub(super) const MAP_MIN_ITEMS: usize = 256;
const BATCH_ITEMS: usize = 8192;
const MAP_MIN_BYTES: usize = 1 << 18;
const BATCH_BYTES: usize = 1 << 20;

/// Only these actual service targets are total and independent on Strings.
/// Wrappers (including memoization), user bindings and partials all miss.
/// Validate the entire list before dispatch. No Santa objects, shared text
/// buffers, grapheme caches or store locations cross the thread boundary.
pub(super) fn parallel_map(fun: &Callable, xs: &Items, pool: &parallel::Pool) -> Option<V> {
    let convert: fn(&str) -> String = match fun.target {
        Target::Builtin("upper") => unicode::upper,
        Target::Builtin("lower") => unicode::lower,
        Target::Builtin("md5") => |s| String::from_utf8(md5_hex(s).to_vec()).unwrap(),
        _ => return None,
    };
    let len = xs.len();
    if !pool.enabled() || len < MAP_MIN_ITEMS {
        return None;
    }
    // Reject cheap callbacks without scanning the entire input. This
    // sample affects only admission. The next pass checks every element.
    let mut sample = 0usize;
    for i in 0..8 {
        sample = sample.checked_add(xs.get(i * (len / 8))?.string().ok()?.len())?;
    }
    if sample < 8 * 64 || sample.checked_mul(len)? / 8 < MAP_MIN_BYTES {
        return None;
    }
    let mut bytes = xs.iter().try_fold(0usize, |total, x| {
        let size = x.string().ok()?.len();
        (size <= BATCH_BYTES / 2).then_some(())?;
        total.checked_add(size)
    })?;
    if bytes < MAP_MIN_BYTES || bytes / len < 64 {
        return None;
    }

    // Keep one batch of UTF-8 and one batch of native results in flight.
    // Finish each on the caller before copying any more of the input.
    let mut out = Items::empty();
    let mut source = xs.iter().peekable();
    while source.peek().is_some() {
        let mut input = String::new();
        let mut offsets = Vec::new();
        input.try_reserve_exact(bytes.min(BATCH_BYTES)).ok()?;
        offsets.try_reserve_exact(len.min(BATCH_ITEMS) + 1).ok()?;
        offsets.push(0);
        while let Some(x) = source.peek() {
            let s = x.string().ok()?;
            if offsets.len() > BATCH_ITEMS || s.len() > BATCH_BYTES - input.len() {
                break;
            }
            input.push_str(s);
            offsets.push(input.len());
            source.next();
        }
        bytes -= input.len();
        let count = offsets.len() - 1;
        if input.len() < MAP_MIN_BYTES / 2 || count == 1 {
            for pair in offsets.windows(2) {
                out.push_back(string(convert(&input[pair[0]..pair[1]])));
            }
            continue;
        }
        let grain = (count * (MAP_MIN_BYTES / 8)).div_ceil(input.len()).max(1);
        let results = pool
            .chunks(count, grain, move |chunk| {
                let mut values = Vec::new();
                values.try_reserve_exact(chunk.len()).ok()?;
                for i in chunk {
                    values.push(convert(&input[offsets[i]..offsets[i + 1]]));
                }
                Some(values)
            })
            .ok()?;
        for s in results.into_iter().flatten() {
            out.push_back(string(s));
        }
    }
    Some(List(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_map_preserves_element_boundaries_and_order() {
        let pool = parallel::Pool::new(3);
        let xs: Items = (0..1300)
            .map(|i| string(format!("{i}{}ΟΣ", "Straße! ".repeat(90))))
            .collect();
        for name in ["upper", "lower", "md5"] {
            let fun = callable(1, 1, Target::Builtin(name));
            let Some(List(result)) = parallel_map(fun.fun().ok().unwrap(), &xs, &pool) else {
                panic!("expected parallel {name}");
            };
            assert_eq!(result.len(), xs.len());
            for (x, actual) in xs.iter().zip(result.iter()) {
                let s = x.string().ok().unwrap();
                let expected = match name {
                    "upper" => s.to_uppercase(),
                    "lower" => s.to_lowercase(),
                    _ => format!("{:x}", md5::compute(s)),
                };
                assert_eq!(actual.string().ok(), Some(expected.as_str()));
            }
        }
    }

    #[test]
    fn text_map_rejects_mixed_lists_and_wrappers() {
        let pool = parallel::Pool::new(2);
        let upper = callable(1, 1, Target::Builtin("upper"));
        let memo = callable(1, 1, Target::Memo(1, upper.clone()));
        let item = string("a".repeat(1024));
        let mut xs: Items = std::iter::repeat_n(item, 256).collect();
        let declined = |f: &V, items: &Items, workers: &parallel::Pool| {
            parallel_map(f.fun().ok().unwrap(), items, workers).is_none()
        };
        assert!(declined(&upper, &xs, &parallel::Pool::new(1)));
        assert!(declined(&memo, &xs, &pool));
        xs.push_back(int(1));
        assert!(declined(&upper, &xs, &pool));
        let small: Items = std::iter::repeat_n(string("a"), 4096).collect();
        assert!(declined(&upper, &small, &pool));
    }
}
