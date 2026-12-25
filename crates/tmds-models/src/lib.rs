//! 3D models out of the game: converted for the renderer, put together, and saved as glTF 2.0 files (`.glb`), which Blender, Windows
//! and most other programs open. What of the DS becomes what, and what is lost: `docs/studio/models.md`.
//!
//! - [`adapter`]: a model file and the files it is loaded with ([`load_set`]) as the renderer draws them; [`Converter`] for all of a race.
//! - [`things`]: a model, a block, a car or a whole track, put together as a [`Thing`]; [`wanted`]: the same by a name.
//! - [`Thing::write`] takes what the renderer draws ([`tmds_render::RenderModel`]), so a file looks like the picture in the app.
//! - [`read()`] reads such a file again, in one of two ways ([`Reading`]): with our own notes in it, which gives back what was
//!   saved, or without them, as every other program does. It is strict and checks the format's rules on the way.
//! - [`open()`](open::open) opens a file from anywhere, also one of ours that Blender has saved again, and says what is different.
//! - [`into_game`]: blocks of one's own into a copy of the game.
//!
//! No file access and no graphics card: bytes in, bytes out, the same on the desktop, in the browser and on the command line.

pub mod adapter;
mod colour;
mod convert;
mod dict;
mod glb;
pub mod into_game;
pub mod lifted;
#[cfg(test)]
mod made_up_tests;
pub mod open;
mod place;
mod png;
mod read;
mod set;
mod stand;
#[cfg(any(test, feature = "made-up"))]
pub mod synth;
pub mod things;
pub mod wanted;
mod write;

pub use convert::{Converted, Converter, Spec, Use, race_colours, race_config, with_lamps};
pub use place::{Bounds, apply, corners, extend_box, transform};
pub use read::{Document, Node, ReadError, Reading, read};
pub use set::{LoadedSet, load_set};
pub use stand::{bounds, remove_stand};
pub use things::Thing;
pub use write::{Layer, Light, WriteError, Written};

/// How far a surface that lies exactly on another one is lifted off it, in metres. The DS draws such a pair by a rule that
/// other programs do not have, and there the two would flicker.
const LIFT: f32 = 0.002;
