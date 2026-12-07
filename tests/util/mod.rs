use std::{
    fs,
    path::{Path, PathBuf},
};

/// An empty directory for this test.
///
/// Each test binary has its own, so tests never share one however they're run.
pub fn test_dir(name: impl AsRef<Path>) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(env!("CARGO_CRATE_NAME")).join(name);
    if fs::exists(&dir).unwrap() {
        fs::remove_dir_all(&dir).unwrap();
    }

    fs::create_dir_all(&dir).unwrap();
    dir
}
