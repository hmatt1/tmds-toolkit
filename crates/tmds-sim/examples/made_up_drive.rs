//! Drives the made-up course and compares with the pinned results. It needs nothing of the game and fails by panicking, so it also
//! checks the simulation where there is no test harness:
//!
//! ```text
//! cargo build -p tmds-sim --example made_up_drive --target wasm32-unknown-unknown --release
//! node crates/tmds-sim/tests/run_wasm.mjs target/wasm32-unknown-unknown/release/examples/made_up_drive.wasm
//! ```

#[path = "../tests/made_up/mod.rs"]
mod made_up;

fn main() {
    assert_eq!(
        made_up::sine_table(),
        tmds_core::tracks::fx::SIN_COS_TABLE_SHA1_HEX,
        "the sine table"
    );
    assert_eq!(made_up::results(), made_up::PINNED);
    assert_eq!(made_up::step_results(), made_up::PINNED_STEPS);
    println!("the made-up drives are as they should be");
}
