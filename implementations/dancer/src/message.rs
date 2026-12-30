//! The words of a diagnostic (§11.5). An error is raised with what only its
//! origin knows. Everything that needs the source text waits until the error
//! is reported.
use super::{lexer, Error, Pos, Value};
use std::fmt::Write;

/// Argument types as four-bit indexes into TAGS, first argument lowest.
pub(crate) type Kinds = u64;
const TAGS: [&str; 12] = [
    "",
    "Nil",
    "Boolean",
    "Integer",
    "Decimal",
    "String",
    "List",
    "Set",
    "Dictionary",
    "Range",
    "Lazy",
    "Function",
];
#[inline]
fn index(x: &Value) -> Kinds {
    match x {
        Value::Nil => 1,
        Value::Bool(_) => 2,
        Value::Int(_) => 3,
        Value::Dec(_) => 4,
        Value::Str(_) => 5,
        Value::List(_) => 6,
        Value::Set(_) => 7,
        Value::Dict(_) => 8,
        Value::Range(_) => 9,
        Value::Lazy(_) => 10,
        Value::Func(_) => 11,
    }
}
/// Runs before each library call, since the call consumes its arguments.
#[inline]
pub(crate) fn kinds<'a>(args: impl Iterator<Item = &'a Value>) -> Kinds {
    let mut all = 0;
    for (i, x) in args.enumerate() {
        if i < 15 {
            all |= index(x) << (4 * i);
        } else if fits(TAGS[(all >> 60) as usize], "Sequence") {
            // Only zip checks so many, and it needs the same type for each.
            all = all << 4 >> 4 | index(x) << 60;
        }
    }
    all
}

fn fits(tag: &str, wanted: &str) -> bool {
    match wanted {
        "Value" => true,
        "Number" => matches!(tag, "Integer" | "Decimal"),
        "Iterable" => !matches!(tag, "Nil" | "Boolean" | "Integer" | "Decimal" | "Function"),
        "Sequence" => tag != "Dictionary" && fits(tag, "Iterable"),
        _ => tag == wanted,
    }
}
fn bare(tag: &str) -> &str {
    match tag {
        "Range" | "BoundedRange" | "UnboundedRange" => "range",
        "Lazy" | "LazySequence" => "lazy sequence",
        "Function" => "function",
        "Number" => "number",
        "Iterable" => "collection or sequence",
        "Sequence" => "sequence",
        _ => tag,
    }
}
fn phrase(tag: &str) -> String {
    match tag {
        "Nil" => "nil".into(),
        "Integer" => "an Integer".into(),
        _ => format!("a {}", bare(tag)),
    }
}
pub(crate) fn kind(x: &Value) -> String {
    phrase(x.tag())
}

// The host adds the last two.
const ARGUMENTS: &str = concat!(
    include_str!("../../../stdlib/arguments.txt"),
    "puts ..Value\nread String\n"
);
/// The first argument that the signature of a function does not accept.
fn misfit(name: &str, given: Kinds) -> Option<String> {
    let line = ARGUMENTS
        .lines()
        .find(|line| line.split(' ').next() == Some(name))?;
    let mut fields = line.split(' ').skip(1).peekable();
    for i in 0..16 {
        let tag = TAGS[(given >> (4 * i) & 15) as usize];
        let field = *fields.peek()?;
        if tag.is_empty() {
            return None;
        }
        let rest = field.strip_prefix("..");
        let wanted: Vec<_> = rest.unwrap_or(field).split('|').collect();
        if !wanted.iter().any(|w| fits(tag, w)) {
            let mut text = format!("`{name}` needs {}", phrase(wanted[0]));
            for (i, w) in wanted.iter().enumerate().skip(1) {
                let last = i + 1 == wanted.len();
                text.push_str(if last { " or " } else { ", " });
                text.push_str(bare(w));
            }
            return Some(format!("{text}, but got {}.", phrase(tag)));
        }
        if rest.is_none() {
            fields.next();
        }
    }
    None
}
/// A failure inside a library function, in terms of the program's call.
pub(crate) fn library(code: &str, name: &str, given: Kinds) -> Option<String> {
    Some(match code {
        "Type" => misfit(name, given)
            .unwrap_or_else(|| format!("`{name}` got a value of the wrong type.")),
        "Pattern" => format!("`{name}` got a value of the wrong shape."),
        "Domain" => format!("`{name}` got a value out of range."),
        "Empty" => format!("`{name}` needs at least one item."),
        "Regex" => format!("`{name}` got an invalid pattern."),
        _ => return None,
    })
}

pub(crate) fn misuse(code: &'static str, op: &str, a: &Value, b: &Value, p: Pos) -> Error {
    Error::new(code, p).because(if code == "Type" {
        format!("Cannot use `{op}` on {} and {}.", kind(a), kind(b))
    } else {
        format!("`{op}` got a value out of range.")
    })
}
pub(crate) fn expected(tag: &str, x: &Value) -> String {
    match (tag, x.tag()) {
        // Both kinds read "a range", which would explain nothing.
        ("BoundedRange", "UnboundedRange") => {
            "Expected a bounded range, but got an open range.".into()
        }
        ("UnboundedRange", "BoundedRange") => {
            "Expected an open range, but got a bounded range.".into()
        }
        (_, got) => format!("Expected {}, but got {}.", phrase(tag), phrase(got)),
    }
}
pub(crate) fn unknown(name: &str) -> String {
    format!("Unknown name `{name}`.")
}

/// Completes a message with what only the source text shows.
pub(crate) fn complete(code: &str, detail: Option<&str>, source: &[u8], p: Pos) -> Option<String> {
    match code {
        "Syntax" => Some(if std::str::from_utf8(source).is_err() {
            "The program is not valid UTF-8.".into()
        } else {
            match first_line(lexer::spelling(source, p)) {
                "" => "The program ends too early.".into(),
                token => format!("Did not expect `{token}` here."),
            }
        }),
        "Name" => {
            let name = lexer::spelling(source, p);
            if detail != Some(&unknown(name)) {
                return None;
            }
            Some(format!(
                "{} Did you mean `{}`?",
                unknown(name),
                similar(source, name)?
            ))
        }
        _ => None,
    }
}
fn first_line(token: &str) -> &str {
    token.split(['\n', '\r']).next().unwrap_or("")
}
fn similar(source: &[u8], name: &str) -> Option<String> {
    let allowed = match name.chars().count() {
        0..=2 => return None,
        3 | 4 => 1,
        _ => 2,
    };
    let library = ARGUMENTS.lines().filter_map(|line| line.split(' ').next());
    lexer::names(source)
        .into_iter()
        .chain(library.map(String::from))
        .map(|other| (distance(name, &other), other))
        .filter(|(n, _)| (1..=allowed).contains(n))
        // The first of several equally close names.
        .min_by_key(|(n, _)| *n)
        .map(|(_, other)| other)
}
/// Single insertions, deletions and replacements between two names.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.chars().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(1 + row[j].min(corner));
        }
    }
    row[row.len() - 1]
}

/// Show at most this much of a line, around the error.
const WIDTH: usize = 100;
/// The source line with a mark under the token at the error.
pub(crate) fn excerpt(source: &[u8], p: Pos) -> String {
    let Ok(text) = std::str::from_utf8(source) else {
        return String::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', " ");
    let line = text.split('\n').nth(p.line as usize - 1).unwrap_or("");
    let column = p.column as usize - 1;
    let count = line.chars().count();
    let from = column
        .saturating_sub(WIDTH / 2)
        .min(count.saturating_sub(WIDTH));
    let to = count.min(from + WIDTH);
    let shown: String = line.chars().skip(from).take(WIDTH).collect();
    let [before, after] = [from > 0, to < count].map(|cut| if cut { "..." } else { "" });
    let gutter = format!("  {} | {before}", p.line);
    let width = first_line(lexer::spelling(source, p)).chars().count();
    let mut out = format!("{gutter}{shown}{after}\n");
    let indent = gutter.len() + column - from;
    let marks = "^".repeat(width.min(to.saturating_sub(column)).max(1));
    writeln!(out, "{:indent$}{marks}", "").unwrap();
    out
}
