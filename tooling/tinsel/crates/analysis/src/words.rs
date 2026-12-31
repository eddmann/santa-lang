//! The words of a finding, shared with the diagnostics of the engines (§11.5).
use super::*;

/// The argument types of each library function, in the order of the reference.
const ARGUMENTS: &str = include_str!("../../../../../stdlib/arguments.txt");
/// Types in the order they are listed, the wider ones first.
const PHRASES: [(Tags, &str); 14] = [
    (ITER, "a collection or sequence"),
    (SEQUENCE, "a sequence"),
    (NIL, "nil"),
    (BOOL, "a Boolean"),
    (NUM, "a number"),
    (INT, "an Integer"),
    (DEC, "a Decimal"),
    (STR, "a String"),
    (LIST, "a List"),
    (SET, "a Set"),
    (DICT, "a Dictionary"),
    (BOUND | OPEN, "a range"),
    (LAZY, "a lazy sequence"),
    (FUN, "a function"),
];

/// A value that can have several types reads "either nil or an Integer".
pub fn phrase(tags: Tags) -> String {
    if vague(tags) {
        return "an unknown value".into();
    }
    let mut left = tags;
    let mut found = vec![];
    for (all, text) in PHRASES {
        if left & all == all {
            found.push(text);
            left &= !all
        }
    }
    if left != 0 {
        found.push("a range")
    }
    match found.len() {
        1 => found[0].into(),
        _ => format!("either {}", join(&found)),
    }
}
fn join(items: &[&str]) -> String {
    match items {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => items.concat(),
    }
}
/// The types of a library argument, as in "a List, Set or Dictionary".
fn wanted(accept: &Value) -> String {
    let mut names = accept.as_array().unwrap().iter().map(|s| {
        let tags = tag(s.as_str().unwrap());
        PHRASES.iter().find(|(all, _)| *all == tags).unwrap().1
    });
    let first = names.next().unwrap();
    let rest = names.map(|s| s.split_once(' ').map_or(s, |(_, bare)| bare));
    join(&[first].into_iter().chain(rest).collect::<Vec<_>>())
}
pub fn argument(name: &str, accept: &Value, got: &Ty) -> String {
    format!(
        "`{name}` needs {}, but got {}.",
        wanted(accept),
        got.phrase()
    )
}
pub fn expected(tag: &str, got: Tags) -> String {
    let (want, got) = match (tag, got) {
        // Both kinds read "a range", which would explain nothing.
        ("BoundedRange", OPEN) => ("a bounded range".into(), "an open range".into()),
        ("UnboundedRange", BOUND) => ("an open range".into(), "a bounded range".into()),
        _ => (phrase(types::tag(tag)), phrase(got)),
    };
    format!("Expected {want}, but got {got}.")
}
pub fn arity(name: Option<&str>, accepted: usize, supplied: usize) -> String {
    let name = name.map_or("This function".into(), |name| format!("`{name}`"));
    let accepted = match accepted {
        0 => "no arguments".into(),
        1 => "1 argument".into(),
        n => format!("{n} arguments"),
    };
    format!("{name} takes {accepted}, but got {supplied}.")
}
pub fn unknown_name(name: &str) -> String {
    format!("Unknown name `{name}`.")
}

/// The names an unknown one can be meant for: those in its file, then those of
/// the library.
pub struct Names<'t> {
    all: Vec<&'t str>,
    answers: HashMap<&'t str, String>,
    /// How many names can still be compared before a file with too many
    /// unknown ones goes without suggestions.
    left: usize,
}
impl<'t> Names<'t> {
    pub fn new(file: &[Token<'t>]) -> Self {
        let mut all = names(file);
        let library = ARGUMENTS.lines().filter_map(|line| line.split(' ').next());
        all.extend(library.chain(["puts", "read"]));
        let mut seen = HashSet::new();
        all.retain(|name| seen.insert(*name));
        Self {
            all,
            answers: HashMap::new(),
            left: 1_000_000,
        }
    }
    /// Adds the closest other name to an unknown one.
    pub fn suggest(&mut self, name: &'t str) -> String {
        if let Some(answer) = self.answers.get(name) {
            return answer.clone();
        }
        let message = unknown_name(name);
        let allowed = match name.chars().count() {
            0..=2 => return message,
            3 | 4 => 1,
            _ => 2,
        };
        let Some(left) = self.left.checked_sub(self.all.len()) else {
            return message;
        };
        self.left = left;
        let names = self.all.iter().map(|other| (distance(name, other), other));
        let answer = names
            .filter(|(n, _)| (1..=allowed).contains(n))
            // The first of several equally close names.
            .min_by_key(|(n, _)| *n)
            .map_or(message.clone(), |(_, other)| {
                format!("{message} Did you mean `{other}`?")
            });
        self.answers.insert(name, answer.clone());
        answer
    }
}
/// The names in a file, except the labels and attributes of its sections. A
/// colon follows a key as well, but only within a Dictionary.
fn names<'t>(file: &[Token<'t>]) -> Vec<&'t str> {
    let mut open = vec![];
    let mut found = vec![];
    for (i, t) in file.iter().enumerate() {
        let next = |text| file.get(i + 1).is_some_and(|t| t.text == text);
        match t.text {
            "[" | "#[" | "(" | "{" | "#{" => open.push(t.text),
            "]" | ")" | "}" => {
                open.pop();
            }
            _ if t.class != Class::Name || i > 0 && file[i - 1].text == "@" => {}
            _ if next(":") && open.last() != Some(&"#{") => {}
            name => found.push(name),
        }
    }
    found
}
/// Single insertions, deletions and replacements between two names.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(1 + row[j].min(corner));
        }
    }
    row[b.len()]
}
