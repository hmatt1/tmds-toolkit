//! Lifts the made-up roads and compares with the files that never change. It fails by panicking, so it also checks the rule where there is no test harness:
//!
//! ```text
//! cargo build -p tmds-core --example lifted_shapes --target wasm32-unknown-unknown --release
//! node crates/tmds-sim/tests/run_wasm.mjs target/wasm32-unknown-unknown/release/examples/lifted_shapes.wasm
//! ```

#[path = "../tests/lifted/mod.rs"]
mod lifted;

fn main() {
    lifted::check();
    println!("the lifted blocks are as they should be");
}
