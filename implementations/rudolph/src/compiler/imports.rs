//! Resolve every source dependency before optimization, including references
//! in omitted test suites. Emit each file with independent lexical analysis
//! and a shared table of native bodies.
use super::*;
use std::path::{Component, Path, PathBuf};

fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => (),
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            Component::ParentDir if out.has_root() => (),
            _ => out.push(c),
        }
    }
    out
}

// Relative to the entry's directory. Both paths are normalized.
fn relative(path: &Path, entry: &Path) -> String {
    let mut target = path.components().peekable();
    let mut from = entry.parent().unwrap_or(entry).components().peekable();
    while target.peek().is_some() && target.peek() == from.peek() {
        target.next();
        from.next();
    }
    let up = from.map(|_| "..".into());
    let down = target.map(|c| c.as_os_str().to_string_lossy());
    up.chain(down).collect::<Vec<_>>().join("/")
}

pub(super) struct Linker<'r> {
    read: &'r mut dyn FnMut(&Path) -> Option<Vec<u8>>,
    // None denotes a file on the current dependency chain.
    indices: BTreeMap<PathBuf, Option<usize>>,
    entry: PathBuf,
    next_offset: usize,
    next_line: usize,
}
impl<'r> Linker<'r> {
    pub fn new(
        entry: Option<&Path>,
        size: usize,
        lines: usize,
        read: &'r mut dyn FnMut(&Path) -> Option<Vec<u8>>,
    ) -> Self {
        let entry = entry.map(normalized).unwrap_or_default();
        let indices = BTreeMap::from([(entry.clone(), None)]);
        Self {
            indices,
            read,
            entry,
            next_offset: size + 1,
            next_line: lines,
        }
    }

    pub fn resolve(
        &mut self,
        c: &mut Emitter,
        entry: Option<&Path>,
        imports: Vec<(usize, String)>,
        depth: usize,
    ) -> Result<(), ParseError> {
        for (at, name) in imports {
            let error = |message: &str| ParseError {
                site: None,
                code: "Import",
                at,
                message: format!("{message}: {name:?}"),
            };
            if !(name.starts_with("./") || name.starts_with("../"))
                || !name.ends_with(".santa")
                || name.contains(['\\', '\0'])
            {
                return Err(error("invalid import path"));
            }
            let parent = entry
                .and_then(Path::parent)
                .ok_or_else(|| error("no import resolver"))?;
            let path = normalized(&parent.join(&name));
            let id = if let Some(index) = self.indices.get(&path) {
                index.ok_or_else(|| error("cyclic import"))?
            } else {
                if depth >= 256 {
                    return Err(ParseError {
                        site: None,
                        code: "Resource",
                        at,
                        message: "import chain too deep".into(),
                    });
                }
                self.indices.insert(path.clone(), None);
                let bytes = (self.read)(&path).ok_or_else(|| error("cannot load import"))?;
                let text = std::str::from_utf8(&bytes).map_err(|err| ParseError {
                    site: Some((
                        site(
                            std::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap(),
                            err.valid_up_to(),
                        ),
                        relative(&path, &self.entry),
                    )),
                    code: "Syntax",
                    at,
                    message: "invalid UTF-8".into(),
                })?;
                let base = self.next_offset;
                let id = self.emit(c, &path, text, depth + 1).map_err(|mut e| {
                    if e.site.is_none() {
                        e.at -= base;
                        e.site = Some((site(text, e.at), relative(&path, &self.entry)));
                    }
                    e
                })?;
                self.indices.insert(path, Some(id));
                id
            };
            c.modules.insert(name, id);
        }
        Ok(())
    }

    fn emit(
        &mut self,
        parent: &mut Emitter,
        path: &Path,
        source: &str,
        depth: usize,
    ) -> Result<usize, ParseError> {
        // Pattern binding diagnostics use byte offsets as keys in Data.
        // Reserve disjoint ranges while retaining file-local line numbers.
        let mut positions = Positions::new(source);
        positions.base = self.next_offset;
        positions.above = self.next_line;
        self.next_offset += source.len() + 1;
        self.next_line += positions.count();
        let (ast, imports) = parse_unit(source, positions.base)?;
        let mut child = Emitter {
            positions: &positions,
            data: std::mem::take(&mut parent.data),
            code: std::mem::take(&mut parent.code),
            ..Default::default()
        };
        let first = (positions.above as u64, relative(path, &self.entry));
        child.data.sources.push(first);
        parameters::Plan::scan(&ast, &mut child, true)?;
        self.resolve(&mut child, Some(path), imports, depth)?;
        let body = child.function(None, |c| c.body(&ast, false));
        let id = child.data.modules.len();
        child.data.modules.push(body);
        parent.code = child.code;
        parent.data = child.data;
        Ok(id)
    }
}
