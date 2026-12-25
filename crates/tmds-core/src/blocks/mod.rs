//! Blocks of one's own (`docs/studio/own-blocks.md`).
//!
//! - [`OwnBlock`]: a block that wears the number of one of the game's.
//! - [`BlockFile`]: one with a name, an author and where it came from, as the file `name.tmdsblock`.
//! - [`Lift`]: one of the game's blocks, lifted: its look and what is driven on, by one rule that never changes.
//! - [`Recipe`]: what somebody has done to a block of the game, without anything of the game in it.
//! - [`findings`]: what is worth saying about a shape before somebody drives on it.
//! - [`Shape`]: what is driven on, a `.hzc` file that was checked. [`Shape::build`] makes one of corners and triangles.

mod block;
mod check;
mod file;
pub mod lift;
mod recipe;
pub mod seen;
mod shape;

pub use block::{Look, OwnBlock, Part, Words};
pub use check::{
    At, COPIED_FROM, Copied, Corners, Finding, Footprint, FromTheGame, GamesShapes, HALF_HAVE,
    LIFTED_FROM, MOST_TRIANGLES, Origin, Place, apart, findings, findings_of, games_shapes,
    triangles_of,
};
pub use file::{
    Before, BlockFile, BlockId, BlockName, Day, FileError, Licence, MAX_FILE, MAX_LOOK, MadeFrom,
    NotAllowed, Thing, makers_allow,
};
pub(crate) use file::{about, is_clear};
pub use lift::{
    Change, Fields, GROUND_RULE, Ground, Grounds, HOLE_RULE, Holes, LIFT_RULE, Lift, LiftError,
    change_block, change_ground, change_look, lift_block, lift_ground, lift_look,
};
pub use recipe::{Base, MAX_RECIPE, RECIPE, Recipe, RecipeError};
pub use shape::{LeftOut, MAX_BYTES, MAX_REACH, MAX_TRIANGLES, SHAPE_WRITER, Shape, ShapeError};
