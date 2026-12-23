//! The open project of TMDS Studio, without a UI, a GPU, files, threads or a clock of its own (`docs/studio/session.md`).
//!
//! So far this is the design's first trial: the playback of the medal ghosts. Views hold a [`Studio`], with which they can read
//! the [`State`] and send [`Command`]s. The app's shell holds the [`Shell`] of the same session, which applies them, moves the
//! clock and runs the jobs.

#![forbid(unsafe_code)]

mod chase;
mod clock;
mod commands;
mod csv;
mod document;
mod drive;
#[cfg(test)]
mod drive_tests;
mod error;
#[cfg(test)]
mod examples;
mod frame;
pub mod heard;
mod history;
mod jobs;
mod kept;
mod keys;
mod lines;
pub mod listener;
mod looks;
#[cfg(test)]
mod looks_tests;
#[cfg(any(test, feature = "made-up"))]
pub mod made_up;
mod names;
#[cfg(test)]
mod outside_tests;
mod over;
mod own;
mod race;
mod registry;
mod runs;
#[cfg(test)]
mod runs_tests;
mod session;
mod shape;
#[cfg(test)]
mod sound_tests;
mod sounds;
mod studio;
#[cfg(test)]
mod tests;
mod vec3;

pub use chase::{Chase, View, turn};
pub use clock::{SPEEDS, Transport, WhenHidden};
pub use commands::*;
pub use csv::{CsvChange, CsvPreview, CsvRow, without_names};
pub use document::{Document, EditCx, Part, Value, Whose};
pub use drive::{COUNTDOWN, Check, Driving, Ended, Grade, Preparing, Wheel};
pub use error::{Error, Kind};
pub use frame::{CarOptions, Placed, cars};
pub use history::{By, Caller, History};
pub use jobs::{Ask, JobId, JobState, Slice};
pub use kept::{LastDrive, Stored, drive_number};
pub use keys::{Does, Keys, is_modifier};
pub use lines::{
    Fixed, Gradient, LINE_HEIGHT, Legend, LineBy, LineColour, LineLook, LinePart, LinePreset,
    LineRange, LineWidth, NEXT_S, OPACITIES, PRESETS, RAMP, RANGES, Rgb, STOPS, Segment, Spreads,
    Stop, Through, WidthIn,
};
pub use looks::{GapsBy, GhostFilter, GhostKind, GhostLook, MAX_TAG, MAX_TAGS, SOLID, SelectHow};
pub use names::{Change, GhostKey, GhostRef, Ghosts, Moment, OwnMoment, Which, track_title};
pub use over::{StartLamp, StartSign};
pub use own::{
    FileFrom, GhostFile, MAX_CALL, MAX_GHOSTS, MAX_NAME, MAX_OFFSET, MAX_SHOWN, SKINS, clean_text,
    from_base64, to_base64,
};
pub use race::{Driver, Entry, Ground, Live, Origin, Race, Recording, gap, point_name};
pub use registry::{CommandKind, FieldSpec, Spec};
pub use runs::{
    CarAt, Driven, Ending, MAX_RUNS, MAX_STEPS, OF_A_RUN, Press, Rewrite, Run, RunButton,
    presses_of, to_make,
};
pub use session::{Answer, Behind, Session, Stage, State, Waiting};
pub use shape::{EnvironmentName, EventName, Needs, Options, Overwrite, Shape, Visit};
pub use sounds::{
    Effect, EffectChange, Eyes, ForWhom, How, Listening, Loudness, Preset, Switch, Turn, die,
};
pub use studio::{Build, Grounds, Picture, Reader, Report, Shell, Studio, Wish};
/// What the keys of whoever drives press, how the drive stands, and what it is driven on.
pub use tmds_sim::{Buttons, Status, World};
