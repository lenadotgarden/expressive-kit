//! Prints the command table with JSON Schemas (feeds `gen-types.mjs`).
//! Run: `cargo run -q -p counter-domain --example schemas --features schemars`.

fn main() {
    println!(
        "{}",
        kit_registry::schema_document::<counter_domain::Counter>()
    );
}
