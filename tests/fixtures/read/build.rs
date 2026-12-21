//! Declares inputs from a direct read and an external reader.

use std::{fs, io};

use build_intent::BuildContext;

fn main() -> io::Result<()> {
    let mut ctx = BuildContext::new();
    ctx.read("input.txt")?;

    let input = "declared.txt";
    fs::read(input)?; // mimicking a dependency/call we can't control
    ctx.declare(input);

    Ok(())
}
