//! Reads its input through build-instructions, and declares nothing by hand.

fn main() -> std::io::Result<()> {
    build_instructions::BuildContext::new().read("input.txt")?;
    Ok(())
}
