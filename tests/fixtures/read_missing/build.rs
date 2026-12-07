//! Reads a file that doesn't exist through build-instructions, and declares nothing by hand.

fn main() {
    build_instructions::BuildContext::new().read("missing.txt").unwrap_err();
}
