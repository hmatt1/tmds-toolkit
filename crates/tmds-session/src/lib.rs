//! The open project of TMDS Studio, without a UI, a GPU, files, threads or a clock of its own (`docs/studio/session.md`).
//!
//! So far this is the design's first trial: the playback of the medal ghosts. Views hold a [`Studio`], with which they can read
//! the [`State`] and send [`Command`]s. The app's shell holds the [`Shell`] of the same session, which applies them, moves the
//! clock and runs the jobs.

#![forbid(unsafe_code)]

mod before;
pub mod build;
mod cameras;
mod chase;
pub mod choices;
mod clock;
mod commands;
mod crowd;
mod csv;
mod document;
mod drive;
#[cfg(test)]
mod drive_tests;
mod error;
#[cfg(test)]
mod examples;
mod film;
mod finished;
#[cfg(test)]
mod finished_tests;
mod frame;
mod ghost_looks;
#[cfg(test)]
mod ghost_looks_tests;
mod guests;
#[cfg(test)]
mod guests_tests;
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
#[cfg(test)]
mod outside_tests;
mod over;
mod own;
pub mod own_blocks;
mod physics;
mod race;
mod race_display;
mod registry;
mod rival;
#[cfg(test)]
mod rival_tests;
mod runs;
#[cfg(test)]
mod runs_tests;
mod score;
#[cfg(test)]
mod seen_tests;
mod session;
mod shape;
#[cfg(test)]
mod sound_tests;
mod sounds;
mod studio;
#[cfg(test)]
mod tests;
mod tries;
#[cfg(test)]
mod tries_tests;
mod vec3;

pub use cameras::{
    Bumper, CameraChoice, Cameras, CarCamera, Far, Habits, Met, Rig, Seen as SeenView, Shot,
};
pub use chase::{Chase, View, Watched, turn};
pub use clock::{SPEEDS, Transport, WhenHidden};
pub use commands::*;
pub use crowd::{
    CROWD_BY, CarPlace, Crowd, CrowdBy, CrowdCount, CrowdLook, CrowdTaste, Elsewhere,
    MAX_TRIES_SHOWN, Portion, TryIs, USUAL_TRIES, Way as TryWay, read_pack,
};
pub use csv::{CsvChange, CsvPreview, CsvRow, without_names};
pub use document::{Document, EditCx, Part, Value, Whose};
pub use drive::{COUNTDOWN, Check, Driving, Ended, Grade, Preparing, Wheel};
pub use error::{Error, Kind};
pub use film::{
    FilmFile, FilmMade, InTheApp, OffBy, VideoKind, VideoOver, VideoQuality, VideoSize,
};
pub use finished::{AtFinish, Fate};
pub use frame::{CarOptions, Placed, cars, rolled};
pub use ghost_looks::{
    GapsBy, GhostFilter, GhostKind, GhostLook, MAX_TAG, MAX_TAGS, SOLID, SelectHow,
};
pub use guests::{Doings, LeftToAsk};
pub use history::{By, Caller, Hands, History};
pub use jobs::{Ask, JobId, JobState, Slice};
pub use kept::{LastDrive, Stored, drive_number};
pub use keys::{Does, Keys, is_modifier};
pub use lines::{
    Fixed, Gradient, LINE_HEIGHT, Legend, LineBy, LineColour, LineLook, LinePart, LinePreset,
    LineRange, LineWidth, NEXT_S, OPACITIES, PRESETS, Passed, RAMP, RANGES, Rgb, STOPS, Segment,
    Spreads, Stop, TRAIL_S, Through, Way, WidthIn,
};
pub use looks::{CarLamps, Looks, PUFFS, Puff, Seen};
pub use names::{
    Change, GhostKey, GhostRef, Ghosts, Moment, OwnMoment, TrackName, Which, track_named,
    track_title,
};
pub use over::{Audience, Over, StartLamp, StartSign};
pub use own::{
    FileFrom, GhostFile, MAX_CALL, MAX_GHOSTS, MAX_NAME, MAX_OFFSET, MAX_SHOWN, SKINS, clean_text,
    from_base64, to_base64,
};
pub use physics::{
    Estimate, Force, Known, Lab, Overlays, Pull, Seen as SeenStep, StageName, Text, Who, forces,
    phase_line, phase_title, sentences, surface_name, text_of, with_unit,
};
pub use race::{Driver, Entry, Ground, Live, Origin, Race, Recording, can_drive, gap, point_name};
pub use race_display::{RaceDisplay, ShownSplit};
pub use registry::{CommandKind, FieldSpec, Spec};
pub use rival::{Against, Best, Verdict, Whence};
pub use runs::{
    CarAt, Driven, Ending, MAX_RUNS, MAX_STEPS, OF_A_RUN, Press, Rewrite, Run, RunButton,
    presses_of, to_make,
};
pub use score::{Retries, Score, best_is_called, goals_of, retries_text};
pub use session::{Answer, Behind, Session, Stage, State, Waiting};
pub use shape::{EnvironmentName, EventName, Needs, Options, Overwrite, Shape, Visit};
pub use sounds::{
    Effect, EffectChange, Eyes, ForWhom, How, Listening, Loudness, Preset, SeenPreset, Switch,
    Turn, die,
};
pub use studio::{Build, Grounds, Picture, Reader, Report, Shell, Studio, Wish};
/// A step in full, for the physics lab.
pub use tmds_sim::record;
/// What the keys of whoever drives press, how the drive stands, and what it is driven on.
pub use tmds_sim::{Buttons, Status, World};
pub use tries::LastTry;
