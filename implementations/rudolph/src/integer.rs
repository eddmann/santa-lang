//! Canonical Santa integers. Inline the common case in all values, including
//! callback arguments, cursors, closure environments and container keys.
//! Only exact overflow promotes. Narrow again after every wide operation so
//! derived equality and hashing cannot depend on the arithmetic history.
use num_bigint::BigInt;
use num_integer::Integer as _;
use num_traits::{FromPrimitive, Signed, ToPrimitive};
use std::{cmp::Ordering, fmt, ops::*, rc::Rc, str::FromStr};

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Integer(Repr);
#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    Word(i64),
    Wide(Rc<BigInt>),
}
use Repr::*;

/// Widest result of a multiplication or a left shift. Repeated squaring would
/// otherwise exhaust memory within a few steps.
const MAX_BITS: u64 = 1 << 25;

impl Integer {
    fn compact(x: BigInt) -> Self {
        match x.to_i64() {
            Some(n) => Self(Word(n)),
            None => Self(Wide(Rc::new(x))),
        }
    }
    fn wide(&self) -> BigInt {
        match &self.0 {
            Word(n) => BigInt::from(*n),
            Wide(n) => (**n).clone(),
        }
    }
    pub fn zero() -> Self {
        Self(Word(0))
    }
    pub fn is_zero(&self) -> bool {
        matches!(self.0, Word(0))
    }
    pub fn is_negative(&self) -> bool {
        match &self.0 {
            Word(n) => *n < 0,
            Wide(n) => n.is_negative(),
        }
    }
    pub fn abs(&self) -> Self {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }
    pub fn bits(&self) -> u64 {
        match &self.0 {
            Word(n) => (64 - n.unsigned_abs().leading_zeros()) as u64,
            Wide(n) => n.bits(),
        }
    }
    /// None when the result could exceed `MAX_BITS`.
    pub fn product(&self, y: &Self) -> Option<Self> {
        (self.bits() + y.bits() <= MAX_BITS).then(|| self * y)
    }
    pub fn shifted(&self, distance: &Self) -> Option<Self> {
        if self.is_zero() {
            return Some(Self::zero());
        }
        let distance = distance.to_usize()?;
        (self.bits().checked_add(distance as u64)? <= MAX_BITS).then(|| self << distance)
    }
    pub fn to_i64(&self) -> Option<i64> {
        match self.0 {
            Word(n) => Some(n),
            _ => None,
        }
    }
    pub fn to_i32(&self) -> Option<i32> {
        self.to_i64()?.try_into().ok()
    }
    pub fn to_usize(&self) -> Option<usize> {
        match &self.0 {
            Word(n) => (*n).try_into().ok(),
            Wide(n) => n.to_usize(),
        }
    }
    pub fn to_f64(&self) -> Option<f64> {
        match &self.0 {
            Word(n) => Some(*n as f64),
            Wide(n) => n.to_f64(),
        }
    }
    pub fn from_f64(n: f64) -> Option<Self> {
        BigInt::from_f64(n).map(Self::compact)
    }
    pub fn div_floor(&self, y: &Self) -> Self {
        if let (Word(a), Word(b)) = (&self.0, &y.0) {
            if let Some(q) = a.checked_div(*b) {
                return Self(Word(q - i64::from((a ^ b) < 0 && a % b != 0)));
            }
        }
        Self::compact(self.wide().div_floor(&y.wide()))
    }
    pub fn mod_floor(&self, y: &Self) -> Self {
        if let (Word(a), Word(b)) = (&self.0, &y.0) {
            if let Some(r) = a.checked_rem(*b) {
                return Self(Word(if (a ^ b) < 0 && r != 0 { r + b } else { r }));
            }
        }
        Self::compact(self.wide().mod_floor(&y.wide()))
    }
}
impl Default for Integer {
    fn default() -> Self {
        Self::zero()
    }
}
impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Word(a), Word(b)) => a.cmp(b),
            (Wide(a), Wide(b)) => a.cmp(b),
            (Wide(a), _) => {
                if a.is_negative() {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
            (_, Wide(b)) => {
                if b.is_negative() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
        }
    }
}
impl PartialOrd for Integer {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl FromStr for Integer {
    type Err = num_bigint::ParseBigIntError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.parse::<i64>() {
            Ok(n) => Ok(Self(Word(n))),
            Err(_) => s.parse().map(Self::compact),
        }
    }
}
impl fmt::Display for Integer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Word(n) => n.fmt(f),
            Wide(n) => n.fmt(f),
        }
    }
}
macro_rules! from_word {
    ($($t:ty),*)=>{$(impl From<$t> for Integer { fn from(x:$t)->Self{Self(Word(x.into()))} })*};
}
from_word!(i32, i64, u8, u32);
impl From<i128> for Integer {
    fn from(n: i128) -> Self {
        match i64::try_from(n) {
            Ok(n) => Self(Word(n)),
            Err(_) => Self::compact(n.into()),
        }
    }
}
impl From<usize> for Integer {
    fn from(n: usize) -> Self {
        match i64::try_from(n) {
            Ok(n) => Self(Word(n)),
            Err(_) => Self::compact(n.into()),
        }
    }
}
macro_rules! binary {
    ($trait:ident,$op:ident,$fast:expr) => {
        impl $trait for &Integer {
            type Output = Integer;
            fn $op(self, b: Self) -> Integer {
                if let (Word(a), Word(b)) = (&self.0, &b.0) {
                    if let Some(v) = $fast(*a, *b) {
                        return Integer(Word(v));
                    }
                }
                Integer::compact(self.wide().$op(b.wide()))
            }
        }
    };
}
binary!(Add, add, i64::checked_add);
binary!(Sub, sub, i64::checked_sub);
binary!(Mul, mul, i64::checked_mul);
binary!(BitAnd, bitand, |a, b| Some(a & b));
binary!(BitOr, bitor, |a, b| Some(a | b));
binary!(BitXor, bitxor, |a, b| Some(a ^ b));
impl Neg for &Integer {
    type Output = Integer;
    fn neg(self) -> Integer {
        if let Some(n) = self.to_i64().and_then(i64::checked_neg) {
            return Integer(Word(n));
        }
        Integer::compact(-self.wide())
    }
}
impl Not for &Integer {
    type Output = Integer;
    fn not(self) -> Integer {
        match self.0 {
            Word(n) => Integer(Word(!n)),
            _ => Integer::compact(!self.wide()),
        }
    }
}
impl Shr<usize> for &Integer {
    type Output = Integer;
    fn shr(self, k: usize) -> Integer {
        match self.0 {
            Word(n) => Integer(Word(n >> k.min(63))),
            _ => Integer::compact(self.wide() >> k),
        }
    }
}
impl Shl<usize> for &Integer {
    type Output = Integer;
    fn shl(self, k: usize) -> Integer {
        if let Word(n) = self.0 {
            if k < 64 && (n << k) >> k == n {
                return Integer(Word(n << k));
            }
        }
        Integer::compact(self.wide() << k)
    }
}
impl<T: Into<Integer>> AddAssign<T> for Integer {
    fn add_assign(&mut self, x: T) {
        *self = &*self + &x.into()
    }
}
impl SubAssign<i32> for Integer {
    fn sub_assign(&mut self, x: i32) {
        *self = &*self - &x.into()
    }
}
