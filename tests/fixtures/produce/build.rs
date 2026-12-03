//! Rewrites a file it declares with the same bytes, using std::fs::write inside produce.

fn main() {
    println!("cargo::rerun-if-changed=generated.txt");

    build_instructions::produce(&["generated.txt"], || {
        std::fs::write("generated.txt", "generated\n").unwrap();
    })
    .unwrap();
}
