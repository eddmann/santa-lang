//! Resolve every import before analysis, including ones in skipped branches.
//! The caller supplies either a native file reader or a virtual source map.
use crate::{syntax, Finding, Report};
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
        return Some(n.kids[n.kids.len() - 2].start);
    }
    n.start += base;
    n.end += base;
    n.kids.iter_mut().find_map(|child| rebase(child, base))
}

type Failure = (&'static str, String);

/// An import in a dependency has its own path and location in front of what
/// is wrong with it. One in the entry has none.
struct Edge<'a> {
    from: &'a Path,
    place: String,
    /// The path as written, with its quotes.
    literal: &'a str,
}

impl Graph<'_> {
    fn resolve(&mut self, edge: Edge, site: usize, depth: usize) -> Result<usize, Failure> {
        let Edge {
            from,
            place,
            literal,
        } = edge;
        let invalid = || ("Import", format!("{place}Cannot import {literal}."));
        let name = &decode_string(literal);
        if !(name.starts_with("./") || name.starts_with("../"))
            || !name.ends_with(".santa")
            || name.contains(['\\', '\0'])
        {
            return Err(invalid());
        }
        let path = normalize(&from.with_file_name(name)).ok_or_else(invalid)?;
        let label = path.display().to_string();
        if let Some(&id) = self.seen.get(&path) {
            let message = format!("{place}Importing {literal} leads back to itself.");
            return id.ok_or(("Import", message));
        }
        if depth >= 64 {
            let message = format!("{place}The imports are nested too deeply.");
            return Err(("Resource", message));
        }
        self.seen.insert(path.clone(), None);
        let mut source = (self.read)(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidData {
                let message = format!("{label}: The program is not valid UTF-8.");
                ("Syntax", message)
            } else {
                invalid()
            }
        })?;
        if source.starts_with('\u{feff}') {
            source.remove(0);
        }
        let (tokens, mut root) =
            tinsel_syntax::parse(&source).map_err(|e| (e.code, format!("{label}:{e}")))?;
        let base = self.next_token;
        self.next_token += tokens.len();
        if let Some(i) = rebase(&mut root, base) {
            let message = format!("`{}` cannot go here.", tokens[i].text);
            let e = Error::at(&source, tokens[i].offset, "Section", message);
            return Err((e.code, format!("{label}:{e}")));
        }
        let edges: Vec<_> = imports(&tokens)
            .map(|(i, literal)| {
                let e = Error::at(&source, tokens[i].offset, "Import", "");
                (i, format!("{label}:{e}"), literal.to_owned())
            })
            .collect();
        let id = self.modules.files.len();
        self.modules.files.push(Module {
            source,
            root,
            path: label,
            site,
        });
        for (at, place, literal) in edges {
            let edge = Edge {
                from: &path,
                place,
                literal: &literal,
            };
            let target = self.resolve(edge, site, depth + 1)?;
            self.modules.targets.insert(base + at, target);
        }
        self.seen.insert(path, Some(id));
        Ok(id)
    }
}

// After a successful parse, every import keyword has a String token after it.
fn imports<'a>(tokens: &'a [Token<'a>]) -> impl Iterator<Item = (usize, &'a str)> + 'a {
    tokens
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0].text == "import")
        .map(|(i, pair)| (i, pair[1].text))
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
    for (i, literal) in imports(&tokens) {
        let target = match &path {
            Some(from) => {
                let place = String::new();
                let edge = Edge {
                    from,
                    place,
                    literal,
                };
                graph.resolve(edge, i, 0)
            }
            None => Err(("Import", format!("Cannot import {literal}."))),
        };
        match target {
            Ok(id) => {
                graph.modules.targets.insert(i, id);
            }
            Err((code, message)) => {
                return Err(syntax(Error::at(src, tokens[i].offset, code, message)));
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
