//! Reads its input through build-intent, and declares nothing by hand.

fn main() -> std::io::Result<()> {
    build_intent::BuildContext::new().read("input.txt")?;
    Ok(())
}
