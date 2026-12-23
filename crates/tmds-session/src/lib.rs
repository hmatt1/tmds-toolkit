//! The open project of TMDS Studio, without a UI, a GPU, files, threads or a clock of its own (`docs/studio/session.md`).
//!
//! So far this is the design's first trial: the playback of the medal ghosts. Views hold a [`Studio`], with which they can read
//! the [`State`] and send [`Command`]s. The app's shell holds the [`Shell`] of the same session, which applies them, moves the
//! clock and runs the jobs.

#![forbid(unsafe_code)]

mod chase;
pub mod choices;
mod clock;
mod commands;
mod document;
mod drive;
#[cfg(test)]
mod drive_tests;
mod error;
#[cfg(test)]
mod examples;
mod frame;
pub mod heard;
#[cfg(test)]
mod held_tests;
mod history;
mod jobs;
mod kept;
mod keys;
mod lines;
pub mod listener;
mod looks;
#[cfg(any(test, feature = "made-up"))]
pub mod made_up;
mod names;
mod over;
mod own;
mod physics;
mod race;
mod race_display;
mod registry;
mod runs;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod seen_tests;
mod session;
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
pub use document::{Document, EditCx, Part, Value, Whose};
pub use drive::{COUNTDOWN, Check, Driving, Ended, Grade, Preparing, Wheel};
pub use error::{Error, Kind};
pub use frame::{CarOptions, Placed, cars, rolled};
pub use history::{By, Caller, History};
pub use jobs::{Ask, JobId, JobState, Slice};
pub use kept::{LastDrive, Stored, drive_number};
pub use keys::{Does, Keys, is_modifier};
pub use lines::{
    Fixed, Gradient, LINE_HEIGHT, Legend, LineBy, LineColour, LineLook, LinePart, LinePreset,
    LineRange, LineWidth, NEXT_S, OPACITIES, PRESETS, Passed, RAMP, RANGES, Rgb, STOPS, Segment,
    Spreads, Stop, TRAIL_S, Through, Way, WidthIn,
};
pub use looks::{CarLamps, Looks, PUFFS, Puff, Seen};
pub use names::{Change, GhostKey, GhostRef, Ghosts, Moment, OwnMoment, Which};
pub use over::{Audience, Over, StartLamp, StartSign};
pub use own::{FileFrom, GhostFile, MAX_CALL, MAX_GHOSTS, MAX_OFFSET, MAX_SHOWN, SKINS};
pub use physics::{
    Estimate, Force, Known, Lab, Overlays, Pull, Seen as SeenStep, StageName, Text, Who, forces,
    phase_line, phase_title, sentences, surface_name, text_of, with_unit,
};
pub use race::{Driver, Entry, Ground, Live, Origin, Race, Recording, gap, point_name};
pub use race_display::{RaceDisplay, ShownSplit};
pub use registry::{CommandKind, FieldSpec, Spec};
pub use runs::{
    CarAt, Driven, Ending, MAX_RUNS, MAX_STEPS, OF_A_RUN, Press, Rewrite, Run, RunButton,
    presses_of, to_make,
};
pub use session::{Behind, Session, Stage, State};
pub use sounds::{
    Effect, EffectChange, Eyes, ForWhom, How, Listening, Loudness, Preset, SeenPreset, Switch,
    Turn, die,
};
pub use studio::{Build, Grounds, Picture, Reader, Report, Shell, Studio, Wish};
/// A step in full, for the physics lab.
pub use tmds_sim::record;
/// What the keys of whoever drives press, how the drive stands, and what it is driven on.
pub use tmds_sim::{Buttons, Status, World};
