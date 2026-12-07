//! Rewrites its output with the same bytes inside update, and declares nothing by hand.

fn main() -> std::io::Result<()> {
    build_instructions::BuildContext::new().update(&["generated.txt"], || {
        std::fs::write("generated.txt", "generated\n").unwrap();
    })
}
