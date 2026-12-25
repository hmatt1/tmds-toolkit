//! Building tracks from the game's blocks: a [`Layout`] and the [`Rules`] of the game's editor. Design: `docs/studio/track-builder.md`.
//!
//! - [`Layout`]: up to [`MAX_BLOCKS`] blocks in the places the game's editor would keep them in. Their order decides checkpoint
//!   numbers, the first start and collision variants, so it is part of the track.
//! - [`Rules`]: where a block can stand, which cells it fills, and which blocks it would take the place of.
//!
//! - [`Fits`]: which blocks go on from an open end of a road, worked out from the shapes the car drives on.
//!
//! - [`fullest`]: where so many blocks are close together that the game has no room for them.
//!
//! - [`Puzzle`]: a puzzle of the game, what is left to build with, and whether a layout is a solution of it.
//!
//! - [`Carried`]: a block of one's own that a track carries with it, in place of one of the game's.
//!
//! - [shared]: what of a track is the game's, and how a track is written down for others without that.
//!
//! Nothing here places models: a layout becomes a track as every custom track does, by [`Layout::to_track`],
//! [`Layout::wears`] and [`crate::custom::WornTrack::load`].

mod fit;
mod layout;
mod near;
mod own;
mod puzzle;
mod rules;
pub mod shared;

pub use fit::{
    End, Fits, MOST_FOLLOWED, Meeting, Meshes, Offer, Rests, Road, Roads, Standing, Stop,
};
pub use layout::{Block, Layout, MAX_BLOCKS, MakesShapes};
pub use near::{Crowd, WORTH_A_WORD, fullest};
pub use own::{About, Carried, MAX_OWN, NAMELESS, NotCarried, NotGiven, OwnKey};
pub use puzzle::{NoSolution, NotThis, Puzzle};
pub use rules::{Cannot, Cells, Placed, Rules};
