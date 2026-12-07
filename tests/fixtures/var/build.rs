//! Reads an environment variable through build-intent, and declares nothing by hand.

fn main() {
    let _value = build_intent::BuildContext::new().var("BUILD_INTENT_VAR");
}
