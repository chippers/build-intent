//! Correct reruns for build scripts.

use std::{
    env::{self, VarError},
    ffi::OsStr,
    fs::{self, File},
    io,
    path::Path,
};

/// Reads bytes from path, [rerunning the build script] when it changes.
///
/// A missing file reruns the build script every build until it exists. Panics if the path isn't
/// UTF-8 or has a newline.
///
/// [rerunning the build script]: build_rs::output::rerun_if_changed
#[track_caller]
pub fn read<P: AsRef<Path>>(path: P) -> io::Result<Vec<u8>> {
    build_rs::output::rerun_if_changed(&path);
    fs::read(path)
}

/// Reads an environment variable, [rerunning the build script] when it changes.
///
/// Cargo's own variables, like `TARGET`, are in [`build_rs::input`]. Panics if the name isn't
/// UTF-8 or has a newline.
///
/// [rerunning the build script]: build_rs::output::rerun_if_env_changed
#[track_caller]
pub fn var<K: AsRef<OsStr>>(key: K) -> Result<String, VarError> {
    build_rs::output::rerun_if_env_changed(&key);
    env::var(key)
}

/// Writes bytes to path, skipping if disk already has those exact bytes.
pub fn write<P: AsRef<Path>, C: AsRef<[u8]>>(path: P, contents: C) -> io::Result<()> {
    if fs::read(&path).is_ok_and(|current| current == contents.as_ref()) {
        return Ok(());
    }

    fs::write(path, contents)
}

/// Runs f, then puts back the mtime of each path it rewrote with the same bytes.
pub fn produce<P: AsRef<Path>, F, T>(paths: &[P], f: F) -> io::Result<T>
where
    F: FnOnce() -> T,
{
    let before: Vec<_> = paths
        .iter()
        .map(|path| {
            let bytes = fs::read(path).ok()?;
            let modified = fs::metadata(path).ok()?.modified().ok()?;
            Some((bytes, modified))
        })
        .collect();

    let output = f();

    for (path, before) in paths.iter().zip(before) {
        let Some((bytes, modified)) = before else {
            continue;
        };
        if fs::read(path).is_ok_and(|current| current == bytes) {
            // TODO: when MSRV >= 1.99, look at fs::set_times?
            File::options().write(true).open(path)?.set_modified(modified)?;
        }
    }

    Ok(output)
}

/// Runs f like [`produce`], rerunning the build script when paths change like [`read`].
#[track_caller]
pub fn edit<P: AsRef<Path>, F, T>(paths: &[P], f: F) -> io::Result<T>
where
    F: FnOnce() -> T,
{
    for path in paths {
        build_rs::output::rerun_if_changed(path);
    }

    produce(paths, f)
}
