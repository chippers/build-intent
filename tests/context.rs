//! Uses a build context on real files, without cargo.

use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use build_intent::{BuildContext, ChangedFile};

mod util;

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
    fs::write(&changed, "two\n").unwrap();
    ctx.read(&changed).unwrap();
    assert_eq!(ctx.read(&absent).unwrap_err().kind(), io::ErrorKind::NotFound);
    fs::remove_file(&removed).unwrap();

    let finished = ctx.finish();
    assert_eq!(paths(&finished), [changed, removed]);
    assert!(finished[0].is_modified());
    assert!(finished[1].is_missing());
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

    fs::write(&created, "three\n").unwrap();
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

    fs::write(&created, "three\n").unwrap();
    assert_eq!(paths(&ctx.finish()), [created]);
}

fn paths(changed: &[ChangedFile]) -> Vec<&Path> {
    changed.iter().map(ChangedFile::path).collect()
}

/// Paths to named files, automatically handling build directories.
fn files<const N: usize>(test: &str, names: [&str; N]) -> [PathBuf; N] {
    let dir = util::test_dir(test);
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
