//! Correct reruns for build scripts.

use std::{fs, io, path::Path};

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
