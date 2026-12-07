//! Correct reruns for build scripts.

use std::{
    collections::BTreeMap,
    env::VarError,
    ffi::OsStr,
    fmt,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A file used in the build script changed after.
#[derive(Debug)]
pub struct ChangedFile {
    path: PathBuf,
    kind: Option<io::ErrorKind>,
}

impl ChangedFile {
    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns `true` if the file was modified.
    pub fn is_modified(&self) -> bool {
        self.kind().is_none()
    }

    /// Returns `true` if the file is missing.
    pub fn is_missing(&self) -> bool {
        self.kind() == Some(io::ErrorKind::NotFound)
    }

    /// The internal IO error encountered, if applicable.
    pub fn kind(&self) -> Option<io::ErrorKind> {
        self.kind
    }

    /// The file, unless it still has the mtime the build script saw.
    fn changed(path: PathBuf, before: SystemTime) -> Option<Self> {
        match std::fs::metadata(&path).and_then(|metadata| metadata.modified()) {
            Ok(mtime) if mtime == before => None,
            Ok(_) => Some(Self { path, kind: None }),
            Err(error) => Some(Self { path, kind: Some(error.kind()) }),
        }
    }
}

impl fmt::Display for ChangedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match self.kind() {
            None => write!(f, "file changed after build script: {path}"),
            Some(io::ErrorKind::NotFound) => write!(f, "missing file: {path}"),
            Some(kind) => write!(f, "{kind}: {path}"),
        }
    }
}

/// Tracks the files a build script uses through itself.
///
/// A file used through this should cause a build script to intentionally [rerun if changed].
/// A missing file will cause the build script to always rerun, due to how cargo works.
/// Writing new bytes to a file will cause one more rerun on the next build, for the same reason.
///
/// Files used any other way, like with `std::fs`, are **not** tracked.
///
/// [rerun if changed]: build_rs::output::rerun_if_changed
#[derive(Default)]
pub struct BuildContext {
    /// Each file used, with the first mtime seen.
    used: BTreeMap<PathBuf, SystemTime>,
}

impl BuildContext {
    /// Tracks nothing until use.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a file, rerunning the build script when it changes.
    ///
    /// # Panics
    ///
    /// If the path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn read<P: AsRef<Path>>(&mut self, path: P) -> io::Result<Vec<u8>> {
        let path = path.as_ref();
        build_rs::output::rerun_if_changed(path);

        let contents = Contents::read(path)?;
        self.track(path, contents.mtime);
        Ok(contents.bytes)
    }

    /// Reads an environment variable, rerunning the build script when it changes.
    ///
    /// The variable is declared with [`rerun_if_env_changed`].
    ///
    /// # Panics
    ///
    /// If the name isn't UTF-8 or has a newline.
    ///
    /// [`rerun_if_env_changed`]: build_rs::output::rerun_if_env_changed
    #[track_caller]
    pub fn var<K: AsRef<OsStr>>(&mut self, key: K) -> Result<String, VarError> {
        let key = key.as_ref();
        build_rs::output::rerun_if_env_changed(key);

        std::env::var(key)
    }

    /// Writes a file, unless it already has these exact bytes.
    ///
    /// # Panics
    ///
    /// If the path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn write<P: AsRef<Path>, C: AsRef<[u8]>>(
        &mut self,
        path: P,
        contents: C,
    ) -> io::Result<()> {
        let path = path.as_ref();
        let contents = contents.as_ref();
        build_rs::output::rerun_if_changed(path);

        let mtime = match Contents::read(path) {
            Ok(current) if current.bytes == contents => current.mtime,
            _ => write_file(path, contents)?,
        };

        self.track(path, mtime);
        Ok(())
    }

    /// Runs a closure that writes files, keeping the mtime of any whose bytes didn't change.
    ///
    /// # Errors
    ///
    /// If a file can't be read after the closure, or its mtime can't be put back. The closure's own
    /// result, errors included, comes back in `Ok`.
    ///
    /// # Panics
    ///
    /// If a path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn update<P: AsRef<Path>, F, T>(&mut self, paths: &[P], f: F) -> io::Result<T>
    where
        F: FnOnce() -> T,
    {
        for path in paths {
            build_rs::output::rerun_if_changed(path);
        }

        let before: Vec<_> = paths.iter().map(|path| Contents::read(path.as_ref())).collect();

        let output = f();

        for (path, before) in paths.iter().zip(before) {
            let path = path.as_ref();
            let after = Contents::read(path)?;
            let mtime = match before {
                Ok(before) if before.bytes == after.bytes => put_back(path, before.mtime)?,
                _ => after.mtime,
            };
            self.track(path, mtime);
        }

        Ok(output)
    }

    /// Every tracked file that changed.
    #[must_use]
    pub fn finish(self) -> Vec<ChangedFile> {
        self.used
            .into_iter()
            .filter_map(|(path, before)| ChangedFile::changed(path, before))
            .collect()
    }

    fn track(&mut self, path: &Path, mtime: SystemTime) {
        self.used.entry(path.to_owned()).or_insert(mtime);
    }
}

/// A file's bytes, with its mtime from the same handle.
struct Contents {
    bytes: Vec<u8>,
    mtime: SystemTime,
}

impl Contents {
    fn read(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;

        // before reading, so mtime is never newer than the bytes
        let mtime = file.metadata()?.modified()?;

        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Self { bytes, mtime })
    }
}

/// Writes path, with its mtime from the same handle.
fn write_file(path: &Path, contents: &[u8]) -> io::Result<SystemTime> {
    let mut file = File::create(path)?;
    file.write_all(contents)?;
    file.metadata()?.modified()
}

/// Sets path's mtime, returning the new mtime from the file handle.
fn put_back(path: &Path, mtime: SystemTime) -> io::Result<SystemTime> {
    // TODO: when MSRV >= 1.99, look at std::fs::set_times?
    let file = File::options().write(true).open(path)?;
    file.set_modified(mtime)?;
    file.metadata()?.modified()
}
