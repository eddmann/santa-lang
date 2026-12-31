//! Unicode 15.1, default full casing and extended grapheme boundaries.
//! Generated data layout and provenance in tools/unicode.py.
use std::{cell::OnceCell, ops::Deref, rc::Rc};

fn lookup(table: &[u8], stride: usize, c: char) -> &[u8] {
    let mut lo = 0;
    let mut hi = table.len() / stride;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if scalar(&table[mid * stride..]) <= c as u32 {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    &table[lo.saturating_sub(1) * stride..]
}
fn scalar(d: &[u8]) -> u32 {
    u32::from_le_bytes(d[..4].try_into().unwrap())
}
pub fn flags(c: char) -> u16 {
    let row = lookup(include_bytes!("../unicode/properties.bin"), 6, c);
    u16::from_le_bytes([row[4], row[5]])
}
pub fn case(s: &str, upper: bool) -> String {
    let mut result = String::new();
    for (i, c) in s.char_indices() {
        if !upper && c == 'Σ' {
            let significant = |c: &char| flags(*c) & 2048 == 0;
            let cased = |c| flags(c) & 1024 != 0;
            if s[..i].chars().rev().find(significant).is_some_and(cased)
                && !s[i + c.len_utf8()..]
                    .chars()
                    .find(significant)
                    .is_some_and(cased)
            {
                result.push('ς');
                continue;
            }
        }
        let row = lookup(include_bytes!("../unicode/case.bin"), 28, c);
        if scalar(row) != c as u32 {
            result.push(c);
            continue;
        }
        let offset = if upper { 4 } else { 16 };
        for j in (offset..offset + 12).step_by(4) {
            let k = scalar(&row[j..]);
            if k != 0 {
                result.push(char::from_u32(k).unwrap())
            }
        }
    }
    result
}

fn boundaries(s: &str) -> Vec<usize> {
    // Growing step by step would need up to three times as much.
    let mut b = Vec::with_capacity(s.chars().count() + 1);
    b.push(0);
    let mut prev = 0;
    let mut ri = false;
    let mut emoji = false;
    let mut zwj = false;
    let mut indic = 0;
    for (i, c) in s.char_indices() {
        let prop = flags(c);
        let g = prop & 15;
        let pict = prop & 16 != 0;
        let incb = (prop >> 5) & 3;
        let join = match (prev, g) {
            (1, 2) => true,                                                     // GB3
            (1..=3, _) | (_, 1..=3) => false,                                   // GB4-5
            (9, 9 | 10 | 12 | 13) | (10 | 12, 10 | 11) | (11 | 13, 11) => true, // GB6-8
            (_, 4 | 5 | 8) | (7, _) => true,                                    // GB9-9b
            _ if incb == 1 && indic == 2 => true,                               // GB9c
            _ if pict && zwj => true,                                           // GB11
            (_, 6) if ri => true,                                               // GB12-13
            _ => false,
        };
        if i > 0 && !join {
            b.push(i)
        }
        ri = g == 6 && !ri;
        zwj = emoji && g == 5;
        emoji = pict || (emoji && g == 4);
        indic = match incb {
            1 => 1,
            2 if indic != 0 => 2,
            3 => indic,
            _ => 0,
        };
        prev = g;
    }
    if !s.is_empty() {
        b.push(s.len())
    }
    b
}
struct Source {
    bytes: String,
    units: OnceCell<Vec<usize>>,
}
#[derive(Clone)]
pub struct Text {
    src: Rc<Source>,
    start: usize,
    end: usize,
    first: usize,
    limit: usize,
}
impl Text {
    pub fn new(s: impl Into<String>) -> Self {
        let bytes = s.into();
        Self {
            start: 0,
            end: bytes.len(),
            first: 0,
            limit: usize::MAX,
            src: Rc::new(Source {
                bytes,
                units: OnceCell::new(),
            }),
        }
    }
    pub fn into_string(self) -> String {
        if self.start == 0 && self.end == self.src.bytes.len() {
            match Rc::try_unwrap(self.src) {
                Ok(src) => src.bytes,
                Err(src) => src.bytes.clone(),
            }
        } else {
            self.to_string()
        }
    }
    fn indices(&self) -> &[usize] {
        let all = self.src.units.get_or_init(|| boundaries(&self.src.bytes));
        &all[self.first..=self.limit.min(all.len() - 1)]
    }
    pub fn count(&self) -> usize {
        self.indices().len() - 1
    }
    pub fn slice(&self, start: usize, end: usize) -> Self {
        let b = self.indices();
        let end = end.max(start);
        let lo = b[start];
        let hi = b[end];
        // Detach at geometric thresholds, so repeated public uncons tails
        // cannot pin the complete input or repeatedly copy long suffixes.
        if hi == lo || self.src.bytes.len() >= 65536 && hi - lo < self.src.bytes.len() / 8 {
            return Self::new(&self.src.bytes[lo..hi]);
        }
        Self {
            src: self.src.clone(),
            start: lo,
            end: hi,
            first: self.first + start,
            limit: self.first + end,
        }
    }
}
impl Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.src.bytes[self.start..self.end]
    }
}
