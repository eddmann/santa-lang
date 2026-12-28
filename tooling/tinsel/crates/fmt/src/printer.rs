//! Plan the flat and broken alternatives bottom-up, then choose breaks
//! outside in. Token spelling is read only from the lossless input.
use crate::lexer::{Comment, Token};
use crate::parser::{Kind::*, Node, COALESCE, COMPOSE, PIPE};
const WIDTH: usize = 88;
const HARD: usize = WIDTH + 1;

#[derive(Clone, Copy)]
enum Gap {
    Tight,
    Space,
    Line(usize),
    Blank(usize),
}
use Gap::*;
#[derive(Clone)]
struct Slot {
    gap: Gap,
    suffix: &'static str,
    // Indent for comments when no explicit line break was selected.
    level: usize,
    closing: bool,
}

/// Whether a broken chain starts its lines with the operator.
fn leading(level: u8) -> bool {
    matches!(level, PIPE | COMPOSE | COALESCE)
}
struct Doc<'a> {
    n: &'a Node,
    kids: Vec<Doc<'a>>,
    flat: usize,
    has_lambda: bool,
}
impl std::ops::Deref for Doc<'_> {
    type Target = Node;
    fn deref(&self) -> &Node {
        self.n
    }
}
impl Doc<'_> {
    fn chain(&self) -> bool {
        matches!(self.kind, Binary(level) if leading(level))
    }
    fn fits(&self, column: usize, after: usize) -> bool {
        column + self.flat + after <= WIDTH
    }
    fn definition(&self) -> bool {
        matches!(self.kind, Binding | Section)
    }
}

struct Plan<'a> {
    t: &'a [Token<'a>],
    slots: Vec<Slot>,
    /// Tokens with an intentional blank line before them, or before the
    /// comments attached to them.
    blanks: Vec<bool>,
}
fn separator(t: &Token) -> bool {
    matches!(t.text, "," | ";")
}
/// Separators move to the end of the preceding item, so a blank line on
/// either side of one belongs to the next item.
fn blanks(t: &[Token]) -> Vec<bool> {
    let mut found = None;
    let mut blank = false;
    t.iter()
        .map(|tok| {
            for c in tok.comments.iter().filter(|c| !c.trailing) {
                found.get_or_insert(blank || c.blank_before);
            }
            blank |= tok.blank;
            if separator(tok) {
                return false;
            }
            let before = std::mem::take(&mut blank);
            found.take().unwrap_or(before)
        })
        .collect()
}
impl<'a> Plan<'a> {
    fn tight(&mut self, i: usize) {
        // `! ==` and `.. ==` would otherwise read as != and ..=.
        if self.text(i) != "==" || !matches!(self.text(i - 1), "!" | "..") {
            self.slots[i].gap = Tight
        }
    }
    fn text(&self, i: usize) -> &str {
        self.t[i].text
    }
    fn build(&mut self, n: &'a Node) -> Doc<'a> {
        let (s, e) = (n.start, n.end);
        let mut hard = false;
        let kids: Vec<_> = n.kids.iter().map(|kid| self.build(kid)).collect();
        let has_lambda = n.kind == Lambda || kids.iter().any(|kid| kid.has_lambda);
        let last = e.saturating_sub(1);
        match n.kind {
            Root => hard = true,
            Block | AmbiguousBlock => {
                hard = kids.len() > 1;
                if n.kind == AmbiguousBlock && kids.len() <= 1 {
                    // In expression position {} and {expr} denote sets.
                    // Only transfers and sections already force a block.
                    match kids.first() {
                        Some(x) if !matches!(x.kind, Transfer | Section) => {
                            self.slots[x.end - 1].suffix = ";"
                        }
                        None => self.slots[s].suffix = " ;",
                        _ => {}
                    }
                }
                if kids.is_empty() && n.kind == Block {
                    self.tight(last)
                }
                self.slots[last].closing = true;
            }
            List | Set | Dictionary | Arguments | Params => {
                if e > s + 1 {
                    self.slots[last].closing = true;
                    if n.kind != Params || !kids.is_empty() {
                        self.tight(last);
                        self.tight(s + 1)
                    }
                    hard = self.text(last - 1) == ","
                        || kids.iter().skip(1).any(|x| self.blanks[x.start]);
                    for x in kids.iter().take(kids.len().saturating_sub(1)) {
                        self.slots[x.end - 1].suffix = ","
                    }
                }
            }
            Group | Tag | Index => {
                let inside = kids.last().unwrap().start;
                self.tight(inside);
                if n.kind != Group {
                    self.tight(inside - 1)
                }
                self.tight(last);
                self.slots[last].closing = true
            }
            Call => self.tight(kids[1].start),
            Prefix | Attribute => self.tight(s + 1),
            Entry => self.tight(kids[0].end),
            Section => {
                let name = &kids[kids.len() - 2];
                self.tight(name.end);
                // An empty required block stays {}, even in a test (§9).
                let filled = !kids.last().unwrap().kids.is_empty();
                hard = kids.len() == 3 || self.text(name.start) == "test" && filled;
            }
            Range => {
                self.tight(kids[0].end);
                if kids.len() > 1 {
                    self.tight(kids[1].start)
                }
            }
            Binary(level) => {
                // The input is the first child. Two short stages can share a
                // line unless the pipeline also defines a callback.
                hard = level == PIPE && (kids.len() > 3 || (kids.len() == 3 && has_lambda));
                for pair in kids.windows(2) {
                    // The one place a broken layout can put a blank line.
                    let marker = if leading(level) {
                        pair[0].end
                    } else {
                        pair[1].start
                    };
                    for i in pair[0].end..=pair[1].start {
                        if self.t[i].comments.is_empty() && self.blanks[i] {
                            self.blanks[i] = false;
                            self.blanks[marker] = true;
                            hard = true;
                        }
                    }
                }
                for x in kids.iter().skip(1) {
                    if self.text(x.start - 1) == "`" {
                        self.tight(x.start - 1);
                        self.tight(x.start - 2)
                    }
                }
            }
            If => hard = kids.last().unwrap().kind == If,
            Match => {
                hard = kids.len() > 1;
                self.slots[last].closing = true;
                if !hard {
                    self.tight(last)
                }
            }
            _ => {}
        }
        // Each node accounts for direct punctuation and spacing only.
        // Its parent accounts for the gap before it and any final suffix.
        let mut width = 0;
        let mut i = s;
        let mut children = kids.iter().peekable();
        while i < e {
            let token = &self.t[i];
            if i > s {
                if !token.comments.is_empty() {
                    hard = true
                }
                if matches!(self.slots[i].gap, Space) && !matches!(token.text, "," | ";") {
                    width += 1
                }
            }
            if children.peek().is_some_and(|x| x.start == i) {
                let kid = children.next().unwrap();
                width += kid.flat;
                i = kid.end;
            } else {
                if token.text.contains(['\r', '\n']) {
                    hard = true
                }
                if !matches!(token.text, "," | ";") {
                    width += token.text.chars().count()
                }
                i += 1;
            }
            if i < e {
                width += self.slots[i - 1].suffix.len()
            }
        }
        Doc {
            n,
            kids,
            has_lambda,
            flat: if hard { HARD } else { width.min(HARD) },
        }
    }
    fn line(&mut self, i: usize, level: usize, blank: bool) {
        self.slots[i].gap = if blank { Blank(level) } else { Line(level) };
    }
    fn gap(&self, i: usize) -> usize {
        usize::from(matches!(self.slots[i].gap, Space))
    }
    fn items(&mut self, d: &Doc, level: usize, top: bool) {
        let mut prev = false;
        for (i, x) in d.kids.iter().enumerate() {
            let here = top && x.kind == Section;
            let blank = i > 0 && (self.blanks[x.start] || here || prev);
            self.line(x.start, level, blank);
            let multi = self.layout(x, level, level, 0, false);
            prev = here || top && multi && x.definition();
            if prev && i > 0 {
                self.line(x.start, level, true)
            }
        }
    }
    // Return whether the node actually spans multiple lines. Columns and
    // indent levels are measured in scalar columns, including the margin.
    fn layout(&mut self, d: &Doc, ind: usize, col: usize, after: usize, force: bool) -> bool {
        let k = &d.kids;
        let last = d.end.saturating_sub(1);
        let deeper = ind + 2;
        if !force && d.fits(col, after) && d.kind != Root {
            return false;
        }
        // The innermost broken group owns otherwise unpositioned comments.
        for slot in &mut self.slots[d.start..d.end] {
            slot.level = ind
        }
        match d.kind {
            Root => self.items(d, 0, true),
            Atom => return self.text(d.start).contains(['\r', '\n']),
            Block | AmbiguousBlock => {
                self.items(d, deeper, false);
                self.line(last, ind, false)
            }
            List | Set | Dictionary | Params | Arguments => {
                if last == d.start || k.is_empty() && self.t[last].comments.is_empty() {
                    return false;
                }
                for (j, x) in k.iter().enumerate() {
                    self.line(x.start, deeper, j > 0 && self.blanks[x.start]);
                    self.slots[x.end - 1].suffix = ",";
                    self.layout(x, deeper, deeper, 1, false);
                }
                self.line(last, ind, false)
            }
            Call | Trailing => {
                let receiver = &k[0];
                let tail = &k[1];
                let gap = self.gap(tail.start);
                let left = self.layout(receiver, ind, col, gap + 1, false);
                let at = if left {
                    ind + 1 + gap
                } else {
                    col + receiver.flat + gap
                };
                return self.layout(tail, ind, at, after, false) || left;
            }
            Group | Tag | Index => {
                let inner = k.last().unwrap();
                let mut start = col;
                let mut wrapped = false;
                if d.kind == Index {
                    wrapped = self.layout(&k[0], ind, col, 1, false);
                    start = if wrapped { ind + 1 } else { col + k[0].flat }
                } else if d.kind == Tag {
                    start += self.text(d.start).chars().count()
                }
                if inner.fits(start + 1, 1 + after)
                    && self.t[inner.start].comments.is_empty()
                    && self.t[last].comments.is_empty()
                {
                    return wrapped;
                }
                self.line(inner.start, deeper, false);
                self.layout(inner, deeper, deeper, 0, false);
                self.line(last, ind, false)
            }
            Prefix => {
                let x = &k[0];
                return self.layout(x, ind, col + self.text(d.start).len(), after, false);
            }
            Range => {
                let op = self.text(k[0].end).len();
                let l = self.layout(&k[0], ind, col, op, false);
                let r = k.get(1).is_some_and(|x| {
                    self.layout(
                        x,
                        ind,
                        if l {
                            ind + 1 + op
                        } else {
                            col + k[0].flat + op
                        },
                        after,
                        false,
                    )
                });
                return l || r;
            }
            Binding | Transfer | Import | Section | Entry => {
                let rhs = k.last().unwrap();
                let mut start = col;
                let mut broken = false;
                let mut test = false;
                match d.kind {
                    Transfer | Import => start += self.text(d.start).len() + 1,
                    Section => {
                        let name = &k[k.len() - 2];
                        if k.len() == 3 {
                            self.line(name.start, ind, false);
                            broken = true
                        }
                        test = self.text(name.start) == "test" && !rhs.kids.is_empty();
                        start += self.text(name.start).len() + 2
                    }
                    _ => {
                        let lhs = &k[0];
                        let prefix = if lhs.start == d.start {
                            0
                        } else if lhs.start == d.start + 1 {
                            4
                        } else {
                            8
                        };
                        let suffix = if d.kind == Entry { 2 } else { 3 };
                        broken = self.layout(lhs, ind, col + prefix, suffix - 1, false);
                        start = if broken {
                            ind + 1
                        } else {
                            col + prefix + lhs.flat
                        };
                        start += suffix
                    }
                }
                let multiline = !rhs.fits(start, after);
                let literal = rhs.kind == Atom
                    && self.text(rhs.start).starts_with('"')
                    && self.text(rhs.start).contains(['\r', '\n'])
                    && self
                        .text(rhs.start)
                        .split(['\r', '\n'])
                        .next()
                        .unwrap()
                        .chars()
                        .count()
                        + start
                        <= WIDTH;
                let move_down = !self.t[rhs.start].comments.is_empty()
                    || multiline
                        && !literal
                        && (rhs.chain()
                            || d.kind == Section && rhs.kind != Block
                            || !matches!(
                                rhs.kind,
                                Call | Trailing
                                    | List
                                    | Dictionary
                                    | Set
                                    | Block
                                    | AmbiguousBlock
                                    | If
                                    | Match
                                    | Lambda
                            ) && rhs.fits(deeper, after));
                let body_indent = if move_down {
                    self.line(rhs.start, deeper, false);
                    start = deeper;
                    broken = true;
                    deeper
                } else {
                    ind
                };
                return self.layout(
                    rhs,
                    body_indent,
                    start,
                    after,
                    test && rhs.kind == Block || move_down && rhs.chain(),
                ) || broken;
            }
            Binary(_) => {
                let lead = d.chain();
                for (i, x) in k.iter().enumerate() {
                    let pos = if i == 0 {
                        col
                    } else {
                        let marker = if lead { k[i - 1].end } else { x.start };
                        self.line(marker, deeper, self.blanks[marker]);
                        deeper + if lead { 3 } else { 0 }
                    };
                    let suffix = if i == k.len() - 1 {
                        after
                    } else if lead {
                        0
                    } else {
                        self.t[x.end..k[i + 1].start]
                            .iter()
                            .map(|tok| tok.text.chars().count())
                            .sum::<usize>()
                            + 1
                    };
                    self.layout(x, if i == 0 { ind } else { deeper }, pos, suffix, false);
                }
            }
            Lambda => {
                let header = self.layout(
                    &k[0],
                    ind,
                    col,
                    if k[1].kind == Block { 2 } else { 0 },
                    false,
                );
                let at = if header { ind + 2 } else { col + k[0].flat + 1 };
                let body = &k[1];
                if !body.fits(at, after) && !matches!(body.kind, Block | Match | If) {
                    self.line(body.start, deeper, false);
                    self.layout(body, deeper, deeper, after, body.chain());
                } else {
                    return self.layout(body, ind, at, after, false) || header;
                }
            }
            If => {
                let mut branch = d;
                let mut at = col;
                loop {
                    let pieces = &branch.kids;
                    self.layout(&pieces[0], ind, at + 3, 2, false);
                    self.layout(&pieces[1], ind, ind, 0, true);
                    match pieces.get(2) {
                        Some(x) if x.kind == If => {
                            branch = x;
                            at = ind + 7
                        }
                        Some(x) => {
                            self.layout(x, ind, ind + 7, after, true);
                            break;
                        }
                        None => break,
                    }
                }
            }
            Match => {
                self.layout(&k[0], ind, col + 6, 2, false);
                for (i, arm) in k.iter().enumerate().skip(1) {
                    self.line(arm.start, deeper, i > 1 && self.blanks[arm.start]);
                    self.layout(arm, deeper, deeper, 0, false);
                }
                if k.len() > 1 || !self.t[last].comments.is_empty() {
                    self.line(last, ind, false)
                }
            }
            Arm => {
                let pattern = self.layout(&k[0], ind, col, if k.len() > 2 { 3 } else { 2 }, false);
                let mut at = if pattern {
                    ind + 2
                } else {
                    col + k[0].flat + 1
                };
                if k.len() > 2 {
                    if !k[1].fits(at + 3, 2) {
                        self.line(k[1].start, deeper, false);
                        let broken = self.layout(&k[1], deeper, deeper, 2, false);
                        at = if broken {
                            deeper + 2
                        } else {
                            deeper + k[1].flat + 1
                        }
                    } else {
                        at += k[1].flat + 4
                    }
                }
                self.layout(k.last().unwrap(), ind, at, 0, false);
            }
            Attribute => return false,
        }
        true
    }

    fn emit(&self) -> Layout {
        let mut out = String::new();
        let mut marks = vec![];
        // Comments since the last token, each with whether a blank line
        // precedes it. Only the first can stay at the end of a line.
        let mut comments: Vec<(&Comment, bool)> = vec![];
        let mut pending = false;
        for (i, (tok, slot)) in self.t.iter().zip(&self.slots).enumerate() {
            for c in &tok.comments {
                let standalone = !c.trailing || !comments.is_empty();
                let before = c.blank_before || standalone && std::mem::take(&mut pending);
                comments.push((c, before));
            }
            pending |= tok.blank;
            if separator(tok) {
                continue;
            }
            let before = std::mem::take(&mut pending);
            let (level, mut blank) = match slot.gap {
                Line(n) => (n, false),
                Blank(n) => (n, true),
                _ => (slot.level, false),
            };
            let mut line = matches!(slot.gap, Line(_) | Blank(_));
            let previous_opener = out.is_empty() || out.ends_with(['[', '(', '{']);
            let had_comments = !comments.is_empty();
            for (j, (c, before)) in comments.drain(..).enumerate() {
                if j == 0 && c.trailing && !out.is_empty() {
                    out.push_str("  ")
                } else {
                    newline(
                        &mut out,
                        level + if slot.closing { 2 } else { 0 },
                        (j > 0 || !previous_opener) && (blank || before),
                    );
                    blank = false;
                }
                out.push_str("//");
                if !c.body().is_empty() {
                    out.push(' ');
                    out.push_str(c.body())
                }
                line = true;
            }
            blank |= had_comments && before && !slot.closing;
            if tok.text.is_empty() {
                break;
            }
            if line {
                newline(&mut out, level, blank)
            } else if matches!(slot.gap, Space) && !out.is_empty() {
                out.push(' ')
            }
            marks.push((out.len(), i));
            out.push_str(tok.text);
            out.push_str(slot.suffix);
        }
        out.push('\n');
        Layout { text: out, marks }
    }
}
/// A candidate, and where it put each token.
pub struct Layout {
    pub text: String,
    marks: Vec<(usize, usize)>,
}
impl Layout {
    /// The source token at or before an offset in the candidate.
    pub fn token(&self, offset: usize) -> usize {
        let next = self.marks.partition_point(|&(at, _)| at <= offset);
        self.marks[..next].last().map_or(0, |&(_, i)| i)
    }
}
fn newline(out: &mut String, level: usize, blank: bool) {
    if !out.is_empty() {
        out.push('\n');
        if blank {
            out.push('\n')
        }
    }
    out.extend(std::iter::repeat_n(' ', level));
}
pub fn print(t: &[Token], root: &Node) -> Layout {
    let mut plan = Plan {
        t,
        blanks: blanks(t),
        slots: vec![
            Slot {
                gap: Space,
                suffix: "",
                level: 0,
                closing: false
            };
            t.len()
        ],
    };
    let doc = plan.build(root);
    plan.layout(&doc, 0, 0, 0, false);
    plan.emit()
}
