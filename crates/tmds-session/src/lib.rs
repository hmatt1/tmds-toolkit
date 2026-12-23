//! The open project of TMDS Studio, without a UI, a GPU, files, threads or a clock of its own (`docs/studio/session.md`).
//!
//! So far this is the design's first trial: the playback of the medal ghosts. Views hold a [`Studio`], with which they can read
//! the [`State`] and send [`Command`]s. The app's shell holds the [`Shell`] of the same session, which applies them, moves the
//! clock and runs the jobs.

#![forbid(unsafe_code)]

mod chase;
mod clock;
mod commands;
mod document;
mod error;
#[cfg(test)]
mod examples;
mod frame;
pub mod heard;
mod history;
mod jobs;
mod lines;
pub mod listener;
#[cfg(any(test, feature = "made-up"))]
pub mod made_up;
mod names;
mod own;
mod race;
mod registry;
mod session;
mod sounds;
mod studio;
#[cfg(test)]
mod tests;
mod vec3;

pub use chase::{Chase, View, turn};
pub use clock::{SPEEDS, Transport, WhenHidden};
pub use commands::*;
pub use document::{Document, EditCx, Part, Value, Whose};
pub use error::{Error, Kind};
pub use frame::{CarOptions, Placed, cars};
pub use history::{By, Caller, History};
pub use jobs::{Ask, JobId, JobState, Slice};
pub use lines::Segment;
pub use names::{Change, GhostKey, GhostRef, Ghosts, Moment, OwnMoment, Which};
pub use own::{FileFrom, GhostFile, MAX_GHOSTS, MAX_OFFSET, MAX_SHOWN, SKINS};
pub use race::{Driver, Entry, Live, Origin, Race, Recording, gap, point_name};
pub use registry::{CommandKind, FieldSpec, Spec};
pub use session::{Behind, Session, Stage, State};
pub use sounds::{Effect, EffectChange, ForWhom, Listening, Loudness, Preset, Switch, Turn, die};
pub use studio::{Picture, Reader, Report, Shell, Studio};
