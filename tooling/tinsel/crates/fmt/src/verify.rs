use crate::{lexer::Token, parser::Node, Error, Result};

// Token boundaries in the lossless tree shift when punctuation is
// normalised. Number them by the non-separator tokens to compare spans.
fn ordinals(t: &[Token]) -> Vec<usize> {
    let mut index = vec![0];
    for tok in t {
        let keep = !matches!(tok.text, "," | ";");
        index.push(index.last().unwrap() + usize::from(keep))
    }
    index
}
/// The token at which two trees first differ.
fn difference(a: &Node, b: &Node, left: &[usize], right: &[usize]) -> Option<usize> {
    if a.kind != b.kind
        || left[a.start] != right[b.start]
        || left[a.end] != right[b.end]
        || a.kids.len() != b.kids.len()
    {
        return Some(a.start);
    }
    let mut kids = a.kids.iter().zip(&b.kids);
    kids.find_map(|(x, y)| difference(x, y, left, right))
}
fn words<'a>(t: &'a [Token]) -> impl Iterator<Item = &'a str> {
    t.iter()
        .map(|x| x.text)
        .filter(|x| !matches!(*x, "," | ";"))
}
/// Only the first comment after a token can end its line. One that followed
/// a separator as well has to move to a line of its own, as does one after a
/// separator that nothing precedes.
fn comments<'a>(
    t: &'a [Token],
    index: &'a [usize],
) -> impl Iterator<Item = (usize, bool, &'a str)> {
    let mut last = None;
    t.iter().zip(index).flat_map(move |(tok, &pos)| {
        let list = tok.comments.iter().map(|c| {
            let first = last.replace(pos) != Some(pos);
            (pos, c.trailing && first && pos > 0, c.body())
        });
        list.collect::<Vec<_>>()
    })
}
pub fn check(src: &str, (t, a): (&[Token], &Node), (u, b): (&[Token], &Node)) -> Result<()> {
    let l = ordinals(t);
    let r = ordinals(u);
    let changed = if words(t).ne(words(u)) {
        Some(0)
    } else {
        difference(a, b, &l, &r)
    };
    if let Some(i) = changed {
        let message = "formatting would change program structure";
        return Err(Error::at(src, t[i].offset, "Format", message));
    }
    if comments(t, &l).ne(comments(u, &r)) {
        let mut pairs = comments(t, &l).zip(comments(u, &r));
        let pos = pairs.find(|(x, y)| x != y).map_or(0, |(x, _)| x.0);
        let i = l.iter().position(|&n| n == pos).unwrap();
        let message = "formatting would change comments";
        return Err(Error::at(src, t[i].offset, "Format", message));
    }
    Ok(())
}
