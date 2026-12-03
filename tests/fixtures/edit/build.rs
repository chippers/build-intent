//! Rewrites its input in place with the same bytes, using std::fs::write inside edit.

fn main() {
    build_instructions::edit(&["input.txt"], || {
        std::fs::write("input.txt", "one\n").unwrap();
    })
    .unwrap();
}
