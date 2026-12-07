//! Let cargo alone decide when this reruns.

use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=input.txt");

    let generated = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("generated.txt");
    println!("cargo::rerun-if-changed={}", generated.display());

    if !std::fs::exists(&generated).unwrap() {
        std::fs::write(&generated, "generated\n").unwrap();
    }
}
