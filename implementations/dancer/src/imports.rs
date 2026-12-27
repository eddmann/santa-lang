//! Resolve the graph while emitting bytecode. Visiting entries have no
//! prototype yet, so even a cycle through dead code fails before execution.
use super::{
    bytecode::{compile, Proto},
    *,
};
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => (),
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            Component::ParentDir if out.has_root() => (),
            _ => out.push(part),
        }
    }
    out
}

pub(crate) struct Linker<'a> {
    source: Option<PathBuf>,
    read: &'a mut dyn FnMut(&Path) -> Option<Vec<u8>>,
    seen: HashMap<PathBuf, Option<usize>>,
    depth: usize,
    pub modules: Vec<Rc<Proto>>,
}

impl<'a> Linker<'a> {
    pub fn new(entry: Option<&Path>, read: &'a mut dyn FnMut(&Path) -> Option<Vec<u8>>) -> Self {
        let source = entry.map(normalize);
        let mut seen = HashMap::new();
        if let Some(path) = &source {
            seen.insert(path.clone(), None);
        }
        Self {
            source,
            read,
            seen,
            depth: 0,
            modules: vec![],
        }
    }

    pub fn link<T>(
        &mut self,
        bytes: &[u8],
        emit: impl Fn(syntax::Body, &[usize]) -> Result<T>,
    ) -> Result<T> {
        let parsed = parser::parse(bytes)?;
        // Section placement is checked by the emitter, including nested blocks
        // and test fixtures. Validate with dummy slots before touching another
        // file. Only a file containing both sections and imports needs this pass.
        if parsed.has_sections && !parsed.imports.is_empty() {
            emit(parsed.body.clone(), &vec![0; parsed.imports.len()])?;
        }
        let ids = parsed
            .imports
            .into_iter()
            .map(|(pos, path)| self.resolve(&path, pos))
            .collect::<Result<Vec<_>>>()?;
        emit(parsed.body, &ids)
    }
    fn resolve(&mut self, relative: &str, pos: Pos) -> Result<usize> {
        let error = || Error::new("Import", pos).because(format!("cannot import {relative:?}"));
        if !(relative.starts_with("./") || relative.starts_with("../"))
            || !relative.ends_with(".santa")
            || relative.contains(['\\', '\0'])
        {
            return Err(error());
        }
        let base = self
            .source
            .as_deref()
            .and_then(Path::parent)
            .ok_or_else(error)?;
        let path = normalize(&base.join(relative));
        if let Some(id) = self.seen.get(&path) {
            return id.ok_or_else(|| {
                Error::new("Import", pos).because(format!("cyclic import of {}", path.display()))
            });
        }
        if self.depth >= 256 {
            return Err(Error::new("Resource", pos));
        }
        let bytes = (self.read)(&path).ok_or_else(error)?;
        self.seen.insert(path.clone(), None);
        let parent = self.source.replace(path.clone());
        self.depth += 1;
        let result = self.link(&bytes, |body, ids| compile(&body, false, ids));
        let code = result.map_err(|mut e| {
            let detail = e.detail.as_deref().unwrap_or(e.code);
            e.detail = Some(format!("{}: {}", path.display(), detail).into());
            e
        })?;
        self.source = parent;
        self.depth -= 1;
        let id = self.modules.len();
        self.modules.push(code);
        self.seen.insert(path, Some(id));
        Ok(id)
    }
}
