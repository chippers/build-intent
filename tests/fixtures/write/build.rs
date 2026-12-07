//! Writes its output with the same bytes, and declares nothing by hand.

fn main() -> std::io::Result<()> {
    build_intent::BuildContext::new().write("generated.txt", "generated\n")
}
