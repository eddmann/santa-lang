//! Resolve every import before analysis, including ones in skipped branches.
//! The caller supplies either a native file reader or a virtual source map.
use crate::{parse_error, syntax, Finding, Report};
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};
use tinsel_analysis::{Module, Modules};
use tinsel_diagnostics::Error;
use tinsel_syntax::{parser::decode_string, Kind, Node, Token};

fn normalize(path: &Path) -> Option<PathBuf> {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() && !result.has_root() {
                    return None; // above the virtual root
                }
            }
            _ => result.push(part),
        }
    }
    Some(result)
}

struct Graph<'a> {
    read: &'a dyn Fn(&Path) -> std::io::Result<String>,
    seen: HashMap<PathBuf, Option<usize>>,
    modules: Modules,
    next_token: usize,
}

// Each imported lambda must keep the original tokens available when the
// checker later specializes it at a call in another file.
fn rebase(n: &mut Node, base: usize) -> Option<usize> {
    if n.kind == Kind::Section {
        return Some(n.start);
    }
    n.start += base;
    n.end += base;
    n.kids.iter_mut().find_map(|child| rebase(child, base))
}

type Failure = (&'static str, String);

impl Graph<'_> {
    fn resolve(
        &mut self,
        from: &Path,
        name: &str,
        site: usize,
        depth: usize,
    ) -> Result<usize, Failure> {
        let invalid = || ("Import", format!("invalid module path `{name}`"));
        if !(name.starts_with("./") || name.starts_with("../"))
            || !name.ends_with(".santa")
            || name.contains(['\\', '\0'])
        {
            return Err(invalid());
        }
        let path = normalize(&from.with_file_name(name)).ok_or_else(invalid)?;
        let label = path.display().to_string();
        if let Some(&id) = self.seen.get(&path) {
            return id.ok_or_else(|| ("Import", format!("cyclic import of {label}")));
        }
        if depth >= 64 {
            return Err(("Resource", "module nesting limit exceeded".into()));
        }
        self.seen.insert(path.clone(), None);
        let mut source = (self.read)(&path).map_err(|e| {
            let code = if e.kind() == std::io::ErrorKind::InvalidData {
                "Syntax"
            } else {
                "Import"
            };
            (code, format!("cannot import {label}: {e}"))
        })?;
        if source.starts_with('\u{feff}') {
            source.remove(0);
        }
        let (tokens, mut root) =
            tinsel_syntax::parse(&source).map_err(|e| (parse_error(&e), format!("{label}:{e}")))?;
        let base = self.next_token;
        self.next_token += tokens.len();
        if let Some(i) = rebase(&mut root, base) {
            let e = Error::at(
                &source,
                tokens[i].offset,
                "sections are only allowed in the entry file",
            );
            return Err(("Section", format!("{label}:{e}")));
        }
        let edges: Vec<_> = imports(&tokens).collect();
        let id = self.modules.files.len();
        self.modules.files.push(Module {
            source,
            root,
            path: label,
            site,
        });
        for (at, relative) in edges {
            let target = self.resolve(&path, &relative, site, depth + 1)?;
            self.modules.targets.insert(base + at, target);
        }
        self.seen.insert(path, Some(id));
        Ok(id)
    }
}

// After a successful parse, every import keyword has a String token after it.
fn imports<'a>(tokens: &'a [Token<'_>]) -> impl Iterator<Item = (usize, String)> + 'a {
    tokens
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0].text == "import")
        .map(|(i, pair)| (i, decode_string(pair[1].text)))
}

pub(super) fn check(
    source: &str,
    origin: Option<&Path>,
    read: &dyn Fn(&Path) -> std::io::Result<String>,
    report_types: bool,
) -> Result<Report, Finding> {
    let src = source.strip_prefix('\u{feff}').unwrap_or(source);
    let (mut tokens, root) = tinsel_syntax::parse(src).map_err(syntax)?;
    // The entry's own sections come before anything it imports (§3.3).
    let sections = tinsel_analysis::check_sections(src, &tokens, &root);
    if !sections.diagnostics.is_empty() {
        return Ok(sections);
    }
    let path = origin.and_then(normalize);
    let mut graph = Graph {
        seen: HashMap::new(),
        modules: Modules::default(),
        read,
        next_token: tokens.len(),
    };
    if let Some(entry) = &path {
        graph.seen.insert(entry.clone(), None);
    }
    for (i, name) in imports(&tokens) {
        let target = match &path {
            Some(entry) => graph.resolve(entry, &name, i, 0),
            None => Err(("Import", "a file origin is required for imports".into())),
        };
        match target {
            Ok(id) => {
                graph.modules.targets.insert(i, id);
            }
            Err((code, message)) => {
                let e = Error::at(src, tokens[i].offset, message);
                return Err(Finding {
                    line: e.line,
                    column: e.column,
                    code,
                    message: e.message,
                });
            }
        }
    }
    // Borrow the final source storage after all files are loaded.
    for module in &graph.modules.files {
        tokens.extend(tinsel_syntax::lexer::scan(&module.source).expect("already parsed"));
    }
    Ok(tinsel_analysis::analyze_modules(
        src,
        &tokens,
        &root,
        report_types,
        &graph.modules,
    ))
}
