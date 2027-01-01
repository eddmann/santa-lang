//! santa-lang 2.0 §9.10. The pattern is validated in full before matching. All
//! positions in the matcher are scalar indices, including empty matches.
use super::*;

const MAX_DEPTH: usize = 256;
const MAX_STEPS: usize = 100_000_000;
const MAX_SAVED: usize = 128 * 1024 * 1024;

type Alternatives = Vec<Vec<Term>>;

struct Term {
    atom: Atom,
    min: usize,
    max: usize,
    reluctant: bool,
}

enum Atom {
    Consume(Class),
    Start,
    End,
    Boundary(bool),
    Group {
        choices: Alternatives,
        capture: bool,
        slots: std::ops::Range<usize>,
    },
}

struct Class {
    negated: bool,
    members: Vec<Member>,
}

enum Member {
    Char(char),
    Range(char, char),
    Escape(char),
}

impl Class {
    fn matches(&self, ch: char) -> bool {
        self.negated
            != self.members.iter().any(|item| match *item {
                Member::Char(c) => c == ch,
                Member::Range(a, b) => (a..=b).contains(&ch),
                Member::Escape(c) => {
                    c.is_ascii_uppercase()
                        != match c.to_ascii_lowercase() {
                            'd' => unicode::digit(ch),
                            's' => unicode::space(ch),
                            'w' => unicode::word(ch),
                            _ => unreachable!(),
                        }
                }
            })
    }
}

struct Reader {
    chars: Vec<char>,
    i: usize,
    groups: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }

    fn take(&mut self) -> R<char> {
        let c = self.peek().ok_or(Flow::Code("Regex"))?;
        self.i += 1;
        Ok(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() != Some(c) {
            return false;
        }
        self.i += 1;
        true
    }

    fn expect(&mut self, c: char) -> R<()> {
        if self.eat(c) {
            Ok(())
        } else {
            fail("Regex")
        }
    }

    fn alternatives(&mut self, depth: usize) -> R<Alternatives> {
        if depth > MAX_DEPTH {
            return fail("Resource");
        }
        let mut choices = vec![];
        loop {
            let mut branch = vec![];
            while !matches!(self.peek(), None | Some('|' | ')')) {
                let atom = self.atom(depth)?;
                let quantified = matches!(self.peek(), Some('?' | '*' | '+' | '{'));
                if quantified && matches!(atom, Atom::Start | Atom::End | Atom::Boundary(_)) {
                    return fail("Regex");
                }
                let (min, max) = if quantified {
                    match self.take()? {
                        '?' => (0, 1),
                        '*' => (0, usize::MAX),
                        '+' => (1, usize::MAX),
                        '{' => self.counts()?,
                        _ => unreachable!(),
                    }
                } else {
                    (1, 1)
                };
                let reluctant = quantified && self.eat('?');
                branch.push(Term {
                    atom,
                    min,
                    max,
                    reluctant,
                });
            }
            choices.push(branch);
            if !self.eat('|') {
                return Ok(choices);
            }
        }
    }

    // Compare arbitrarily long counts by significant digits before
    // saturating them to the largest possible scalar position.
    fn count(&mut self) -> R<(usize, std::ops::Range<usize>)> {
        let start = self.i;
        while self.eat('0') {}
        let significant = self.i;
        let mut n = 0usize;
        while let Some(c @ '0'..='9') = self.peek() {
            n = n
                .saturating_mul(10)
                .saturating_add(c as usize - '0' as usize);
            self.i += 1;
        }
        if start == self.i {
            return fail("Regex");
        }
        Ok((n, significant..self.i))
    }

    fn counts(&mut self) -> R<(usize, usize)> {
        let (min, a) = self.count()?;
        if self.eat('}') {
            return Ok((min, min));
        }
        self.expect(',')?;
        if self.eat('}') {
            return Ok((min, usize::MAX));
        }
        let (max, b) = self.count()?;
        self.expect('}')?;
        if a.len() > b.len() || (a.len() == b.len() && self.chars[a] > self.chars[b]) {
            return fail("Regex");
        }
        Ok((min, max))
    }

    fn atom(&mut self, depth: usize) -> R<Atom> {
        let c = self.take()?;
        let member = match c {
            '^' => return Ok(Atom::Start),
            '$' => return Ok(Atom::End),
            '(' => {
                let start = self.groups;
                let capture = !self.eat('?');
                if capture {
                    self.groups += 1;
                } else {
                    self.expect(':')?;
                }
                let choices = self.alternatives(depth + 1)?;
                self.expect(')')?;
                return Ok(Atom::Group {
                    choices,
                    capture,
                    slots: start..self.groups,
                });
            }
            '[' => return Ok(Atom::Consume(self.class()?)),
            ']' | '}' | '{' | '?' | '+' | '*' => return fail("Regex"),
            '\\' if self.eat('b') => return Ok(Atom::Boundary(true)),
            '\\' if self.eat('B') => return Ok(Atom::Boundary(false)),
            '\\' => self.escape()?,
            '.' => Member::Char('\n'),
            _ => Member::Char(c),
        };
        Ok(Atom::Consume(Class {
            negated: c == '.',
            members: vec![member],
        }))
    }

    fn escape(&mut self) -> R<Member> {
        let c = self.take()?;
        Ok(match c {
            'n' => Member::Char('\n'),
            'r' => Member::Char('\r'),
            't' => Member::Char('\t'),
            'f' => Member::Char('\u{c}'),
            'd' | 'D' | 's' | 'S' | 'w' | 'W' => Member::Escape(c),
            '\\' | '.' | '^' | '$' | '|' | '?' | '*' | '+' | '(' | ')' | '[' | ']' | '{' | '}'
            | '-' | '/' => Member::Char(c),
            _ => return fail("Regex"),
        })
    }

    // A hyphen stands for itself at either end of a class or as the end of
    // a range, whose own hyphen has already been consumed.
    fn member(&mut self, hyphen: bool) -> R<Member> {
        match self.take()? {
            '\\' => self.escape(),
            '-' if !hyphen && self.peek() != Some(']') => fail("Regex"),
            c => Ok(Member::Char(c)),
        }
    }

    fn class(&mut self) -> R<Class> {
        let negated = self.eat('^');
        let mut members = vec![];
        while !self.eat(']') {
            let item = self.member(members.is_empty())?;
            if self.peek() == Some('-') && self.chars.get(self.i + 1) != Some(&']') {
                self.i += 1;
                let end = self.member(true)?;
                match (item, end) {
                    (Member::Char(a), Member::Char(b)) if a <= b => {
                        members.push(Member::Range(a, b))
                    }
                    _ => return fail("Regex"),
                }
            } else {
                members.push(item);
            }
        }
        if members.is_empty() {
            return fail("Regex");
        }
        Ok(Class { negated, members })
    }
}

// An explicit continuation stack keeps repeated groups off the native stack.
// Saved choices include the captures visible before taking a branch.
#[derive(Clone, Copy)]
enum Step<'p> {
    Choose(&'p [Vec<Term>]),
    Sequence(&'p [Term]),
    Repeat(&'p Term, usize),
    Enter(&'p Term, usize),
    Leave(&'p Term, usize, usize),
    Shorten(usize),
}

type Captures = Vec<Option<(usize, usize)>>;

#[derive(Clone)]
struct State<'p> {
    pos: usize,
    todo: Vec<Step<'p>>,
    captures: Captures,
}

impl State<'_> {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self)
            + std::mem::size_of_val(self.todo.as_slice())
            + std::mem::size_of_val(self.captures.as_slice())
    }
}

struct Machine<'p, 't> {
    input: &'t [char],
    saved: Vec<State<'p>>,
    scratch: Option<State<'p>>,
    bytes: usize,
    fuel: usize,
}

impl<'p> Machine<'p, '_> {
    fn save(&mut self, state: &State<'p>, next: Option<Step<'p>>) -> R<()> {
        self.bytes += state.bytes() + usize::from(next.is_some()) * std::mem::size_of::<Step>();
        if self.bytes > MAX_SAVED {
            return fail("Resource");
        }
        let mut backup = state.clone();
        if let Some(step) = next {
            backup.todo.push(step);
        }
        self.saved.push(backup);
        Ok(())
    }

    fn spend(&mut self, n: usize) -> R<()> {
        self.fuel = self.fuel.checked_sub(n).ok_or(Flow::Code("Resource"))?;
        Ok(())
    }

    fn attempt(
        &mut self,
        pattern: &'p Alternatives,
        start: usize,
        slots: usize,
    ) -> R<Option<State<'p>>> {
        use Step::*;
        let mut s = self.scratch.take().unwrap_or_else(|| State {
            pos: 0,
            todo: Vec::with_capacity(4),
            captures: vec![None; slots],
        });
        s.pos = start;
        s.todo.clear();
        s.captures.fill(None);
        s.todo.push(Choose(pattern));
        loop {
            loop {
                let Some(step) = s.todo.pop() else {
                    self.saved.clear();
                    self.bytes = 0;
                    return Ok(Some(s));
                };
                self.spend(1)?;
                match step {
                    Choose(branches) => {
                        if branches.len() > 1 {
                            self.save(&s, Some(Choose(&branches[1..])))?;
                        }
                        s.todo.push(Sequence(&branches[0]));
                    }
                    Sequence(terms) => {
                        if let Some((term, rest)) = terms.split_first() {
                            if !rest.is_empty() {
                                s.todo.push(Sequence(rest));
                            }
                            s.todo.push(Repeat(term, 0));
                        }
                    }
                    Repeat(term, count) => {
                        if count == term.max {
                            continue;
                        }
                        // A greedy run of individual scalars needs just one
                        // fallback cursor, even on a multi-megabyte string.
                        if let Atom::Consume(class) = &term.atom {
                            if !term.reluctant {
                                if term.min > self.input.len() - s.pos {
                                    break;
                                }
                                let min = s.pos + term.min;
                                let end = self.input.len().min(s.pos.saturating_add(term.max));
                                let initial = s.pos;
                                while s.pos < end && class.matches(self.input[s.pos]) {
                                    s.pos += 1;
                                }
                                self.spend(s.pos - initial)?;
                                if s.pos < min {
                                    break;
                                }
                                if s.pos > min && !s.todo.is_empty() {
                                    self.save(&s, Some(Shorten(min)))?;
                                }
                                continue;
                            }
                        }
                        let enter = Enter(term, count + 1);
                        if count >= term.min {
                            if term.reluctant {
                                self.save(&s, Some(enter))?;
                                continue;
                            }
                            self.save(&s, None)?;
                        }
                        s.todo.push(enter);
                    }
                    Shorten(min) => {
                        s.pos -= 1;
                        if s.pos > min {
                            self.save(&s, Some(Shorten(min)))?;
                        }
                    }
                    Enter(term, count) => match &term.atom {
                        Atom::Start => {
                            if s.pos != 0 {
                                break;
                            }
                        }
                        Atom::End => {
                            if s.pos != self.input.len() {
                                break;
                            }
                        }
                        Atom::Boundary(positive) => {
                            let left = s.pos > 0 && unicode::word(self.input[s.pos - 1]);
                            let right = self.input.get(s.pos).copied().is_some_and(unicode::word);
                            if (left != right) != *positive {
                                break;
                            }
                        }
                        Atom::Consume(class) => {
                            if !self.input.get(s.pos).is_some_and(|&c| class.matches(c)) {
                                break;
                            }
                            s.pos += 1;
                            if count < term.max {
                                s.todo.push(Repeat(term, count));
                            }
                        }
                        Atom::Group { choices, slots, .. } => {
                            if !s.captures.is_empty() {
                                s.captures[slots.clone()].fill(None);
                            }
                            s.todo.push(Leave(term, count, s.pos));
                            s.todo.push(Choose(choices));
                        }
                    },
                    Leave(term, count, start) => {
                        if let Atom::Group {
                            capture: true,
                            slots,
                            ..
                        } = &term.atom
                        {
                            if !s.captures.is_empty() {
                                s.captures[slots.start] = Some((start, s.pos));
                            }
                        }
                        if count < term.max && (start != s.pos || count < term.min) {
                            s.todo.push(Repeat(term, count));
                        }
                    }
                }
            }
            let Some(next) = self.saved.pop() else {
                self.scratch = Some(s);
                return Ok(None);
            };
            self.bytes -= next.bytes();
            s = next;
        }
    }
}

// Cache only validated syntax. Match state, resource budgets and captures
// belong to one search. Keep both the count and admitted pattern size bounded.
#[derive(Default)]
pub(super) struct Cache(Vec<(String, Compiled)>);
struct Compiled {
    tree: Alternatives,
    groups: usize,
}
impl Cache {
    pub fn search(&mut self, pattern: &str, text: &str, all: bool) -> R<V> {
        if pattern.len() > 512 {
            return compile(pattern)?.run(text, all);
        }
        if let Some((_, compiled)) = self.0.iter().rev().find(|(s, _)| s == pattern) {
            return compiled.run(text, all);
        }
        let compiled = compile(pattern)?;
        if self.0.len() == 16 {
            self.0.remove(0);
        }
        self.0.push((pattern.to_owned(), compiled));
        self.0.last().unwrap().1.run(text, all)
    }
}
fn compile(pattern: &str) -> R<Compiled> {
    let mut reader = Reader {
        chars: pattern.chars().collect(),
        i: 0,
        groups: 0,
    };
    let tree = reader.alternatives(0)?;
    if reader.peek().is_some() {
        return fail("Regex");
    }
    Ok(Compiled {
        tree,
        groups: reader.groups,
    })
}
impl Compiled {
    fn run(&self, text: &str, all: bool) -> R<V> {
        let chars: Vec<_> = text.chars().collect();
        let mut machine = Machine {
            input: &chars,
            saved: vec![],
            scratch: None,
            bytes: 0,
            fuel: MAX_STEPS,
        };
        let ascii = chars.len() == text.len();
        let slice = |a: usize, b: usize| {
            if ascii {
                string(&text[a..b])
            } else {
                string(chars[a..b].iter().collect::<String>())
            }
        };
        let slots = if all { 0 } else { self.groups };
        let mut start = 0;
        let mut out = vec![];
        while start <= chars.len() {
            if let Some(state) = machine.attempt(&self.tree, start, slots)? {
                if !all {
                    if slots == 0 {
                        return Ok(list([slice(start, state.pos)]));
                    }
                    return Ok(list(
                        state
                            .captures
                            .into_iter()
                            .map(|pair| pair.map_or(V::Nil, |(a, b)| slice(a, b))),
                    ));
                }
                out.push(slice(start, state.pos));
                start = if state.pos == start {
                    start + 1
                } else {
                    state.pos
                };
                machine.scratch = Some(state);
            } else {
                start += 1;
            }
        }
        Ok(list(out))
    }
}

#[cfg(test)]
fn search(pattern: &str, text: &str, all: bool) -> R<V> {
    Cache::default().search(pattern, text, all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(pattern: &str, text: &str, all: bool, expected: &[Option<&str>]) {
        let Ok(value) = search(pattern, text, all) else {
            panic!("error parsing {pattern}")
        };
        let want = list(expected.iter().map(|v| v.map_or(V::Nil, |s| string(s))));
        assert!(
            value == want,
            "pattern {pattern:?}, text {text:?}, expected {expected:?}"
        );
    }

    #[test]
    fn restore_and_clear_captures() {
        check("((a)?b)+", "abb", false, &[Some("b"), None]);
        check("((a)|(b))+", "ab", false, &[Some("b"), None, Some("b")]);
        check("(a*)(ab)", "aab", false, &[Some("a"), Some("ab")]);
        check("((a)|ab)c", "abc", false, &[Some("ab"), None]);
        check("((a)|(b))+b", "ab", false, &[Some("a"), Some("a"), None]);
        check("(a+?)(a+)", "aaa", false, &[Some("a"), Some("aa")]);
        check("(a*)(b)", "b", false, &[Some(""), Some("b")]);
    }

    #[test]
    fn empty_matches() {
        check("", "a\u{301}", true, &[Some(""), Some(""), Some("")]);
        check("(?:){2,}", "a", true, &[Some(""), Some("")]);
        check("(|a)*", "a", false, &[Some("")]);
        check("a*?", "a", true, &[Some(""), Some("")]);
        check("a*", "aa", true, &[Some("aa"), Some("")]);
        check("a$", "a\n", true, &[]);
        check("a$", "a\n", false, &[]);
        check("a*", "b", false, &[Some("")]);
        check("(?:a|b)+", "🌱ab", false, &[Some("ab")]);
        check("(^|$)", "a", true, &[Some(""), Some("")]);
    }

    #[test]
    fn classes_and_scalars() {
        check(r"\b\w+\b", "é ٣١!", true, &[Some("é"), Some("٣١")]);
        check(r"\D+", "1x2🐈", true, &[Some("x"), Some("🐈")]);
        check(
            r"[a-b\-c]",
            "abc-",
            true,
            &[Some("a"), Some("b"), Some("c"), Some("-")],
        );
        check(r"[^-a-c]+", "bzz-", true, &[Some("zz")]);
        check(r"[\]\-]+", "x--]", true, &[Some("--]")]);
        check(".{1,2}", "🐈\n☃x", true, &[Some("🐈"), Some("☃x")]);
        check("x{99999999999999999999999999999}", "xyz", true, &[]);
    }

    #[test]
    fn reject_invalid_patterns_before_matching() {
        for bad in [
            r"(?=b)",
            r"(?<=a)b",
            r"(a)\1",
            r"[a-b-c]",
            r"[z-a]",
            r"[]",
            r"[\b]",
            r"[\d-a]",
            r"\q",
            r"x{2,1}",
            r"x{,1}",
            r"x**",
            r"a|(",
            r"^?",
            r"\b*",
            r"a)",
            r"x{9999999999999999999999999,9999999999999999999999998}",
        ] {
            assert!(
                matches!(search(bad, "a", true), Err(Flow::Code("Regex"))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn repetition_is_iterative() {
        let text = "xy".repeat(20_000);
        check("(xy)+", &text, false, &[Some("xy")]);
    }
}
