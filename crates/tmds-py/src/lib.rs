//! Training agents to drive: many cars at once, with progress, observations and rewards, for Python and
//! [Gymnasium](https://gymnasium.farama.org/). The design is `docs/studio/training.md`; how to use it, `docs/training.md`.
//!
//! Everything but the module `python` works, and is tested, without Python.

pub mod cars;
pub mod course;
pub mod episode;
pub mod kit;
pub mod made_up;
pub mod observe;
#[cfg(feature = "python")]
mod python;
pub mod setup;
pub mod tree;
pub mod way;
