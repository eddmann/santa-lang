//! Unicode 15.1.0 properties. Data version is independent of rustc and the OS.
#[path = "ucd.rs"]
mod ucd;

fn flags(c: char) -> u16 {
    let n = c as usize;
    let page = ucd::INDEX[n >> 8] as usize;
    ucd::PROPS[page * 256 + (n & 255)]
}
pub fn digit(c: char) -> bool {
    flags(c) & 2048 != 0
}
pub fn space(c: char) -> bool {
    flags(c) & 1024 != 0
}
pub fn word(c: char) -> bool {
    flags(c) & 256 != 0
}

fn append(out: &mut String, c: char, table: &[(u32, &str)]) {
    match table.binary_search_by_key(&(c as u32), |v| v.0) {
        Ok(i) => out.push_str(table[i].1),
        Err(_) => out.push(c),
    }
}
pub fn upper(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        append(&mut out, c, ucd::UPPER)
    }
    out
}

pub fn lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut preceded_by_cased = false;
    for (pos, c) in s.char_indices() {
        if c == 'Σ'
            && preceded_by_cased
            && !s[pos + c.len_utf8()..]
                .chars()
                .find(|&ch| flags(ch) & 128 == 0)
                .is_some_and(|ch| flags(ch) & 64 != 0)
        {
            out.push('ς');
        } else {
            append(&mut out, c, ucd::LOWER)
        }
        if flags(c) & 128 == 0 {
            preceded_by_cased = flags(c) & 64 != 0;
        }
    }
    out
}

// An Indic consonant followed by one or more Linkers possibly interleaved
// with Extend characters can join the next consonant (GB9c).
fn indic_prefix(s: &str) -> bool {
    let mut linker = false;
    for c in s.chars().rev() {
        match flags(c) & 48 {
            16 => continue,
            48 => linker = true,
            32 => return linker,
            _ => break,
        }
    }
    false
}
fn emoji_prefix(s: &str) -> bool {
    s.chars()
        .rev()
        .skip(1)
        .find(|&c| flags(c) & 15 != 10)
        .is_some_and(|c| flags(c) & 512 != 0)
}

// Return borrowed UTF-8 slices. State for GB12/13 counts consecutive RI
// characters. Context lookbehind in GB9c and GB11 scans only the open cluster.
pub fn units(s: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut left = 0;
    let mut ri_count = 0;
    for (pos, c) in s.char_indices() {
        let prop = flags(c);
        let right = prop & 15;
        let split = match (left, right) {
            (2, 3) => false,
            (1..=3, _) | (_, 1..=3) => true,
            (4, 4 | 5 | 7 | 8) | (5 | 7, 5 | 6) | (6 | 8, 6) => false,
            (_, 9..=11) | (12, _) => false,
            (13, 13) => ri_count % 2 == 0,
            (9, _) if prop & 512 != 0 && emoji_prefix(&s[start..pos]) => false,
            _ if prop & 48 == 32 && indic_prefix(&s[start..pos]) => false,
            _ => true,
        };
        if split && pos > 0 {
            result.push(&s[start..pos]);
            start = pos;
        }
        ri_count = if right == 13 { ri_count + 1 } else { 0 };
        left = right;
    }
    if start < s.len() {
        result.push(&s[start..]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grapheme_and_case_contexts() {
        assert_eq!(
            units("🇬🇧🇩🇪e\u{301}👨‍👩‍👦\r\n"),
            ["🇬🇧", "🇩🇪", "e\u{301}", "👨‍👩‍👦", "\r\n"]
        );
        assert_eq!(upper("Straße"), "STRASSE");
        assert_eq!(lower("ΟΣ ΟΣΑ"), "ος οσα");
        assert!(word('\u{200d}') && digit('३') && space('\u{3000}'));
    }
}
