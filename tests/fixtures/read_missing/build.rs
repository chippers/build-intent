//! Reads a file that doesn't exist through build-intent, and declares nothing by hand.

fn main() {
    build_intent::BuildContext::new().read("missing.txt").unwrap_err();
}
