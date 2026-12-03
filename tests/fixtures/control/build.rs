//! Let cargo alone decide when this reruns.

fn main() {
    println!("cargo::rerun-if-changed=input.txt");
}
