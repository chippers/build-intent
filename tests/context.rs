//! Uses a build context on real files, without cargo.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use build_instructions::{BuildContext, ChangedFile};

/// Finish reports a read file once, if it changed or was removed after its first read.
#[test]
fn read() {
    let [removed, changed, unchanged, absent] =
        files("read", ["removed", "changed", "unchanged", "absent"]);
    fs::write(&removed, "one\n").unwrap();
    fs::write(&changed, "one\n").unwrap();
    fs::write(&unchanged, "one\n").unwrap();

    let mut ctx = BuildContext::new();
    assert_eq!(ctx.read(&unchanged).unwrap(), b"one\n");
    ctx.read(&removed).unwrap();
    ctx.read(&changed).unwrap();
    ctx.read(&changed).unwrap();
    bump_mtime(&changed);
    ctx.read(&changed).unwrap();
    ctx.read(&absent).unwrap_err();
    fs::remove_file(&removed).unwrap();

    assert_eq!(paths(&ctx.finish()), [changed, removed]);
}

/// Write skips the same bytes, keeping the mtime, and writes anything else.
#[test]
fn write() {
    let [same, different, created] = files("write", ["same", "different", "created"]);
    fs::write(&same, "one\n").unwrap();
    fs::write(&different, "one\n").unwrap();
    bump_mtime(&same);
    let same_mtime = mtime(&same);

    let mut ctx = BuildContext::new();
    ctx.write(&same, "one\n").unwrap();
    ctx.write(&different, "two\n").unwrap();
    ctx.write(&created, "two\n").unwrap();

    assert_eq!(mtime(&same), same_mtime);
    assert_eq!(fs::read(&different).unwrap(), b"two\n");
    assert_eq!(fs::read(&created).unwrap(), b"two\n");

    bump_mtime(&created);
    assert_eq!(paths(&ctx.finish()), [created]);
}

/// Update keeps the mtime of a file rewritten with the same bytes, and errors on one left missing.
#[test]
fn update() {
    let [same, different, created, missing] =
        files("update", ["same", "different", "created", "missing"]);
    fs::write(&same, "one\n").unwrap();
    fs::write(&different, "one\n").unwrap();
    bump_mtime(&same);
    bump_mtime(&different);
    let [same_mtime, different_mtime] = [mtime(&same), mtime(&different)];

    let mut ctx = BuildContext::new();
    ctx.update(&[&same, &different, &created], || {
        fs::write(&same, "one\n").unwrap();
        fs::write(&different, "two\n").unwrap();
        fs::write(&created, "two\n").unwrap();
    })
    .unwrap();
    ctx.update(&[&missing], || ()).unwrap_err();

    assert_eq!(mtime(&same), same_mtime);
    assert_ne!(mtime(&different), different_mtime);

    bump_mtime(&created);
    assert_eq!(paths(&ctx.finish()), [created]);
}

/// A changed file says how it changed.
#[test]
fn changed_file() {
    let [modified, removed, parent] = files("changed_file", ["modified", "removed", "parent"]);
    let child = parent.join("child");
    fs::write(&modified, "one\n").unwrap();
    fs::write(&removed, "one\n").unwrap();
    fs::create_dir(&parent).unwrap();
    fs::write(&child, "one\n").unwrap();

    let mut ctx = BuildContext::new();
    ctx.read(&modified).unwrap();
    ctx.read(&removed).unwrap();
    ctx.read(&child).unwrap();
    bump_mtime(&modified);
    fs::remove_file(&removed).unwrap();
    fs::remove_dir_all(&parent).unwrap();
    fs::write(&parent, "one\n").unwrap();

    let finished = ctx.finish();
    assert_eq!(paths(&finished), [modified, child, removed]);
    assert!(finished[0].is_modified());
    assert_eq!(finished[1].kind(), Some(io::ErrorKind::NotADirectory));
    assert!(!finished[1].is_missing());
    assert!(finished[2].is_missing());
}

fn paths(changed: &[ChangedFile]) -> Vec<&Path> {
    changed.iter().map(ChangedFile::path).collect()
}

/// Paths to named files, automatically handling build directories.
fn files<const N: usize>(test: &str, names: [&str; N]) -> [PathBuf; N] {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    if fs::exists(&dir).unwrap() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();

    names.map(|name| dir.join(name))
}

/// The `path` mtime.
fn mtime(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

/// Bump the `path` mtime a second into the future.
fn bump_mtime(path: &Path) {
    let file = File::options().write(true).open(path).unwrap();
    let mtime = file.metadata().unwrap().modified().unwrap();
    file.set_modified(mtime + Duration::from_secs(1)).unwrap();
}
