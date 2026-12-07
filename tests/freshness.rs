//! Builds the crates in `tests/fixtures/` with real cargo.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use cargo_metadata::Message;

use self::Freshness::{Dirty, Fresh};

/// Cargo without our crate, so we know the harness can tell fresh from dirty.
#[test]
fn control() {
    let mut fixture = Fixture::new("control");
    assert_eq!(fixture.build(), Dirty);

    // The build script's write is newer than cargo's record of the run, so it reruns once more.
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);

    // Cargo only watches what the build script declared.
    fixture.write("undeclared.txt", "undeclared\n");
    assert_eq!(fixture.build(), Fresh);

    // Writing the same contents still moves the mtime, and for now that's all cargo checks.
    fixture.write("input.txt", "one\n");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);
}

/// Reading a file through our crate declares it, and only it.
#[test]
fn read_declares() {
    let mut fixture = Fixture::new("read");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);

    fixture.write("undeclared.txt", "undeclared\n");
    assert_eq!(fixture.build(), Fresh);

    fixture.write("input.txt", "one\n");
    assert_eq!(fixture.build(), Dirty);
}

/// Reading a missing file still declares it, so the build script reruns every build.
#[test]
fn read_missing() {
    let fixture = Fixture::new("read_missing");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Dirty);
}

/// Writing a file declares it, and the same bytes don't rerun the build script.
#[test]
fn write_same_bytes() {
    let mut fixture = Fixture::new("write");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);

    fixture.write("undeclared.txt", "undeclared\n");
    assert_eq!(fixture.build(), Fresh);

    fixture.write("generated.txt", "generated\n");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);
}

/// Updating a file declares it, and the same bytes don't rerun the build script.
#[test]
fn update_same_bytes() {
    let mut fixture = Fixture::new("update");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);

    fixture.write("undeclared.txt", "undeclared\n");
    assert_eq!(fixture.build(), Fresh);

    fixture.write("generated.txt", "generated\n");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);
}

/// Reading an environment variable through our crate declares it.
#[test]
fn var_declares() {
    let mut fixture = Fixture::new("var");
    fixture.env("BUILD_INSTRUCTIONS_VAR", "one");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);

    fixture.env("BUILD_INSTRUCTIONS_VAR", "two");
    assert_eq!(fixture.build(), Dirty);
    assert_eq!(fixture.build(), Fresh);
}

/// Whether cargo recompiled a fixture's own crate.
#[derive(Debug, PartialEq)]
enum Freshness {
    /// Cargo didn't recompile the crate.
    Fresh,

    /// Cargo recompiled the crate.
    Dirty,
}

/// A value of cargo's `build.fingerprint` setting.
#[derive(Clone, Copy)]
enum Fingerprint {
    Mtime,
    Content,
}

impl Fingerprint {
    /// The setting's value, also used as the name of its target directory.
    fn name(self) -> &'static str {
        match self {
            Self::Mtime => "mtime",
            Self::Content => "content",
        }
    }

    /// A cargo that builds with this fingerprint.
    fn cargo(self) -> Command {
        match self {
            // The cargo running these tests.
            Self::Mtime => Command::new(env!("CARGO")),
            // Content fingerprints are still nightly-only.
            Self::Content => {
                let mut cargo = Command::new("rustup");
                cargo.args(["run", "nightly", "cargo", "-Zchecksum-freshness"]);
                cargo.args(["--config", r#"build.fingerprint="content""#]);
                cargo
            }
        }
    }
}

/// A crate in `tests/fixtures/`, built with every [`Fingerprint`].
///
/// Dropping it restores every file a test wrote.
struct Fixture {
    name: &'static str,
    dir: PathBuf,
    target: PathBuf,

    /// The bytes each written file had before the write.
    originals: Vec<(PathBuf, Vec<u8>)>,

    /// Environment variables every build gets.
    env: BTreeMap<&'static str, &'static str>,
}

impl Fixture {
    fn new(name: &'static str) -> Self {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);

        // A target left from an earlier run would make the first build fresh.
        if fs::exists(&target).unwrap() {
            fs::remove_dir_all(&target).unwrap();
        }

        Self {
            name,
            dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name),
            target,
            originals: Vec::new(),
            env: BTreeMap::new(),
        }
    }

    /// Builds with every [`Fingerprint`], which have to agree.
    ///
    /// The second build sees any file the first one's build script changed, so fixtures only change
    /// files in OUT_DIR, since each build has its own.
    fn build(&self) -> Freshness {
        let mtime = self.build_with(Fingerprint::Mtime);
        let content = self.build_with(Fingerprint::Content);
        assert_eq!(mtime, content, "{}: the mtime and content fingerprints disagree", self.name);
        mtime
    }

    fn build_with(&self, fingerprint: Fingerprint) -> Freshness {
        let output = fingerprint
            .cargo()
            .args(["build", "--offline", "--locked", "--message-format=json"])
            .env("CARGO_TARGET_DIR", self.target.join(fingerprint.name()))
            .env("RUSTC_WRAPPER", "")
            .env_remove("RUSTFLAGS")
            .envs(&self.env)
            .current_dir(&self.dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        let fresh = Message::parse_stream(&output.stdout[..])
            .map(Result::unwrap)
            .find_map(|message| match message {
                Message::CompilerArtifact(artifact) if artifact.target.name == self.name => {
                    Some(artifact.fresh)
                }
                _ => None,
            })
            .unwrap();

        if fresh { Fresh } else { Dirty }
    }

    fn write(&mut self, path: &str, contents: &str) {
        let path = self.dir.join(path);
        self.originals.push((path.clone(), fs::read(&path).unwrap()));
        fs::write(path, contents).unwrap();
    }

    /// Sets an environment variable for every build after this.
    fn env(&mut self, key: &'static str, value: &'static str) {
        self.env.insert(key, value);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Backwards, so a file written twice ends up with its first original.
        for (path, original) in self.originals.iter().rev() {
            fs::write(path, original).unwrap();
        }
    }
}
