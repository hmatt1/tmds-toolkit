//! 3 million updates on the made-up course, to compare a processor with the same one in WebAssembly. It has no clock of its own, because
//! WebAssembly without a browser has none:
//!
//! ```text
//! cargo build -p tmds-sim --example made_up_speed --release --target wasm32-unknown-unknown
//! node crates/tmds-sim/tests/run_wasm.mjs target/wasm32-unknown-unknown/release/examples/made_up_speed.wasm
//! ```

#[path = "../tests/made_up/mod.rs"]
mod made_up;

use tmds_core::pieces::Environment;
use tmds_sim::{Buttons, step};

const UPDATES: u32 = 3_000_000;

fn main() {
    let mut check = 0;
    for e in Environment::ALL {
        let w = made_up::course(e);
        let mut s = w.start(Buttons::NONE);
        for i in 0..UPDATES / 3 {
            let b = match i % 400 {
                0..=20 => Buttons::ACCELERATE | Buttons::LEFT,
                200..=220 => Buttons::ACCELERATE | Buttons::RIGHT,
                _ => Buttons::ACCELERATE,
            };
            if step(&w, &mut s, b, &mut ()).is_err() {
                s = w.start(Buttons::NONE);
            }
        }
        check ^= w.check_v1(&s);
    }
    println!("{UPDATES} updates, {check:x}");
}
