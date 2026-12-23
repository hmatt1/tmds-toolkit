//! What all cars of an environment share, as the kernels find it: one block in the GPU's memory (`image.rs`).

use std::mem::offset_of;
use std::sync::Arc;

use tmds_py::episode::{Given, Task};
use tmds_py::line::Line;
use tmds_sim_gpu::{State, World};

pub struct Placed {
    pub world: World,
    pub line: Line,
    pub task: Task,
    pub start: State,
}

/// As `tmds_py::episode::LAYOUT`.
pub const LAYOUT: [usize; 5] = [
    size_of::<Placed>(),
    offset_of!(Placed, world),
    offset_of!(Placed, line),
    offset_of!(Placed, task),
    offset_of!(Placed, start),
];

impl Placed {
    /// Copies of everything, also of what the world's `Arc`s share.
    #[allow(dead_code)]
    pub fn new(world: &World, line: &Line, task: &Task, start: &State) -> Self {
        Self {
            world: World {
                track: Arc::new((*world.track).clone()),
                car: Arc::new((*world.car).clone()),
                rules: world.rules,
            },
            line: line.clone(),
            task: task.clone(),
            start: *start,
        }
    }

    #[allow(dead_code)]
    pub fn given(&self) -> Given<'_> {
        Given {
            world: &self.world,
            line: &self.line,
            task: &self.task,
            start: &self.start,
        }
    }
}
