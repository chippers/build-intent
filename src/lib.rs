//! Correct reruns for build scripts.

use std::{fs, io, path::Path};

/// Writes bytes to path, skipping if disk already has those exact bytes.
pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    if fs::read(&path).is_ok_and(|current| current == contents.as_ref()) {
        return Ok(());
    }

    fs::write(path, contents)
}
