//! 3D models out of the game as glTF 2.0 files (`.glb`), which Blender, Windows and most other programs open, and those files
//! read back. What of the DS becomes what, and what is lost: `docs/studio/models.md`.
//!
//! - [`write()`] takes what the renderer draws ([`tmds_render::RenderModel`]), so a file looks like the picture in the app.
//! - [`read()`] reads such a file again, in one of two ways ([`Reading`]): with our own notes in it, which gives back what was
//!   saved, or without them, as every other program does. It is strict and checks the format's rules on the way.
//!
//! No file access: bytes in, bytes out, the same on the desktop and in the browser.

mod colour;
mod glb;
mod png;
mod read;
mod write;

pub use colour::{from_linear, to_linear};
pub use read::{Document, Node, ReadError, Reading, read};
pub use write::{Export, Light, Part, WriteError, Written, write};

/// How far a surface that lies exactly on another one is lifted off it, in metres. The DS draws such a pair by a rule that
/// other programs do not have, and there the two would flicker.
pub const LIFT: f32 = 0.002;
