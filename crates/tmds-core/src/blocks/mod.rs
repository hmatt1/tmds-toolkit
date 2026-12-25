//! Blocks of one's own (`docs/studio/own-blocks.md`).
//!
//! - [`OwnBlock`]: a block that wears the number of one of the game's.
//! - [`Lift`]: one of the game's blocks, lifted: its look and what is driven on, by one rule that never changes.
//! - [`Shape`]: what is driven on, a `.hzc` file that was checked. [`Shape::build`] makes one of corners and triangles.

mod block;
pub mod lift;
mod shape;

pub use block::{Look, OwnBlock, Part};
pub use lift::{LIFT_RULE, Lift, LiftError, lift_block, lift_ground, lift_look};
pub use shape::{LeftOut, MAX_BYTES, MAX_REACH, MAX_TRIANGLES, SHAPE_WRITER, Shape, ShapeError};
