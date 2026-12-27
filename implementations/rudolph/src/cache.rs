//! Optional cache of native code, never runtime state. The configured directory
//! is trusted executable storage just like the compiler installation. Ignore
//! it unless private, absolute and owned by this user. Compare the full input
//! after hashing so collisions cannot select a different Santa program.
use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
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
            "source-v1 {kind} {} {} {} {} {}\n",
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
    pub fn get(&self) -> Option<PathBuf> {
        (fs::read(self.entry.join("identity")).ok()? == self.identity)
            .then(|| self.entry.join("module.so"))
    }
    pub fn publish(&self, artifact: &Path) -> std::io::Result<()> {
        let temp = tempfile::tempdir_in(&self.root)?;
        fs::copy(artifact, temp.path().join("module.so"))?;
        fs::write(temp.path().join("identity"), &self.identity)?;
        // Concurrent publishers race only on this atomic rename.
        fs::rename(temp.path(), &self.entry)
    }
}
