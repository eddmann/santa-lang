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

// A diagnostic names a file by its path from the entry's directory.
fn from_entry(base: &Path, path: &Path) -> String {
    let (from, to): (Vec<_>, Vec<_>) = (base.components().collect(), path.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = from[shared..].iter().map(|_| "..".into());
    let down = to[shared..].iter().map(|c| c.as_os_str().to_string_lossy());
    up.chain(down).collect::<Vec<_>>().join("/")
}

pub(crate) struct Linker<'a> {
    base: PathBuf,
    source: Option<PathBuf>,
    // The file being linked, numbered as in the positions of its tokens.
    file: u32,
    read: &'a mut dyn FnMut(&Path) -> Option<Vec<u8>>,
    seen: HashMap<PathBuf, Option<usize>>,
    depth: usize,
    pub modules: Vec<Rc<Proto>>,
    files: Vec<File>,
}

impl<'a> Linker<'a> {
    pub fn new(entry: Option<&Path>, read: &'a mut dyn FnMut(&Path) -> Option<Vec<u8>>) -> Self {
        let source = entry.map(normalize);
        let mut seen = HashMap::new();
        if let Some(path) = &source {
            seen.insert(path.clone(), None);
        }
        let base = source.as_deref().and_then(Path::parent);
        Self {
            base: base.map(Path::to_owned).unwrap_or_default(),
            source,
            file: 0,
            read,
            seen,
            depth: 0,
            modules: vec![],
            files: vec![],
        }
    }
    pub fn files(&self) -> Files {
        self.files.as_slice().into()
    }

    pub fn link<T>(
        &mut self,
        bytes: &[u8],
        emit: impl Fn(syntax::Body, &[usize]) -> Result<T>,
    ) -> Result<T> {
        if self.files.is_empty() {
            self.files.push(File {
                name: None,
                source: bytes.into(),
            });
        }
        let parsed = parser::parse(bytes, self.file)?;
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
        let source = self.files[self.file as usize].source.clone();
        let written = || lexer::following(&source, pos);
        let error = || Error::new("Import", pos).because(format!("Cannot import {}.", written()));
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
                Error::new("Import", pos)
                    .because(format!("Importing {} leads back to itself.", written()))
            });
        }
        if self.depth >= 256 {
            return Err(Error::new("Resource", pos));
        }
        let bytes = (self.read)(&path).ok_or_else(error)?;
        self.seen.insert(path.clone(), None);
        let file = std::mem::replace(&mut self.file, self.files.len() as u32);
        self.files.push(File {
            name: Some(from_entry(&self.base, &path).into()),
            source: bytes.as_slice().into(),
        });
        let parent = self.source.replace(path.clone());
        self.depth += 1;
        let code = self.link(&bytes, |body, ids| compile(&body, false, ids))?;
        self.source = parent;
        self.file = file;
        self.depth -= 1;
        let id = self.modules.len();
        self.modules.push(code);
        self.seen.insert(path, Some(id));
        Ok(id)
    }
}
