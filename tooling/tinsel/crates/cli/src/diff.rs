//! Line-based unified diffs. Hirschberg's split keeps auxiliary space
//! linear and gives deterministic matches even for repeated lines.
use std::io::{self, Write};

fn lengths(a: &[&str], b: &[&str], reverse: bool) -> Vec<usize> {
    let mut row = vec![0; b.len() + 1];
    for i in 0..a.len() {
        let mut diagonal = 0;
        let x = a[if reverse { a.len() - 1 - i } else { i }];
        for j in 0..b.len() {
            let old = row[j + 1];
            let y = b[if reverse { b.len() - 1 - j } else { j }];
            row[j + 1] = if x == y {
                diagonal + 1
            } else {
                row[j].max(old)
            };
            diagonal = old;
        }
    }
    row
}
fn matches(
    mut a: &[&str],
    mut b: &[&str],
    mut i: usize,
    mut j: usize,
    out: &mut Vec<(usize, usize)>,
) {
    while !a.is_empty() && !b.is_empty() && a[0] == b[0] {
        out.push((i, j));
        i += 1;
        j += 1;
        a = &a[1..];
        b = &b[1..];
    }
    let tail = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    a = &a[..a.len() - tail];
    b = &b[..b.len() - tail];
    if a.len() == 1 {
        if let Some(k) = b.iter().position(|x| *x == a[0]) {
            out.push((i, j + k))
        }
    } else if !a.is_empty() && !b.is_empty() {
        let mid = a.len() / 2;
        let split = {
            let l = lengths(&a[..mid], b, false);
            let r = lengths(&a[mid..], b, true);
            (0..=b.len())
                .max_by_key(|k| l[*k] + r[b.len() - *k])
                .unwrap()
        };
        matches(&a[..mid], &b[..split], i, j, out);
        matches(&a[mid..], &b[split..], i + mid, j + split, out)
    }
    for k in 0..tail {
        out.push((i + a.len() + k, j + b.len() + k))
    }
}
fn range(start: usize, count: usize) -> String {
    match count {
        0 => format!("{start},0"),
        1 => (start + 1).to_string(),
        _ => format!("{},{}", start + 1, count),
    }
}
pub fn unified(name: &str, old: &str, new: &str, out: &mut impl Write) -> io::Result<()> {
    let a: Vec<_> = old.split_inclusive('\n').collect();
    let b: Vec<_> = new.split_inclusive('\n').collect();
    let mut same = vec![];
    matches(&a, &b, 0, 0, &mut same);
    same.push((a.len(), b.len()));
    let mut rows = vec![];
    let (mut i, mut j) = (0, 0);
    for (x, y) in same {
        while i < x {
            rows.push(('-', a[i], i, j));
            i += 1
        }
        while j < y {
            rows.push(('+', b[j], i, j));
            j += 1
        }
        if x < a.len() {
            rows.push((' ', a[i], i, j));
            i += 1;
            j += 1
        }
    }
    writeln!(out, "--- {name}\n+++ {name}")?;
    let mut changes = rows
        .iter()
        .enumerate()
        .filter_map(|(k, r)| (r.0 != ' ').then_some(k))
        .peekable();
    while let Some(first) = changes.next() {
        let start = first.saturating_sub(3);
        let mut end = first + 4;
        while let Some(next) = changes.next_if(|n| *n <= end + 3) {
            end = next + 4
        }
        let hunk = &rows[start..end.min(rows.len())];
        let left = range(hunk[0].2, hunk.iter().filter(|r| r.0 != '+').count());
        let right = range(hunk[0].3, hunk.iter().filter(|r| r.0 != '-').count());
        writeln!(out, "@@ -{left} +{right} @@")?;
        for (sign, line, _, _) in hunk {
            write!(out, "{sign}{line}")?;
            if !line.ends_with('\n') {
                writeln!(out, "\n\\ No newline at end of file")?
            }
        }
    }
    Ok(())
}
