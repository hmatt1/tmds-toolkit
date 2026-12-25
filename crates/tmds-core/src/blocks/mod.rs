//! Blocks of one's own (`docs/studio/own-blocks.md`).
//!
//! - [`OwnBlock`]: a block that wears the number of one of the game's.
//! - [`BlockFile`]: one with a name, an author and where it came from, as the file `name.tmdsblock`.
//! - [`findings`]: what is worth saying about a shape before somebody drives on it.
//! - [`Shape`]: what is driven on, a `.hzc` file that was checked. [`Shape::build`] makes one of corners and triangles.

mod block;
mod check;
mod file;
mod shape;
mod zip;

pub use block::{Look, OwnBlock, Part, Words};
pub use check::{
    COPIED_FROM, Copied, Finding, Footprint, GamesShapes, Origin, Place, apart, findings,
    findings_of, games_shapes, triangles_of,
};
pub use file::{
    BasedOn, BlockFile, BlockId, BlockName, Day, FileError, Licence, MAX_FILE, MAX_LOOK, MadeFrom,
};
pub use shape::{LeftOut, MAX_BYTES, MAX_REACH, MAX_TRIANGLES, Shape, ShapeError};
