//! The lines that ghosts have driven (R8): where they run. What they look like is still the app's (`tracks/ghost_lines.rs`).

use crate::race::Driver;
use crate::vec3::{length, sub};

/// How far above the car's origin, along its up direction, the driven line runs: through the middle of the car (u).
const LINE_HEIGHT: f32 = 0.5;
/// Shorter steps of the driven line are left out (u).
const LINE_STEP: f32 = 0.2;

/// A piece of a driven line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

impl Driver {
    /// The driven path as lines through the middle of the car.
    pub fn path(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        let point = |i: usize| -> Option<[f32; 3]> {
            let m = self.ghost.records().get(i)?.matrix().m;
            let f = |v: i32| v as f32 / 4096.0;
            Some(std::array::from_fn(|k| {
                f(m[3][k]) + f(m[1][k]) * LINE_HEIGHT
            }))
        };
        let Some(mut from) = point(0) else {
            return out;
        };
        let last = self.ghost.records().len() - 1;
        for i in 1..=last {
            let Some(to) = point(i) else { break };
            if self.ghost.is_jump(i) {
                from = to;
                continue;
            }
            if length(sub(to, from)) >= LINE_STEP || i == last {
                out.push(Segment { a: from, b: to });
                from = to;
            }
        }
        out
    }
}
