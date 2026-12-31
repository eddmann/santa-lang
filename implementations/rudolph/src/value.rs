//! Language values are persistent. Function and stream identity uses Rc
//! identity, shared even when Runner branches copy the location store.
use super::*;
use nested::Reach;
use std::cmp::Ordering;

#[derive(Clone)]
pub enum V {
    Nil,
    Bool(bool),
    Int(Integer),
    Dec(f64),
    Str(Text),
    List(Items),
    Set(Rc<Ordered>),
    Dict(Rc<Ordered>),
    Range(Integer, Option<Integer>, bool),
    Lazy(Rc<Stream>),
    Fun(Rc<Callable>),
    Hole,
}
use V::*;
impl PartialEq for V {
    fn eq(&self, b: &Self) -> bool {
        nested::equal(self, b)
    }
}
pub fn string(s: impl Into<Rc<str>>) -> V {
    Str(Text::new(s.into()))
}
pub fn int(n: impl Into<Integer>) -> V {
    Int(n.into())
}
pub fn list(xs: impl IntoIterator<Item = V>) -> V {
    List(xs.into_iter().collect())
}
pub fn decimal(n: f64) -> R<V> {
    if !n.is_finite() {
        return fail("Numeric");
    }
    Ok(Dec(if n == 0.0 { 0.0 } else { n }))
}
pub fn literal(l: &Literal) -> V {
    match l {
        Literal::Nil => Nil,
        Literal::Bool(b) => Bool(*b),
        Literal::Str(s) => string(s.as_str()),
        Literal::Int(n) => Int(n.parse().unwrap()),
        Literal::Decimal(v) => Dec(*v),
    }
}
fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            _ => out.push(c),
        }
    }
    out.push('"');
}
fn fixed(x: f64) -> String {
    let mut buf = ryu::Buffer::new();
    let text = buf.format_finite(x.abs());
    let (coeff, exp) = text
        .split_once('e')
        .map_or((text, 0), |(m, e)| (m, e.parse::<i32>().unwrap()));
    let point = coeff.find('.').unwrap_or(coeff.len()) as i32 + exp;
    let digits = coeff.replace('.', "");
    let mut s = if point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else if point as usize >= digits.len() {
        format!("{digits}{}.0", "0".repeat(point as usize - digits.len()))
    } else {
        let (a, b) = digits.split_at(point as usize);
        format!("{a}.{b}")
    };
    if x < 0.0 {
        s.insert(0, '-')
    }
    s
}
impl V {
    pub fn show(&self) -> String {
        nested::show(self)
    }
    pub(super) fn show_scalar(&self, out: &mut String) {
        use std::fmt::Write;
        match self {
            Nil => out.push_str("nil"),
            Bool(x) => write!(out, "{x}").unwrap(),
            Int(x) => write!(out, "{x}").unwrap(),
            Dec(x) => out.push_str(&fixed(*x)),
            Str(x) => quote(x, out),
            Range(a, b, c) => {
                write!(out, "{a}..{}", if *c { "=" } else { "" }).unwrap();
                if let Some(b) = b {
                    write!(out, "{b}").unwrap();
                }
            }
            Lazy(_) => out.push_str("<LazySequence>"),
            Fun(_) => out.push_str("<Function>"),
            List(_) | Set(_) | Dict(_) | Hole => unreachable!(),
        }
    }
    pub fn text(&self) -> String {
        if let Str(s) = self {
            s.to_string()
        } else {
            self.show()
        }
    }
    /// The position of the tag in the table of names. Zero is no argument.
    pub fn code(&self) -> u64 {
        match self {
            Nil => 1,
            Bool(_) => 2,
            Int(_) => 3,
            Dec(_) => 4,
            Str(_) => 5,
            List(_) => 6,
            Set(_) => 7,
            Dict(_) => 8,
            Range(_, Some(_), _) => 9,
            Range(_, None, _) => 10,
            Lazy(_) => 11,
            Fun(_) => 12,
            Hole => unreachable!(),
        }
    }
    pub fn tag(&self) -> &'static str {
        report::TAGS[self.code() as usize]
    }
    pub fn truth(&self) -> bool {
        match self {
            Nil => false,
            Bool(b) => *b,
            Int(n) => !n.is_zero(),
            Dec(n) => *n != 0.0,
            Str(s) => !s.is_empty(),
            List(v) => !v.is_empty(),
            Set(v) => !v.is_empty(),
            Dict(v) => !v.is_empty(),
            _ => true,
        }
    }
    pub fn reach(&self) -> Reach {
        match self {
            List(xs) => xs.reach(),
            Set(xs) | Dict(xs) => xs.reach,
            Fun(f) => f.reach,
            Lazy(s) => s.reach,
            _ => Reach::default(),
        }
    }
    pub fn hashable(&self) -> R<()> {
        match self {
            Nil | Bool(_) | Int(_) | Dec(_) | Str(_) => Ok(()),
            List(v) if v.packed_only() => Ok(()),
            _ => nested::hashable(self),
        }
    }
    pub fn string(&self) -> R<&str> {
        if let Str(s) = self {
            Ok(s)
        } else {
            fail("Type")
        }
    }
    pub fn int(&self) -> R<&Integer> {
        if let Int(n) = self {
            Ok(n)
        } else {
            fail("Type")
        }
    }
    pub fn fun(&self) -> R<&Rc<Callable>> {
        if let Fun(f) = self {
            Ok(f)
        } else {
            fail("Type")
        }
    }
    pub fn float(&self) -> R<f64> {
        match self {
            Int(n) => n
                .to_f64()
                .filter(|x| x.is_finite())
                .ok_or(Flow::Code("Numeric")),
            Dec(x) => Ok(*x),
            _ => fail("Type"),
        }
    }
    pub fn numeric(&self) -> bool {
        matches!(self, Int(_) | Dec(_))
    }
    pub fn order(&self, b: &V) -> R<Ordering> {
        fn compare(n: &Integer, x: f64) -> Ordering {
            let i = Integer::from_f64(x).unwrap();
            n.cmp(&i)
                .then_with(|| 0.0f64.partial_cmp(&x.fract()).unwrap())
        }
        Ok(match (self, b) {
            (Int(x), Int(y)) => x.cmp(y),
            (Dec(x), Dec(y)) => x.partial_cmp(y).unwrap(),
            (Int(x), Dec(y)) => compare(x, *y),
            (Dec(x), Int(y)) => compare(y, *x).reverse(),
            (Str(x), Str(y)) => x.cmp(y),
            _ => return fail("Type"),
        })
    }
    pub fn push(&mut self, item: V) -> R<()> {
        match self {
            List(xs) => xs.push_back(item),
            Set(xs) => {
                item.hashable()?;
                if !xs.contains(&item) {
                    Rc::make_mut(xs).append(item, Nil)
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    // The right operand is an existing collection, so its keys have already
    // been validated. Rc and Vector retain copy-on-write for every alias.
    pub fn extend_collection(&mut self, rhs: &V) -> bool {
        match (self, rhs) {
            (List(xs), List(ys)) => {
                xs.extend(ys);
            }
            (Set(xs), Set(ys)) => {
                for (key, _) in ys.iter() {
                    if !xs.contains(key) {
                        Rc::make_mut(xs).append(key.clone(), Nil);
                    }
                }
            }
            (Dict(xs), Dict(ys)) => {
                for (key, value) in ys.iter() {
                    Rc::make_mut(xs).put(key.clone(), value.clone());
                }
            }
            _ => return false,
        }
        true
    }
    pub fn put(&mut self, k: V, v: V) {
        let Dict(xs) = self else { unreachable!() };
        Rc::make_mut(xs).put(k, v);
    }
}
pub fn binary(op: &str, a: &V, b: &V) -> R<V> {
    match op {
        "==" => return Ok(Bool(a == b)),
        "!=" => return Ok(Bool(a != b)),
        "<" => return Ok(Bool(a.order(b)?.is_lt())),
        ">" => return Ok(Bool(a.order(b)?.is_gt())),
        "<=" => return Ok(Bool(a.order(b)?.is_le())),
        ">=" => return Ok(Bool(a.order(b)?.is_ge())),
        ">>" => {
            let f = a.fun()?;
            b.fun()?;
            return Ok(callable(
                f.min,
                f.max,
                Target::Compose(a.clone(), b.clone()),
            ));
        }
        _ => {}
    }
    if a.numeric() && b.numeric() {
        if op == "%" && !matches!((a, b), (Int(_), Int(_))) {
            return fail("Type");
        }
        if matches!(op, "/" | "%") && !b.truth() {
            return fail("ZeroDivision");
        }
        if let (Int(x), Int(y)) = (a, b) {
            return Ok(Int(match op {
                "+" => x + y,
                "-" => x - y,
                "*" => x.product(y).ok_or(Flow::Code("Resource"))?,
                "/" => x.div_floor(y),
                "%" => x.mod_floor(y),
                _ => return fail("Type"),
            }));
        }
        let (x, y) = (a.float()?, b.float()?);
        return decimal(match op {
            "+" => x + y,
            "-" => x - y,
            "*" => x * y,
            "/" => x / y,
            _ => return fail("Type"),
        });
    }
    match (op, a, b) {
        ("+", Str(x), Str(y)) => {
            // Doubling a String would otherwise exhaust memory in a few steps.
            if x.len() + y.len() > 1 << 30 {
                return fail("Resource");
            }
            let mut result = String::with_capacity(x.len() + y.len());
            result.push_str(x);
            result.push_str(y);
            Ok(string(result))
        }
        ("+", Str(x), Int(n)) => Ok(string(format!("{}{n}", &**x))),
        ("+", Str(x), y) => Ok(string(format!("{}{}", &**x, y.text()))),
        ("+", List(_) | Set(_) | Dict(_), _) => {
            let mut out = a.clone();
            if out.extend_collection(b) {
                Ok(out)
            } else {
                fail("Type")
            }
        }
        ("-", Set(x), Set(y)) if y.len() < x.len() / 3 => {
            let mut out = x.clone();
            for (key, _) in y.iter() {
                if let Some(i) = out.position(key) {
                    Rc::make_mut(&mut out).remove(key, i);
                }
            }
            Ok(Set(out))
        }
        ("-", Set(x), Set(y)) => Ok(Set(Rc::new(
            x.iter().filter(|(v, _)| !y.contains(v)).cloned().collect(),
        ))),
        ("*", Str(_) | List(_), Int(n)) => {
            if n.is_negative() {
                return fail("Domain");
            }
            if !a.truth() {
                return Ok(a.clone());
            }
            let len = match a {
                Str(s) => s.len(),
                List(xs) => return xs.repeat(n),
                _ => unreachable!(),
            };
            let Some(count) = n.to_usize().filter(|n| *n <= 16_777_216 / len) else {
                return fail("Resource");
            };
            match a {
                Str(s) => Ok(string(s.repeat(count))),
                _ => unreachable!(),
            }
        }
        _ => fail("Type"),
    }
}
