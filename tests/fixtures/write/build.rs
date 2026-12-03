//! Writes the file it declares, which would rerun on every build with `std::fs::write`.

fn main() {
    println!("cargo::rerun-if-changed=generated.txt");
    build_instructions::write("generated.txt", "generated\n").unwrap();
}
