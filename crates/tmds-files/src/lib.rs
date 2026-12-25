//! What the command line and the app do alike with files on the disk (`docs/studio/into-the-game.md` 2, 6): read one of a limited size, make a **new**
//! one, and make a copy of a person's save. Nothing that is there is ever overwritten or deleted.
//!
//! `tmds-core` and `tmds-session` know no files. In a browser there are none either: this crate builds there, but every call fails.
//!
//! **Privacy:** no error names a path, which can contain the person's name.

#![forbid(unsafe_code)]

pub mod naming;
mod new_file;
mod own_save;
mod read;
mod saves_of;

/// Saves made up for tests: `tmds-core`'s, by their path.
#[cfg(test)]
#[path = "../../tmds-core/tests/common/custom.rs"]
mod made_up;

pub use new_file::{Left, NewFileError, Whole, prepare, write_new};
pub use own_save::{OwnSave, StoreError, Written};
pub use read::{ReadError, read};
pub use saves_of::{belongs_to, saves_of};
