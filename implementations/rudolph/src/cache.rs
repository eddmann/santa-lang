//! Optional cache of native code, never runtime state. The configured directory
//! is trusted executable storage just like the compiler installation. Ignore
//! it unless private, absolute and owned by this user. Compare the full input
//! after hashing so collisions cannot select a different Santa program.
use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

pub(super) struct Cache {
    // Keep the directory open across the lookup and publication.
    _dir: fs::File,
    root: PathBuf,
    entry: PathBuf,
    identity: Vec<u8>,
}

impl Cache {
    pub fn open(kind: &str, source: &str) -> Option<Self> {
        let path = PathBuf::from(env::var_os("SANTA_RUDOLPH_CACHE")?);
        if !path.is_absolute() {
            return None;
        }
        if !path.exists() {
            let _ = fs::DirBuilder::new().mode(0o700).create(&path);
        }
        let dir = fs::File::open(path).ok()?;
        let meta = dir.metadata().ok()?;
        if !meta.is_dir()
            || meta.mode() & 0o077 != 0
            || meta.uid() != fs::metadata("/proc/self").ok()?.uid()
        {
            return None;
        }
        use std::os::fd::AsRawFd;
        let root = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
        let mut key = DefaultHasher::new();
        // The module links against the running binary. Even local rebuilds
        // can change its ABI without changing the language version.
        let exe = fs::metadata("/proc/self/exe").ok()?;
        // Retain the entire identity beside the module. Revalidate mode,
        // compiler, toolchain and source even if two hashes collide.
        let mut identity = format!(
            "source-v2 {kind} {} {} {} {} {}\n",
            exe.dev(),
            exe.ino(),
            exe.mtime(),
            exe.mtime_nsec(),
            exe.len()
        )
        .into_bytes();
        let toolchain = env::var_os("SANTA_LLVM");
        identity.push(u8::from(toolchain.is_some()));
        identity.extend_from_slice(toolchain.as_deref().unwrap_or_default().as_encoded_bytes());
        identity.push(0);
        identity.extend_from_slice(source.as_bytes());
        identity.hash(&mut key);
        let entry = root.join(format!("{:016x}", key.finish()));
        Some(Self {
            _dir: dir,
            root,
            entry,
            identity,
        })
    }
    /// The identity followed by the length and digest of the module. Loading a
    /// truncated ELF raises SIGBUS, so damage must show before it is mapped.
    fn seal(&self, module: &[u8]) -> Vec<u8> {
        let mut digest = DefaultHasher::new();
        module.hash(&mut digest);
        let mut out = self.identity.clone();
        out.extend(format!("\0{} {:016x}", module.len(), digest.finish()).bytes());
        out
    }
    pub fn get(&self) -> Option<PathBuf> {
        let path = self.entry.join("module.so");
        let seal = self.seal(&fs::read(&path).ok()?);
        (fs::read(self.entry.join("identity")).ok()? == seal).then_some(path)
    }
    pub fn publish(&self, artifact: &Path) -> std::io::Result<()> {
        // Another process may have published the same module meanwhile.
        if self.get().is_some() {
            return Ok(());
        }
        let module = fs::read(artifact)?;
        let temp = tempfile::tempdir_in(&self.root)?;
        let next = temp.path().join("next");
        fs::create_dir(&next)?;
        for (name, bytes) in [("module.so", &module), ("identity", &self.seal(&module))] {
            let mut file = fs::File::create(next.join(name))?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        // Concurrent publishers race only on these atomic renames. A damaged
        // entry moves aside and disappears with the temporary directory.
        let _ = fs::rename(&self.entry, temp.path().join("old"));
        fs::rename(next, &self.entry)
    }
}
