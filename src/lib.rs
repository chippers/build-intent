//! Correct reruns for build scripts.

use std::{
    collections::BTreeMap,
    env::VarError,
    ffi::OsStr,
    fmt,
    fs::{self, File},
    hash::{DefaultHasher, Hasher},
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A file that may have changed after the build script used it.
#[derive(Debug)]
pub struct ChangedFile {
    path: PathBuf,
    change: Change,
}

#[derive(Debug)]
enum Change {
    Modified,
    Unavailable(io::ErrorKind),
}

impl ChangedFile {
    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns `true` if the file's [`Fingerprint`] changed.
    pub fn is_modified(&self) -> bool {
        matches!(self.change, Change::Modified)
    }

    /// Returns `true` if the file is missing.
    pub fn is_missing(&self) -> bool {
        self.kind() == Some(io::ErrorKind::NotFound)
    }

    /// The internal IO error encountered, if applicable.
    pub fn kind(&self) -> Option<io::ErrorKind> {
        match self.change {
            Change::Unavailable(kind) => Some(kind),
            _ => None,
        }
    }

    fn changed<H: Fingerprint>(path: PathBuf, used: &H) -> Option<Self> {
        let change = match fs::read(&path) {
            Err(error) => Change::Unavailable(error.kind()),
            Ok(bytes) if H::of(&bytes) != *used => Change::Modified,
            Ok(_) => return None,
        };

        Some(Self { path, change })
    }
}

impl fmt::Display for ChangedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match self.change {
            Change::Modified => write!(f, "file changed after build script: {path}"),
            Change::Unavailable(io::ErrorKind::NotFound) => write!(f, "missing file: {path}"),
            Change::Unavailable(kind) => write!(f, "{kind}: {path}"),
        }
    }
}

/// Tracks the files a build script uses through itself.
///
/// A file used through this should cause a build script to intentionally [rerun if changed].
/// A missing file will cause the build script to always rerun, due to how cargo works.
/// Writing new bytes to a file will cause one more rerun on the next build, for the same reason.
///
/// [rerun if changed]: build_rs::output::rerun_if_changed
pub struct BuildContext<H = DefaultFingerprint> {
    /// The first baseline for each path.
    used: BTreeMap<PathBuf, H>,
}

impl BuildContext {
    /// Tracks nothing until use.
    pub fn new() -> Self {
        Self::default()
    }
}

impl<H: Fingerprint> BuildContext<H> {
    /// Reads a file, rerunning the build script when it changes.
    ///
    /// # Panics
    ///
    /// If the path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn read<P: AsRef<Path>>(&mut self, path: P) -> io::Result<Vec<u8>> {
        let path = path.as_ref();
        build_rs::output::rerun_if_changed(path);

        let bytes = fs::read(path)?;
        self.track(path, &bytes);
        Ok(bytes)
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

        if !fs::read(path).is_ok_and(|current| current == contents) {
            fs::write(path, contents)?;
        }

        self.track(path, contents);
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
            let after = fs::read(path)?;
            if let Ok(before) = before
                && before.bytes == after
            {
                put_back(path, before.mtime)?;
            }

            self.track(path, &after);
        }

        Ok(output)
    }

    /// Declares a file something else reads, rerunning the build script when it changes.
    ///
    /// [`Self::finish`] can't check it.
    ///
    /// # Panics
    ///
    /// If the path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn declare<P: AsRef<Path>>(&mut self, path: P) {
        build_rs::output::rerun_if_changed(path);
    }

    /// Checks tracked files for changes.
    #[must_use]
    pub fn finish(self) -> Vec<ChangedFile> {
        self.used.into_iter().filter_map(|(path, used)| ChangedFile::changed(path, &used)).collect()
    }

    fn track(&mut self, path: &Path, bytes: &[u8]) {
        self.used.entry(path.to_owned()).or_insert_with(|| H::of(bytes));
    }
}

impl<H> Default for BuildContext<H> {
    fn default() -> Self {
        Self { used: BTreeMap::new() }
    }
}

impl<H> fmt::Debug for BuildContext<H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildContext").field("used", &self.used.keys()).finish()
    }
}

/// Fingerprints a file's bytes to compare later.
pub trait Fingerprint: Eq {
    /// Compute the fingerprint.
    fn of(bytes: &[u8]) -> Self;
}

/// Fingerprints with [`DefaultHasher`].
#[derive(Debug, PartialEq, Eq)]
pub struct DefaultFingerprint(u64);

impl Fingerprint for DefaultFingerprint {
    fn of(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(bytes);
        Self(hasher.finish())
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

/// Sets path's mtime.
fn put_back(path: &Path, mtime: SystemTime) -> io::Result<()> {
    // TODO: when MSRV >= 1.99, look at std::fs::set_times?
    let file = File::options().write(true).open(path)?;
    file.set_modified(mtime)
}
