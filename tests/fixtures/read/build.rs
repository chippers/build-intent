//! Declares inputs from a direct read and an external reader.

use std::{fs, io};

use build_intent::{BuildContext, Discovery};

fn main() -> io::Result<()> {
    let mut ctx = BuildContext::new();
    ctx.read("input.txt")?;
    ctx.discover_inputs(|| {
        let input = "discovered.txt";
        let bytes = fs::read(input)?; // mimicking a dependency/call we can't control
        Ok::<_, io::Error>(Discovery::new(bytes, [input]))
    })?;

    Ok(())
}
