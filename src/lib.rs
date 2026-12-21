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

/// A file that may have changed after the build script used it.
#[derive(Debug)]
pub struct ChangedFile {
    path: PathBuf,
    change: Change,
}

#[derive(Debug)]
enum Change {
    Modified,
    PossiblyModified,
    Unavailable(io::ErrorKind),
}

impl ChangedFile {
    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns `true` if the file's observed mtime changed.
    pub fn is_modified(&self) -> bool {
        matches!(self.change, Change::Modified)
    }

    /// Returns `true` if the file may have changed during or after discovery.
    pub fn is_possibly_modified(&self) -> bool {
        matches!(self.change, Change::PossiblyModified)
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

    fn changed(path: PathBuf, tracked: TrackedFile) -> Option<Self> {
        let mtime = std::fs::metadata(&path).and_then(|metadata| metadata.modified());
        let change = match (tracked, mtime) {
            (_, Err(error)) => Change::Unavailable(error.kind()),
            (TrackedFile::Observed(before), Ok(mtime)) if mtime != before => Change::Modified,
            (TrackedFile::Discovered(start), Ok(mtime)) if mtime >= start => {
                Change::PossiblyModified
            }
            (_, Ok(_)) => return None,
        };

        Some(Self { path, change })
    }
}

impl fmt::Display for ChangedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match self.change {
            Change::Modified => write!(f, "file changed after build script: {path}"),
            Change::PossiblyModified => {
                write!(f, "file may have changed since discovery began: {path}")
            }
            Change::Unavailable(io::ErrorKind::NotFound) => write!(f, "missing file: {path}"),
            Change::Unavailable(kind) => write!(f, "{kind}: {path}"),
        }
    }
}

/// The output of a discovery operation.
pub struct Discovery<'a, T> {
    output: T,
    paths: Box<dyn Iterator<Item = PathBuf> + 'a>,
}

impl<'a, T> Discovery<'a, T> {
    /// Pairs an output with its input paths.
    pub fn new(
        output: T,
        paths: impl IntoIterator<Item: Into<PathBuf> + 'a, IntoIter: 'a>,
    ) -> Self {
        Self { output, paths: Box::new(paths.into_iter().map(Into::into)) }
    }
}

/// Tracks the files a build script uses through itself.
///
/// A file used through this should cause a build script to intentionally [rerun if changed].
/// A missing file will cause the build script to always rerun, due to how cargo works.
/// Writing new bytes to a file will cause one more rerun on the next build, for the same reason.
///
/// [rerun if changed]: build_rs::output::rerun_if_changed
#[derive(Default)]
pub struct BuildContext {
    /// The first baseline for each path.
    used: BTreeMap<PathBuf, TrackedFile>,
}

enum TrackedFile {
    Observed(SystemTime),
    Discovered(SystemTime),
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

    /// Runs a closure and declares the input paths it returns on success.
    ///
    /// Read inside the closure. [`Self::finish`] flags mtimes at or after the closure's start.
    ///
    /// # Errors
    ///
    /// Returns the closure's error.
    ///
    /// # Panics
    ///
    /// If a returned path isn't UTF-8 or has a newline.
    #[track_caller]
    pub fn discover_inputs<'a, T, E>(
        &mut self,
        discover: impl FnOnce() -> Result<Discovery<'a, T>, E>,
    ) -> Result<T, E> {
        let started = SystemTime::now();
        let Discovery { output, paths } = discover()?;
        for path in paths {
            build_rs::output::rerun_if_changed(&path);
            self.used.entry(path).or_insert(TrackedFile::Discovered(started));
        }

        Ok(output)
    }

    /// Checks tracked files for changes.
    #[must_use]
    pub fn finish(self) -> Vec<ChangedFile> {
        self.used
            .into_iter()
            .filter_map(|(path, tracked)| ChangedFile::changed(path, tracked))
            .collect()
    }

    fn track(&mut self, path: &Path, mtime: SystemTime) {
        self.used.entry(path.to_owned()).or_insert(TrackedFile::Observed(mtime));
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
