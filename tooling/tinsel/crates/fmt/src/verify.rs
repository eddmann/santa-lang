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
fn same(a: &Node, b: &Node, left: &[usize], right: &[usize]) -> bool {
    a.kind == b.kind
        && left[a.start] == right[b.start]
        && left[a.end] == right[b.end]
        && a.kids.len() == b.kids.len()
        && a.kids
            .iter()
            .zip(&b.kids)
            .all(|(x, y)| same(x, y, left, right))
}
fn words<'a>(t: &'a [Token]) -> impl Iterator<Item = &'a str> {
    t.iter()
        .map(|x| x.text)
        .filter(|x| !matches!(*x, "," | ";"))
}
fn comments<'a>(
    t: &'a [Token],
    index: &'a [usize],
) -> impl Iterator<Item = (usize, bool, &'a str)> {
    t.iter().zip(index).flat_map(|(tok, &pos)| {
        tok.comments
            .iter()
            .map(move |c| (pos, c.trailing, c.body()))
    })
}
pub fn check(src: &str, (t, a): (&[Token], &Node), (u, b): (&[Token], &Node)) -> Result<()> {
    let l = ordinals(t);
    let r = ordinals(u);
    if words(t).ne(words(u)) || !same(a, b, &l, &r) {
        return Err(Error::at(
            src,
            0,
            "formatting would change program structure",
        ));
    }
    if comments(t, &l).ne(comments(u, &r)) {
        return Err(Error::at(src, 0, "formatting would change comments"));
    }
    Ok(())
}
