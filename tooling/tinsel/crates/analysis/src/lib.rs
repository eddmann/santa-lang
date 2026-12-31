//! Optional, non-executing analysis of Santa source.
mod calls;
mod collections;
mod expressions;
mod flow;
mod matching;
mod scope;
mod types;
mod words;
use matching::{Cover, Verdict};
use scope::{BindingInfo, Captured, Env, Future};
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::LazyLock,
};
use tinsel_diagnostics::{Finding, Report};
use tinsel_syntax::{Class, Kind::*, Node, Token, AND, COALESCE, COMPOSE, EQUALITY, OR, PIPE};
use types::*;
use words::phrase;

static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../../stdlib/catalog.json")).unwrap()
});

/// How a pattern treats a value that does not fit it (§6.2).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// let and parameters. A mismatch is an error and missing slots are nil.
    Required,
    /// if let. A mismatch takes the other branch and missing slots are nil.
    Optional,
    /// match arms. Every slot is present.
    Matching,
}
type Diagnostics = BTreeMap<(usize, &'static str), String>;

/// A dependency's syntax uses indexes in the shared token array. Its offsets
/// stay local to the original file. The site belongs to the entry source.
pub struct Module {
    pub root: Node,
    pub path: String,
    pub source: String,
    pub site: usize,
}

#[derive(Default)]
pub struct Modules {
    pub files: Vec<Module>,
    pub targets: HashMap<usize, usize>,
}

struct Analyzer<'a> {
    modules: &'a Modules,
    // The value and findings of each module, in a preview or an actual run.
    imported: HashMap<(usize, bool), (Ty<'a>, Diagnostics)>,
    entry_end: usize,
    tokens: &'a [Token<'a>],
    diagnostics: Diagnostics,
    hints: BTreeMap<usize, String>,
    report_types: bool,
    // A limit on specialization, independent of the cost of syntax/name checks.
    budget: usize,
    // The same for all calls, since library functions can nest over lists.
    calls: usize,
    depth: usize,
    preview: bool,
    holes: HashMap<usize, Ty<'a>>,
    bodies: usize,
    /// Control has left the current Body or branch by return or break.
    dead: bool,
    /// Last, to be dropped after everything that holds a closure.
    captured: Captured<'a>,
}

/// Section placement (§10.1). A program that fails here never gets as far as
/// its imports, so callers check this before resolving them.
pub fn check_sections(src: &str, tokens: &[Token<'_>], root: &Node) -> Report {
    let modules = Modules::default();
    let mut a = Analyzer::new(tokens, root, false, &modules);
    a.validate(root);
    a.report(src, root)
}

/// Analyze a parsed program. Source, tokens and root must come from the same parse.
pub fn analyze(src: &str, tokens: &[Token<'_>], root: &Node, report_types: bool) -> Report {
    analyze_modules(src, tokens, root, report_types, &Modules::default())
}

pub fn analyze_modules(
    src: &str,
    tokens: &[Token<'_>],
    root: &Node,
    report_types: bool,
    modules: &Modules,
) -> Report {
    let mut a = Analyzer::new(tokens, root, report_types, modules);
    a.validate(root);
    if a.diagnostics.is_empty() {
        a.body(root, &mut Env::default());
    }
    a.report(src, root)
}

/// What a Rest binds after `before` positions, with `after` more behind it.
fn remainder<'a>(v: &Ty<'a>, before: usize, after: usize) -> Ty<'a> {
    // Reading to the end for the later positions leaves a concrete List.
    let kind = if after > 0 { LIST } else { v.0 };
    match v.items() {
        Some(items) if matches!(v.0, LIST | LAZY) => {
            let end = items.len().saturating_sub(after);
            let rest = items.get(before..end).unwrap_or_default().to_vec();
            detail(kind, Detail::Items(rest))
        }
        // What is known about the start of a lazy sequence is not known here.
        _ if matches!(kind, LIST | LAZY) => element(kind, v.item()),
        _ => v.narrow(LIST | STREAM),
    }
}
/// Findings that hold whether or not the code runs.
fn lexical(code: &str) -> bool {
    matches!(code, "Name" | "Immutable" | "Import")
}
fn ungroup(mut n: &Node) -> &Node {
    while n.kind == Group {
        n = &n.kids[0]
    }
    n
}
fn last(n: &Node) -> &Node {
    n.kids.last().unwrap()
}
impl<'a> Analyzer<'a> {
    fn new(tokens: &'a [Token<'a>], root: &Node, report_types: bool, modules: &'a Modules) -> Self {
        Analyzer {
            modules,
            imported: HashMap::new(),
            entry_end: root.end,
            tokens,
            diagnostics: BTreeMap::new(),
            hints: BTreeMap::new(),
            report_types,
            budget: 2000,
            calls: 100_000,
            depth: 0,
            preview: false,
            holes: HashMap::new(),
            bodies: 0,
            dead: false,
            captured: Captured::default(),
        }
    }
    fn report(mut self, src: &str, root: &Node) -> Report {
        let diagnostics = std::mem::take(&mut self.diagnostics);
        let hints = std::mem::take(&mut self.hints);
        let mut starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' || b == b'\r' && src.as_bytes().get(i + 1) != Some(&b'\n') {
                starts.push(i + 1)
            }
        }
        // Only now, since a preview can meet the same name many times.
        let mut names = HashMap::new();
        let mut finding = |mut at: usize, code, mut message: String| {
            let name = self.tokens[at].text;
            if code == "Name" && message == words::unknown_name(name) {
                let file = self.file(at);
                message = names
                    .entry(file.start)
                    .or_insert_with(|| words::Names::new(&self.tokens[file]))
                    .suggest(name)
            }
            if at > root.end {
                let files = &self.modules.files;
                let file = &files[files.partition_point(|file| file.root.start <= at) - 1];
                let offset = self.tokens[at].offset;
                let point = tinsel_diagnostics::Error::at(&file.source, offset, code, message);
                message = format!("{}:{point}", file.path);
                at = file.site;
            }
            let offset = self.tokens[at].offset;
            let line = starts.partition_point(|&i| i <= offset);
            Finding {
                line,
                column: src[starts[line - 1]..offset].chars().count() + 1,
                code,
                message,
            }
        };
        Report {
            diagnostics: diagnostics
                .into_iter()
                .map(|((i, c), m)| finding(i, c, m))
                .collect(),
            types: hints
                .into_iter()
                .map(|(i, m)| finding(i, "Inferred", m))
                .collect(),
        }
    }
    /// The tokens of the file that holds this one.
    fn file(&self, at: usize) -> std::ops::Range<usize> {
        let mut starts = self.modules.files.iter().map(|file| file.root.start);
        let end = starts.clone().find(|&i| i > at);
        let start = starts.rfind(|&i| i <= at).unwrap_or(0);
        start..end.unwrap_or(self.tokens.len())
    }
    fn word(&self, n: &Node) -> &'a str {
        self.tokens[n.start].text
    }
    fn issue(&mut self, i: usize, code: &'static str, msg: impl Into<String>) {
        // What follows an early exit never runs, but its names are static.
        if self.dead && !lexical(code) {
            return;
        }
        self.diagnostics
            .entry((i, code))
            .or_insert_with(|| msg.into());
    }
    fn hint(&mut self, i: usize, v: &Ty<'a>) {
        if self.report_types && self.depth == 0 && i < self.entry_end {
            let mut text = format!("{}  {}", self.tokens[i].text, v.describe());
            // A preview is speculative. It must not spend the program's
            // specialization budget, leak a diagnostic or traverse user data.
            if let Some(f) = v.function().filter(|f| !f.variadic && f.remaining() <= 16) {
                let saved = std::mem::take(&mut self.diagnostics);
                let budget = self.budget;
                self.budget = 24;
                let preview = std::mem::replace(&mut self.preview, true);
                let out = self.apply(v.clone(), vec![Some(unknown()); f.remaining()], i);
                self.preview = preview;
                if self.diagnostics.is_empty() && !out.vague() {
                    text.push_str(" → ");
                    text.push_str(&out.describe());
                }
                self.diagnostics = saved;
                self.budget = budget;
            }
            self.hints.insert(i, text);
        }
    }
    fn section(&self, n: &Node) -> &'a str {
        self.word(&n.kids[n.kids.len() - 2])
    }
    /// The Suite of a section in this Body.
    fn suite(&self, n: &'a Node, name: &str) -> Option<&'a Node> {
        let mut kids = n.kids.iter();
        kids.find(|x| x.kind == Section && self.section(x) == name)
            .map(last)
    }
    fn validate(&mut self, root: &Node) {
        let names: HashSet<_> = root
            .kids
            .iter()
            .filter(|n| n.kind == Section)
            .map(|n| self.section(n))
            .collect();
        self.sections(root, &names, None);
    }
    fn nested(&mut self, n: &Node) {
        if n.kind == Section {
            self.issue(
                n.start,
                "Section",
                format!("`{}` cannot go here.", self.section(n)),
            );
            return;
        }
        for child in &n.kids {
            self.nested(child)
        }
    }
    fn sections(&mut self, n: &Node, names: &HashSet<&str>, test: Option<usize>) {
        let mut seen = HashSet::new();
        for node in &n.kids {
            if node.kind != Section {
                self.nested(node);
                continue;
            }
            let name = self.section(node);
            let allowed = match name {
                "input" | "part_one" | "part_two" => true,
                _ => name == "test" && test.is_none(),
            };
            if !allowed {
                self.issue(node.start, "Section", format!("`{name}` cannot go here."));
                continue;
            }
            if node.kids.len() == 3
                && (name != "test" || self.word(&node.kids[0].kids[0]) != "slow")
            {
                self.issue(
                    node.start,
                    "Section",
                    "Only `test` can be marked, and only as `@slow`.",
                );
            }
            match name {
                "input" | "part_one" | "part_two" => {
                    if !seen.insert(name) {
                        self.issue(node.start, "Section", format!("`{name}` appears twice."))
                    }
                    if test.is_some() && name != "input" && !names.contains(name) {
                        self.issue(
                            node.start,
                            "Section",
                            format!("There is no `{name}` to test."),
                        )
                    }
                    self.nested(last(node))
                }
                _ if last(node).kind == Block => self.sections(last(node), names, Some(node.start)),
                _ => self.issue(node.start, "Section", "`test` needs a block in braces."),
            }
        }
        if let Some(start) = test {
            if !seen.contains("part_one") && !seen.contains("part_two") {
                self.issue(start, "Section", "This test has nothing to check.")
            }
        }
    }

    fn uninitialized(&mut self, i: usize, b: &BindingInfo<'a>) -> bool {
        if self.preview {
            return false;
        }
        if let Some(Target::Forward(ready)) = b.value.function().map(|f| &f.target) {
            if !ready.get() {
                self.issue(
                    i,
                    "Name",
                    format!("`{}` has no value yet.", self.tokens[i].text),
                );
                return true;
            }
        }
        false
    }
    /// Whether the name of this token is a function that needs no declaration.
    fn builtin(&self, i: usize) -> bool {
        let name = self.tokens[i].text;
        CATALOG.get(name).is_some() || i < self.entry_end && matches!(name, "read" | "puts")
    }
    fn lookup(&mut self, i: usize, env: &Env<'a>) -> Ty<'a> {
        let name = self.tokens[i].text;
        if let Some(b) = env.get(name) {
            // A captured cell can change across an arbitrary callback.
            if self.uninitialized(i, b) || b.mutable {
                return unknown();
            }
            return b.value.clone();
        }
        let (min, variadic) = match name {
            "read" if i < self.entry_end => (1, false),
            "puts" if i < self.entry_end => (0, true),
            _ => match CATALOG.get(name) {
                Some(s) => (
                    s["parameters"].as_array().unwrap().len(),
                    s.get("rest").is_some(),
                ),
                None => {
                    self.issue(i, "Name", words::unknown_name(name));
                    return unknown();
                }
            },
        };
        callable(min, variadic, Target::Named(name))
    }
    /// The parameters of a lambda, written out or made by placeholders.
    fn parameters(&self, n: &Node) -> Option<(usize, bool)> {
        if n.kind == Lambda {
            let params = &n.kids[0].kids;
            let rest = params.last().is_some_and(|x| x.kind == Prefix);
            return Some((params.len() - usize::from(rest), rest));
        }
        let mut holes = vec![];
        self.free(n, &mut holes);
        (!holes.is_empty()).then_some((holes.len(), false))
    }
    /// The same for a function binding, which can also be memoized (§6.1).
    fn signature(&self, n: &Node, env: &Env<'a>) -> Option<(usize, bool)> {
        let n = ungroup(n);
        if let Some(found) = self.parameters(n) {
            return Some(found);
        }
        if matches!(n.kind, Call | Trailing)
            && ungroup(&n.kids[0]).kind == Atom
            && self.word(ungroup(&n.kids[0])) == "memoize"
            && env.get("memoize").is_none()
            && (n.kind == Trailing || n.kids[1].kids.len() == 1)
        {
            let arg = if n.kind == Trailing {
                last(n)
            } else {
                ungroup(&n.kids[1].kids[0])
            };
            // memoize(_) leaves its argument open and memoizes nothing yet.
            if arg.kind != Atom {
                return self.parameters(arg);
            }
        }
        None
    }
    /// In a binding pattern only the value of a dictionary entry binds.
    /// Tags introduce no names of their own. Rest names count like others.
    fn binding_names(&self, p: &Node, names: &mut Vec<usize>) {
        match p.kind {
            Atom if self.tokens[p.start].class == Class::Name => names.push(p.start),
            Entry => self.binding_names(last(p), names),
            _ => {
                for child in &p.kids {
                    self.binding_names(child, names);
                }
            }
        }
    }
    fn body(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        // The first later binding decides forward lookup (§6.1).
        // Destructuring can block a reservation but never create one.
        self.bodies += 1;
        let id = self.bodies;
        env.enter(id);
        let mut declared = HashSet::new();
        let mut names = Vec::new();
        for x in &n.kids {
            if x.kind != Binding || self.word(x) != "let" {
                continue;
            }
            let pattern = &x.kids[0];
            names.clear();
            self.binding_names(pattern, &mut names);
            for &i in &names {
                let key = self.tokens[i].text;
                let hidden = env.get(key).cloned();
                if !declared.insert(key)
                    || hidden.as_ref().is_some_and(|b| b.future.is_none())
                    || self.builtin(i)
                {
                    continue;
                }
                // A local memoize is an ordinary call, even if it aliases a function.
                let local_memoize = declared.contains("memoize")
                    && matches!(ungroup(last(x)).kind, Call | Trailing)
                    && self.word(ungroup(last(x))) == "memoize";
                let signature = if pattern.kind == Atom && !local_memoize {
                    self.signature(last(x), env)
                } else {
                    None
                };
                let value = match signature {
                    Some((min, rest)) => {
                        callable(min, rest, Target::Forward(Rc::default())).named(key)
                    }
                    None if hidden.is_some() => unknown(),
                    None => continue,
                };
                env.insert(
                    key,
                    BindingInfo {
                        value,
                        mutable: self.tokens[x.start + 1].text == "mut",
                        future: Some(Rc::new(Future {
                            body: id,
                            hidden,
                            blocked: signature.is_none(),
                        })),
                    },
                );
            }
        }
        let mut result = ty(NIL);
        for x in &n.kids {
            if x.kind == Section {
                continue;
            }
            result = self.region(x, env);
            if self.dead {
                result = unknown();
                break;
            }
        }
        let dead = self.dead;
        // Suites see the final ordinary environment, each with an independent frame.
        let mut parts = env.clone();
        let input = match self.suite(n, "input") {
            Some(x) => Some(self.section_value(x, env)),
            // The parts can still depend on the fixture a test supplies.
            None => n
                .kids
                .iter()
                .filter(|x| x.kind == Section && self.section(x) == "test")
                .any(|x| self.suite(last(x), "input").is_some())
                .then(unknown),
        };
        if let Some(value) = input {
            parts.insert(
                "input",
                BindingInfo {
                    value,
                    mutable: false,
                    future: None,
                },
            );
        }
        for x in n.kids.iter().filter(|x| x.kind == Section) {
            match self.section(x) {
                "test" => {
                    self.dead = false;
                    self.body(last(x), &mut env.clone());
                }
                "input" => {}
                _ => {
                    self.section_value(last(x), &parts);
                }
            }
        }
        self.dead = dead;
        result
    }
    fn section_value(&mut self, suite: &'a Node, env: &Env<'a>) -> Ty<'a> {
        self.dead = false;
        self.region(suite, &mut env.clone())
    }
    /// Matching patterns are bound only once `verdict` admits the subject.
    fn bind(&mut self, p: &'a Node, mut v: Ty<'a>, env: &mut Env<'a>, mutable: bool, mode: Mode) {
        let name = self.word(p);
        let expected = match p.kind {
            Tag => tag(name),
            List => LIST | STREAM,
            Dictionary => DICT,
            _ => ANY,
        };
        let failed = mode == Mode::Required && v.0 & expected == 0;
        if failed {
            let (code, name) = match p.kind {
                Tag => ("Type", name),
                List => ("Pattern", "List"),
                _ => ("Pattern", "Dictionary"),
            };
            self.issue(p.start, code, words::expected(name, v.0) + &v.missing());
            // No part of this pattern is tested, but its names still exist.
            v = unknown();
        }
        match p.kind {
            Atom if self.tokens[p.start].class == Class::Name => {
                let value = if mutable { unknown() } else { v };
                self.hint(p.start, &value);
                env.insert(
                    name,
                    BindingInfo {
                        value,
                        mutable,
                        future: None,
                    },
                );
            }
            Tag => {
                if !failed {
                    v = v.narrow(expected)
                }
                self.bind(&p.kids[0], v, env, mutable, mode)
            }
            List => {
                for (i, child) in p.kids.iter().enumerate() {
                    if self.rest(child) {
                        let rest = remainder(&v, i, p.kids.len() - i - 1);
                        self.bind(&child.kids[0], rest, env, mutable, mode);
                        continue;
                    }
                    let item = if let Some(items) = v.items() {
                        self.position(p, i, items.len())
                            .and_then(|j| items.get(j))
                            .cloned()
                            .unwrap_or_else(|| {
                                if child.kind == Atom {
                                    detail(NIL, Detail::Missing(self.word(child), items.len()))
                                } else {
                                    ty(NIL)
                                }
                            })
                    } else if v.0 == OPEN || mode == Mode::Matching {
                        v.item()
                    } else {
                        ty(v.item().0 | NIL)
                    };
                    self.bind(child, item, env, mutable, mode)
                }
            }
            Dictionary => {
                for x in &p.kids {
                    let mut value = unknown();
                    let key = self.word(x);
                    if x.kind == Prefix {
                        value = ty(DICT)
                    } else if !key.contains('\\') {
                        value = Self::field(&v, key.trim_matches('"'));
                    }
                    self.bind(
                        if x.kind == Atom { x } else { last(x) },
                        value,
                        env,
                        mutable,
                        mode,
                    );
                }
            }
            _ => {}
        }
    }
}
