//! What a diagnostic says (§11.5). Nothing here runs before an error. A
//! failure collects facts while it unwinds and becomes words in one place.
use super::*;
use std::{borrow::Cow, fmt::Write};
use V::*;

/// Generated from §9, one function per line with the types it accepts.
const ARGUMENTS: &str = include_str!("../../../stdlib/arguments.txt");

/// The types of a call's arguments. They outlive the arguments, which a
/// callee may consume. Sixteen fit, more than any signature names.
#[derive(Clone, Copy, Default)]
pub(super) struct Kinds(u64);
impl Kinds {
    pub fn of(args: &[V]) -> Self {
        let pack = |n, (i, v): (usize, &V)| n | (v.code() << (4 * i));
        Self(args.iter().take(16).enumerate().fold(0, pack))
    }
    fn skip(self, n: usize) -> Self {
        Self(self.0.checked_shr(4 * n as u32).unwrap_or(0))
    }
    fn tags(self) -> impl Iterator<Item = &'static str> {
        (0..16)
            .map(move |i| (self.0 >> (4 * i)) as usize & 15)
            .take_while(|&code| code != 0)
            .map(|code| TAGS[code])
    }
}
pub(super) const TAGS: [&str; 14] = [
    "",
    "Nil",
    "Boolean",
    "Integer",
    "Decimal",
    "String",
    "List",
    "Set",
    "Dictionary",
    "BoundedRange",
    "UnboundedRange",
    "LazySequence",
    "Function",
    "",
];

fn phrase(tag: &str) -> &str {
    match tag {
        "Nil" => "nil",
        "Boolean" => "a Boolean",
        "Integer" => "an Integer",
        "Decimal" => "a Decimal",
        "String" => "a String",
        "List" => "a List",
        "Set" => "a Set",
        "Dictionary" => "a Dictionary",
        "Range" | "BoundedRange" | "UnboundedRange" => "a range",
        "Lazy" | "LazySequence" => "a lazy sequence",
        "Function" => "a function",
        "Number" => "a number",
        "Iterable" => "a collection or sequence",
        "Sequence" => "a sequence",
        _ => tag,
    }
}
fn alternatives(types: &str) -> String {
    let mut out = String::new();
    let count = types.split('|').count();
    for (i, name) in types.split('|').map(phrase).enumerate() {
        let bare = name.split_once(' ').map_or(name, |(_, noun)| noun);
        match i {
            0 => out.push_str(name),
            _ if i + 1 == count => write!(out, " or {bare}").unwrap(),
            _ => write!(out, ", {bare}").unwrap(),
        }
    }
    out
}
fn accepts(types: &str, tag: &str) -> bool {
    let collection = matches!(tag, "List" | "Set" | "String");
    let lazy = matches!(tag, "BoundedRange" | "UnboundedRange" | "LazySequence");
    types.split('|').any(|name| match name {
        "Value" => true,
        "Number" => matches!(tag, "Integer" | "Decimal"),
        "Iterable" => collection || lazy || tag == "Dictionary",
        "Sequence" => collection || lazy,
        _ => phrase(name) == phrase(tag),
    })
}
/// The first argument that its function does not accept.
fn misfit(name: &str, given: Kinds) -> Option<String> {
    let signature = ARGUMENTS
        .lines()
        .chain(["read String"])
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))?;
    let mut fields = signature.split(' ').peekable();
    for tag in given.tags() {
        let field = *fields.peek()?;
        let types = field.strip_prefix("..").unwrap_or(field);
        if !accepts(types, tag) {
            let (needs, got) = (alternatives(types), phrase(tag));
            return Some(format!("`{name}` needs {needs}, but got {got}."));
        }
        if types == field {
            fields.next();
        }
    }
    None
}

/// Where the words of an error come from.
pub(super) enum Words {
    /// A contract of the innermost library call passed so far.
    Call(Option<(Rc<str>, Kinds)>),
    /// `require` called by the program. In a library function it is a contract.
    Required,
    Unknown(String),
    Said(Cow<'static, str>),
}

/// An error on its way out. A library function reports its failures as those
/// of the function that the program called. Only the outermost library call
/// knows that name, so each one replaces it on the way until a user function
/// seals the result. The position and stack come from the nearest operation
/// that has them.
pub(super) struct Fault {
    code: &'static str,
    site: Option<Site>,
    stack: Vec<(Rc<str>, Site)>,
    words: Words,
    sealed: bool,
}
fn raise(code: &'static str, words: Words) -> Box<Fault> {
    Box::new(Fault {
        code,
        site: None,
        stack: vec![],
        sealed: matches!(words, Words::Said(_) | Words::Unknown(_)),
        words,
    })
}
impl Fault {
    fn message(self, sources: &Sources, file: Option<&str>) -> String {
        let (name, given) = match self.words {
            Words::Said(message) => return message.into(),
            Words::Unknown(name) => {
                let similar = sources.text(file).and_then(|text| suggestion(text, &name));
                let hint = similar.map(|other| format!(" Did you mean `{other}`?"));
                return format!("Unknown name `{name}`.{}", hint.unwrap_or_default());
            }
            Words::Required => return "A `require` check failed.".into(),
            Words::Call(call) => call.unwrap_or_else(|| ("".into(), Kinds::default())),
        };
        match self.code {
            "Type" => misfit(&name, given)
                .unwrap_or_else(|| format!("`{name}` got a value of the wrong type.")),
            "Pattern" => format!("`{name}` got a value of the wrong shape."),
            "Domain" => format!("`{name}` got a value out of range."),
            "Empty" => format!("`{name}` needs at least one item."),
            "Regex" => format!("`{name}` got an invalid pattern."),
            "Numeric" => OUT_OF_RANGE.into(),
            "ZeroDivision" => "Cannot divide by zero.".into(),
            "Resource" => "The program needs too much memory or too many steps.".into(),
            code => unreachable!("{code} has no words"),
        }
    }
}
pub(super) const OUT_OF_RANGE: &str = "This number is out of range.";

impl Flow {
    /// The program's own operation names its operands. The same operation in
    /// a library body is private, so there only the code remains.
    pub fn private(self) -> Self {
        match self {
            Self::Error(fault)
                if fault.site.is_none()
                    && matches!(fault.words, Words::Said(_))
                    && matches!(fault.code, "Type" | "Pattern" | "Domain") =>
            {
                Self::Code(fault.code)
            }
            other => other,
        }
    }
    pub fn seal(mut self) -> Self {
        if let Self::Error(fault) = &mut self {
            fault.sealed = true;
        }
        self
    }
    /// Describe a failed operator by its operands.
    pub fn operands(self, op: &str, a: &V, b: &V) -> Self {
        let (a, b) = (phrase(a.tag()), phrase(b.tag()));
        match self {
            Self::Code("Type") => said("Type", format!("Cannot use `{op}` on {a} and {b}.")),
            Self::Code("Domain") => said("Domain", format!("`{op}` got a value out of range.")),
            other => other,
        }
    }
    pub fn operand(self, op: &str, a: &V) -> Self {
        match self {
            Self::Code("Type") => {
                said("Type", format!("Cannot use `{op}` on {}.", phrase(a.tag())))
            }
            other => other,
        }
    }
    pub fn subscript(self, xs: &V, key: &V) -> Self {
        match self {
            Self::Code("Type") => said(
                "Type",
                format!(
                    "Cannot look up {} in {}.",
                    phrase(key.tag()),
                    phrase(xs.tag())
                ),
            ),
            other => other,
        }
    }
}
pub(super) fn said(code: &'static str, message: impl Into<Cow<'static, str>>) -> Flow {
    Flow::Error(raise(code, Words::Said(message.into())))
}
pub(super) fn unknown(name: &str) -> Flow {
    Flow::Error(raise("Name", Words::Unknown(name.into())))
}
/// The program's own `require` failed.
pub(super) fn required(code: &'static str) -> Flow {
    Flow::Error(raise(code, Words::Required))
}
pub(super) fn not_callable(v: &V) -> Flow {
    said("Type", format!("Cannot call {}.", phrase(v.tag())))
}
pub(super) fn not_iterable(v: &V) -> Flow {
    said("Type", format!("Cannot spread {}.", phrase(v.tag())))
}
pub(super) fn unhashable(v: &V) -> Flow {
    let kind = phrase(v.tag());
    said(
        "Hash",
        format!("Cannot use {kind} as a key or a Set member."),
    )
}
pub(super) fn uninitialized(name: &str) -> Flow {
    said("Name", format!("`{name}` has no value yet."))
}
pub(super) fn immutable(name: &str) -> Flow {
    said(
        "Immutable",
        format!("Cannot change `{name}`. Declare it with `let mut` to allow that."),
    )
}
/// A required pattern met a value of another type.
pub(super) fn mismatch(pattern: &Pat, value: &V) -> Flow {
    let (code, wanted) = match pattern {
        Pat::Tag(tag, _) => ("Type", tag.as_str()),
        Pat::Dict(..) => ("Pattern", "Dictionary"),
        _ => ("Pattern", "List"),
    };
    // Both kinds of range read "a range", which explains nothing if one kind
    // is met where the other is expected.
    let name = |tag| match tag {
        "BoundedRange" => "a bounded range",
        "UnboundedRange" => "an open range",
        _ => phrase(tag),
    };
    let got = value.tag();
    let (wanted, got) = if wanted.ends_with("Range") && got.ends_with("Range") {
        (name(wanted), name(got))
    } else {
        (phrase(wanted), phrase(got))
    };
    said(code, format!("Expected {wanted}, but got {got}."))
}

impl Context {
    /// Give a failure its position and the user frames above it.
    #[cold]
    #[inline(never)]
    pub(super) fn anchor(&self, flow: Flow, site: Site) -> Flow {
        match flow {
            Flow::Code(code) => Flow::Error(self.place(raise(code, Words::Call(None)), site)),
            Flow::Error(fault) => Flow::Error(self.place(fault, site)),
            other => other,
        }
    }
    fn place(&self, mut fault: Box<Fault>, site: Site) -> Box<Fault> {
        if fault.site.is_none() {
            fault.site = Some(site);
            fault.stack = self.stack.clone();
        }
        fault
    }
    /// What a `break` becomes if nothing stops it.
    pub(super) fn escaped(&self, site: Site) -> Box<Fault> {
        let words = Words::Said("`break` has nothing to stop.".into());
        self.place(raise("Control", words), site)
    }
    /// Attribute an error to a library call that it leaves. `via` is the
    /// partial that the caller applied, if it was not `fun` itself.
    pub(super) fn blame(
        &self,
        flow: Flow,
        fun: &Rc<Callable>,
        via: Option<&Rc<Callable>>,
        given: Kinds,
    ) -> Flow {
        let Flow::Error(mut fault) = flow else {
            return flow;
        };
        if fault.sealed {
            return Flow::Error(fault);
        }
        let applied = via.unwrap_or(fun);
        // `list()` waits for the arguments of `list` and shares its name.
        let label = self.label(applied).or_else(|| match &applied.target {
            Target::Partial(Fun(f), _) => self.label(f),
            _ => None,
        });
        let call = match (&fun.target, label) {
            (_, Some((name, stored))) => (name, given.skip(stored)),
            (Target::Builtin("require"), _) if matches!(fault.words, Words::Required) => {
                return Flow::Error(fault)
            }
            (Target::Builtin(name), _) => ((*name).into(), given),
            (Target::Closure { module, name, .. }, _) if module.data.library => {
                (name.clone(), given)
            }
            _ => return Flow::Error(fault),
        };
        fault.words = Words::Call(Some(call));
        Flow::Error(fault)
    }
    /// The same for an error that already describes the target of a partial.
    pub(super) fn relabel(&self, flow: Flow, partial: &Rc<Callable>) -> Flow {
        let Flow::Error(mut fault) = flow else {
            return flow;
        };
        if let (false, Words::Call(Some((name, given)))) = (fault.sealed, &mut fault.words) {
            if let Some((public, stored)) = self.label(partial) {
                (*name, *given) = (public, given.skip(stored));
            }
        }
        Flow::Error(fault)
    }
    /// Pulling an item reports a broken contract at the call that made the
    /// stream, whose arguments are gone unless that call is still running.
    pub(super) fn delayed(&self, flow: Flow, stream: &Stream) -> Flow {
        let mut fault = match self.anchor(flow, stream.site) {
            Flow::Error(fault) => fault,
            other => return other,
        };
        let running =
            matches!((&self.public, &stream.owner), (Some(a), Some(b)) if Rc::ptr_eq(a, b));
        if !fault.sealed && !running {
            let owner = stream.owner.as_deref().cloned();
            let name = owner.unwrap_or_else(|| stream.step.name().into());
            fault.words = Words::Call(Some((name, Kinds::default())));
            fault.sealed = true;
        }
        Flow::Error(fault)
    }
    /// A definition such as `list = into([])` is a partial without a name of
    /// its own. Find the public name and the number of arguments it stores.
    pub(super) fn label(&self, f: &Rc<Callable>) -> Option<(Rc<str>, usize)> {
        let stored = match &f.target {
            Target::Partial(_, slots) => slots.iter().filter(|v| !matches!(v, Hole)).count(),
            Target::Compose(..) => 0,
            _ => return None,
        };
        let same = |slot: &Slot| matches!(slot, Slot::Value(Fun(g)) if Rc::ptr_eq(f, g));
        let (name, _) = self.library.iter().find(|(_, slot)| same(slot))?;
        Some((name.as_str().into(), stored))
    }
    pub(super) fn arity(&self, f: &Rc<Callable>, got: usize) -> Flow {
        fn own(ctx: &Context, f: &Rc<Callable>) -> Option<Rc<str>> {
            if let Some((name, _)) = ctx.label(f) {
                return Some(name);
            }
            match &f.target {
                Target::Builtin(name) => Some((*name).into()),
                Target::Closure { name, .. } if &**name != "<lambda>" => Some(name.clone()),
                Target::Partial(Fun(f), _) | Target::Memo(_, Fun(f)) => own(ctx, f),
                _ => None,
            }
        }
        let name = own(self, f).map_or("This function".into(), |name| format!("`{name}`"));
        let takes = match f.max {
            0 => "no arguments".into(),
            1 => "1 argument".into(),
            n => format!("{n} arguments"),
        };
        said("Arity", format!("{name} takes {takes}, but got {got}."))
    }
    pub(super) fn report(&self, fault: Fault) -> Report {
        let place = |site| {
            let (site, file) = self.locate(site);
            Place::new(site, file)
        };
        let mut call = fault.site.unwrap();
        let at = place(call);
        let mut stack = Vec::new();
        for (name, caller) in fault.stack.iter().rev() {
            stack.push((name.to_string(), place(call)));
            call = *caller;
        }
        stack.push(("<top-level>".into(), place(call)));
        Report {
            code: fault.code,
            message: fault.message(&self.output.sources, at.file.as_deref()),
            at,
            stack,
        }
    }
}

/// The program as written, for the parts of a message that quote it.
#[derive(Default)]
pub(super) struct Sources {
    /// The entry as given on the command line, unless it is inline or stdin.
    pub entry: Option<String>,
    /// Absent if it is not valid UTF-8.
    pub text: Option<String>,
    /// Imported files by their path in a diagnostic.
    pub imports: Vec<(String, String)>,
}
impl Sources {
    fn text(&self, file: Option<&str>) -> Option<&str> {
        let Some(file) = file else {
            return self.text.as_deref();
        };
        let (_, text) = self.imports.iter().find(|(name, _)| name == file)?;
        Some(text)
    }
}
pub(super) struct Place {
    line: u64,
    column: usize,
    file: Option<String>,
}
impl Place {
    pub fn new(site: Site, file: Option<&str>) -> Self {
        Self {
            line: site >> 32,
            column: site as u32 as usize,
            file: file.map(str::to_owned),
        }
    }
    fn json(&self) -> Json {
        let mut place = json!({"line":self.line,"column":self.column});
        if let Some(file) = &self.file {
            place["file"] = json!(file);
        }
        place
    }
}
pub(super) struct Report {
    pub code: &'static str,
    pub message: String,
    pub at: Place,
    pub stack: Vec<(String, Place)>,
}
impl Report {
    pub fn json(&self) -> Json {
        let frame = |(function, at): &(String, Place)| {
            let mut frame = at.json();
            frame["function"] = json!(function);
            frame
        };
        json!({"type":"error","code":self.code,"message":self.message,
            "location":self.at.json(),"stack":self.stack.iter().map(frame).collect::<Vec<_>>()})
    }
    pub fn text(&self, sources: &Sources) -> String {
        // Show both ends of a deep stack.
        const SHOWN: usize = 20;
        let at = &self.at;
        let file = at.file.as_ref().or(sources.entry.as_ref());
        let file = file.map_or("at".into(), |file| format!("in {file},"));
        let mut out = format!(
            "{} error {file} line {}, column {}\n\n",
            self.code, at.line, at.column
        );
        if let Some(text) = sources.text(at.file.as_deref()) {
            excerpt(&mut out, text, at);
        }
        out.push_str(&self.message);
        let depth = self.stack.len();
        if depth == 1 {
            return out;
        }
        for (i, (name, at)) in self.stack.iter().enumerate() {
            if depth <= 2 * SHOWN || i < SHOWN || i >= depth - SHOWN {
                let file = at.file.as_ref().map(|file| format!("{file}, "));
                let file = file.unwrap_or_default();
                let (line, column) = (at.line, at.column);
                write!(out, "\n  in {name}, {file}line {line}, column {column}").unwrap();
            } else if i == SHOWN {
                write!(out, "\n  ... {} more frames", depth - 2 * SHOWN).unwrap();
            }
        }
        out
    }
}

/// Byte offsets of a line and of a column in it.
fn offsets(source: &str, line: u64, column: usize) -> (usize, usize) {
    let mut start = if source.starts_with('\u{feff}') { 3 } else { 0 };
    for _ in 1..line {
        let rest = &source[start..];
        let n = rest.find(['\r', '\n']).unwrap_or(rest.len());
        start += n + if rest[n..].starts_with("\r\n") { 2 } else { 1 };
        start = start.min(source.len());
    }
    let mut rest = source[start..].char_indices();
    let at = rest
        .nth(column - 1)
        .map_or(source.len(), |(i, _)| start + i);
    (start, at)
}
/// The line of an error and a mark under its token. A long line is cut.
fn excerpt(out: &mut String, source: &str, place: &Place) {
    const WIDTH: usize = 100;
    let (start, at) = offsets(source, place.line, place.column);
    let line = source[start..].split(['\r', '\n']).next().unwrap();
    let count = line.chars().count();
    let skip = (place.column - 1)
        .saturating_sub(WIDTH / 2)
        .min(count.saturating_sub(WIDTH));
    let shown: String = line
        .replace('\t', " ")
        .chars()
        .skip(skip)
        .take(WIDTH)
        .collect();
    let end = skip + shown.chars().count();
    let token = parse::tokens(source)
        .into_iter()
        .find(|token| token.start == at)
        .map_or(1, |token| {
            token.raw.lines().next().unwrap_or("").chars().count()
        });
    let marks = token.min((end + 1).saturating_sub(place.column)).max(1);
    let gutter = format!("  {} | {}", place.line, if skip > 0 { "..." } else { "" });
    let after = if end < count { "..." } else { "" };
    let indent = " ".repeat(gutter.chars().count() + place.column - 1 - skip);
    writeln!(out, "{gutter}{shown}{after}\n{indent}{}", "^".repeat(marks)).unwrap();
}

/// Single insertions, deletions and replacements between two names.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}
/// The nearest other name in the file, or else in the library.
fn suggestion(source: &str, name: &str) -> Option<String> {
    let allowed = match name.len() {
        0..=2 => return None,
        3 | 4 => 1,
        _ => 2,
    };
    // A colon follows a section label too, but directly inside "#{" it
    // follows a key. An attribute is not a name to suggest either.
    let tokens = parse::tokens(source);
    let mut names = Vec::new();
    let mut open = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token.raw {
            "{" | "#{" | "(" | "[" | "#[" => open.push(token.raw),
            "}" | ")" | "]" => {
                open.pop();
            }
            _ if token.name => {
                let label = tokens.get(i + 1).is_some_and(|next| next.raw == ":")
                    && open.last() != Some(&"#{");
                if !label && (i == 0 || tokens[i - 1].raw != "@") {
                    names.push(token.raw)
                }
            }
            _ => (),
        }
    }
    let library = ARGUMENTS.lines().filter_map(|line| line.split(' ').next());
    names
        .into_iter()
        .chain(library)
        .chain(["puts", "read"])
        .filter(|other| *other != name && other.len().abs_diff(name.len()) <= allowed)
        .map(|other| (distance(name, other), other))
        .filter(|(n, _)| *n <= allowed)
        .min_by_key(|(n, _)| *n)
        .map(|(_, other)| other.to_owned())
}
