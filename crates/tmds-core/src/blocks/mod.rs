//! Blocks of one's own (`docs/studio/own-blocks.md`).
//!
//! - [`OwnBlock`]: a block that wears the number of one of the game's.
//! - [`Shape`]: what is driven on, a `.hzc` file that was checked. [`Shape::build`] makes one of corners and triangles.

mod block;
mod shape;

pub use block::{Look, OwnBlock, Part};
pub use shape::{LeftOut, MAX_BYTES, MAX_REACH, MAX_TRIANGLES, Shape, ShapeError};
