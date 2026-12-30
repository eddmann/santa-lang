//! The portable pattern language has capture-reset and empty-iteration
//! semantics that differ from Rust's common regex libraries. A LIFO choice
//! stack restores all state, including capture slots, on backtracking.
use super::*;
use std::ops::Range;

#[derive(Clone)]
enum Test {
    Char(char),
    Class(u16, bool),
    Interval(char, char),
    Any,
}
impl Test {
    fn matches(&self, c: char) -> bool {
        match *self {
            Self::Char(x) => c == x,
            Self::Class(mask, inv) => (text::flags(c) & mask != 0) != inv,
            Self::Interval(a, b) => a <= c && c <= b,
            Self::Any => c != '\n',
        }
    }
}
type Pattern = Vec<Vec<Term>>;
struct Term {
    atom: Atom,
    min: usize,
    max: usize,
    greedy: bool,
    groups: Range<usize>,
}
enum Atom {
    Assert(char),
    One(Vec<Test>, bool),
    Group(Option<usize>, Pattern),
}

struct Parser {
    s: Vec<char>,
    i: usize,
    groups: usize,
}
/// The code of the Santa error.
type Parsed<T> = std::result::Result<T, &'static str>;
impl Parser {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn next(&mut self) -> Parsed<char> {
        let c = self.peek().ok_or("Regex")?;
        self.i += 1;
        Ok(c)
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, c: char) -> Parsed<()> {
        self.eat(c).then_some(()).ok_or("Regex")
    }
    fn escaped(&mut self) -> Parsed<Test> {
        let c = self.next()?;
        Ok(match c {
            'n' => Test::Char('\n'),
            'r' => Test::Char('\r'),
            'f' => Test::Char('\x0c'),
            't' => Test::Char('\t'),
            'd' | 'D' => Test::Class(128, c == 'D'),
            's' | 'S' => Test::Class(512, c == 'S'),
            'w' | 'W' => Test::Class(256, c == 'W'),
            _ if "\\.^$|?*+()[]{}-/".contains(c) => Test::Char(c),
            _ => return Err("Regex"),
        })
    }
    fn element(&mut self) -> Parsed<Test> {
        if self.eat('\\') {
            self.escaped()
        } else {
            self.next().map(Test::Char)
        }
    }
    fn class(&mut self) -> Parsed<Atom> {
        let inv = self.eat('^');
        let mut terms = vec![];
        while !self.eat(']') {
            if !terms.is_empty() && self.peek() == Some('-') && self.s.get(self.i + 1) != Some(&']')
            {
                return Err("Regex");
            }
            let first = self.element()?;
            if self.peek() == Some('-') && self.s.get(self.i + 1) != Some(&']') {
                self.i += 1;
                let (Test::Char(a), Test::Char(b)) = (first, self.element()?) else {
                    return Err("Regex");
                };
                if b < a {
                    return Err("Regex");
                }
                terms.push(Test::Interval(a, b));
            } else {
                terms.push(first)
            }
        }
        if terms.is_empty() {
            return Err("Regex");
        }
        Ok(Atom::One(terms, inv))
    }
    fn atom(&mut self, depth: usize) -> Parsed<Atom> {
        let c = self.next()?;
        Ok(match c {
            '^' | '$' => Atom::Assert(c),
            '.' => Atom::One(vec![Test::Any], false),
            '(' => {
                let id = if self.eat('?') {
                    self.need(':')?;
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups - 1)
                };
                let inner = self.pattern(depth + 1)?;
                self.need(')')?;
                Atom::Group(id, inner)
            }
            '[' => self.class()?,
            '\\' if matches!(self.peek(), Some('b' | 'B')) => Atom::Assert(self.next()?),
            '\\' => Atom::One(vec![self.escaped()?], false),
            '?' | '*' | '+' | '{' | '}' | ']' => return Err("Regex"),
            _ => Atom::One(vec![Test::Char(c)], false),
        })
    }
    fn number(&mut self) -> Parsed<usize> {
        let start = self.i;
        let mut n = 0usize;
        while let Some(c @ '0'..='9') = self.peek() {
            self.i += 1;
            n = n
                .saturating_mul(10)
                .saturating_add(c as usize - '0' as usize)
        }
        if self.i == start {
            Err("Regex")
        } else {
            Ok(n)
        }
    }
    fn pattern(&mut self, depth: usize) -> Parsed<Pattern> {
        if depth > 512 {
            return Err("Resource");
        }
        let mut alts = vec![];
        loop {
            let mut seq = vec![];
            while !matches!(self.peek(), None | Some(')' | '|')) {
                let start = self.groups;
                let atom = self.atom(depth)?;
                let mut repeat = true;
                let (min, max) = match self.peek() {
                    Some('?') => {
                        self.i += 1;
                        (0, 1)
                    }
                    Some('*') => {
                        self.i += 1;
                        (0, usize::MAX)
                    }
                    Some('+') => {
                        self.i += 1;
                        (1, usize::MAX)
                    }
                    Some('{') => {
                        self.i += 1;
                        let min = self.number()?;
                        let max = if !self.eat(',') {
                            min
                        } else if self.peek() == Some('}') {
                            usize::MAX
                        } else {
                            self.number()?
                        };
                        self.need('}')?;
                        if min > max {
                            return Err("Regex");
                        }
                        (min, max)
                    }
                    _ => {
                        repeat = false;
                        (1, 1)
                    }
                };
                if repeat && matches!(atom, Atom::Assert(_)) {
                    return Err("Regex");
                }
                let greedy = !repeat || !self.eat('?');
                seq.push(Term {
                    atom,
                    min,
                    max,
                    greedy,
                    groups: start..self.groups,
                });
            }
            alts.push(seq);
            if !self.eat('|') {
                return Ok(alts);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Task<'a> {
    Choose(&'a Pattern),
    Seq(&'a [Term]),
    Repeat(&'a Term, usize),
    After(&'a Term, usize, usize),
    End(usize, usize),
}
#[derive(Clone)]
struct Path<'a> {
    todo: Vec<Task<'a>>,
    i: usize,
    caps: Vec<Option<Range<usize>>>,
}
fn attempt<'a>(
    pat: &'a Pattern,
    source: &[char],
    i: usize,
    n: usize,
    p: Pos,
) -> Result<Option<Path<'a>>> {
    use Task::*;
    let mut pending = vec![Path {
        todo: vec![Choose(pat)],
        i,
        caps: vec![None; n],
    }];
    'search: while let Some(mut path) = pending.pop() {
        while let Some(task) = path.todo.pop() {
            memory::need(0, p)?;
            if pending.len() > 1_000_000 {
                let why = "The search for this pattern takes too many steps.";
                return Err(Error::new("Resource", p).because(why));
            }
            match task {
                Choose(alts) => {
                    for seq in alts[1..].iter().rev() {
                        let mut other = path.clone();
                        other.todo.push(Seq(seq));
                        pending.push(other)
                    }
                    path.todo.push(Seq(&alts[0]))
                }
                Seq([]) => (),
                Seq([term, rest @ ..]) => {
                    if !rest.is_empty() {
                        path.todo.push(Seq(rest))
                    }
                    path.todo.push(Repeat(term, 0))
                }
                After(t, n, start) => {
                    if (path.i != start || n < t.min) && n < t.max {
                        path.todo.push(Repeat(t, n))
                    }
                }
                End(id, start) => path.caps[id] = Some(start..path.i),
                Repeat(t, n) => {
                    if n >= t.max {
                        continue;
                    }
                    let stop = (n >= t.min).then(|| path.clone());
                    if let Some(other) = &stop {
                        if t.greedy {
                            pending.push(other.clone())
                        }
                    }
                    path.caps[t.groups.clone()].fill(None);
                    if n + 1 < t.max {
                        path.todo.push(After(t, n + 1, path.i))
                    }
                    match &t.atom {
                        Atom::Assert(c) => {
                            let word = |c: &char| text::flags(*c) & 256 != 0;
                            let ok = match c {
                                '^' => path.i == 0,
                                '$' => path.i == source.len(),
                                _ => {
                                    let left = path.i > 0 && word(&source[path.i - 1]);
                                    let right = source.get(path.i).is_some_and(word);
                                    (left != right) == (*c == 'b')
                                }
                            };
                            if !ok {
                                continue 'search;
                            }
                        }
                        Atom::One(tests, inv) => {
                            if !source
                                .get(path.i)
                                .is_some_and(|c| tests.iter().any(|test| test.matches(*c)) != *inv)
                            {
                                if !t.greedy {
                                    if let Some(done) = stop {
                                        path = done;
                                        continue;
                                    }
                                }
                                continue 'search;
                            }
                            path.i += 1
                        }
                        Atom::Group(id, sub) => {
                            if let Some(id) = id {
                                path.todo.push(End(*id, path.i))
                            }
                            path.todo.push(Choose(sub))
                        }
                    }
                    if !t.greedy {
                        if let Some(done) = stop {
                            pending.push(path);
                            path = done
                        }
                    }
                }
            }
        }
        return Ok(Some(path));
    }
    Ok(None)
}
pub fn search(pat: &str, s: &str, all: bool, p: Pos) -> Result<Value> {
    let mut parser = Parser {
        s: pat.chars().collect(),
        i: 0,
        groups: 0,
    };
    let pattern = parser.pattern(0).map_err(|code| Error::new(code, p))?;
    if parser.peek().is_some() {
        return Err(Error::new("Regex", p));
    }
    let source: Vec<_> = s.chars().collect();
    let string = |range: Range<usize>| Value::string(source[range].iter().collect::<String>());
    let mut matches = vec![];
    let mut i = 0;
    while i <= source.len() {
        if let Some(path) = attempt(&pattern, &source, i, parser.groups, p)? {
            if !all {
                if parser.groups == 0 {
                    return Ok(Value::list([string(i..path.i)]));
                }
                return Ok(Value::list(
                    path.caps.into_iter().map(|r| r.map_or(Value::Nil, string)),
                ));
            }
            matches.push(string(i..path.i));
            i = path.i.max(i + 1);
        } else {
            i += 1
        }
    }
    Ok(Value::list(matches))
}
