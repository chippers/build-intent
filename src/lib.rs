//! Correct reruns for build scripts.

use std::{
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
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    build_rs::output::rerun_if_changed(&path);
    fs::read(path)
}

/// Writes bytes to path, skipping if disk already has those exact bytes.
pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    if fs::read(&path).is_ok_and(|current| current == contents.as_ref()) {
        return Ok(());
    }

    fs::write(path, contents)
}

/// Runs f, then puts back the mtime of each path it rewrote with the same bytes.
pub fn produce<P: AsRef<Path>, T>(paths: &[P], f: impl FnOnce() -> T) -> io::Result<T> {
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
