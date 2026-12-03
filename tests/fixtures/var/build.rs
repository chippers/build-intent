//! Reads an environment variable through build-instructions, and declares nothing by hand.

fn main() {
    let _value = build_instructions::var("BUILD_INSTRUCTIONS_VAR");
}
