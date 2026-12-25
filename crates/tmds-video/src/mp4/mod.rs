//! The film's file: an ordinary .mp4 with its index in front, so that it begins to play while it is still being loaded, and plays nearly everywhere.
//!
//! [`write`] makes one from what an encoder gives, the same on every system. [`read`] finds the pictures and the sound in a file that a system's
//! encoder has written, because Windows gives us nothing else.

pub mod read;
pub mod write;

pub use read::{Found, Kind, Sample, find_index, is_whole, read_index};
pub use write::Index;
