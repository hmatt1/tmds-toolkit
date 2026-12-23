//! Ghosts: recorded drives. Spec: `docs/formats/ghosts.md`.
//!
//! - [`Ghost::decode`]: a file to a compact array of records, checked record by record against the game's writer; where
//!   the stream really ends and why ([`StreamEnd`]); leftover bytes counted, never decoded (1-3).
//! - [`Ghost::pose`], [`Ghost::pose_at`]: a [`crate::cars::CarPose`] for a record or a clock time, without allocating
//!   (4, 5).
//! - [`Ghost::checkpoint_time`], [`Ghost::splits`], [`compare_splits`], [`split_difference`]: times as the HUD has them
//!   (6).
//! - [`Ghost::speed_raw`], [`Ghost::speed_kmh`], [`Ghost::positions`], [`Ghost::distances_u`]: speed and path (8).
//! - [`run_track`]: the race's own checkpoint and lap logic on the recorded path, and how far a ghost's times run ahead
//!   of its records ([`TrackRun::clock_ahead_ticks`], 7.3).
//! - [`Medal`], [`MedalGhost`], [`load_medals`], [`ghost_skins`]: the 270 medal ghosts.
//! - [`RawRecord`], [`GhostState`], [`RecordWriter`]: `readFrame` and `writeFrame` step by step.
//! - [`RecordingHeader`]: the rest of a file, written as the game's recorder fills it; [`TrackLayout`]: which track it is for
//!   (`docs/formats/studio-ghost.md`).
//!
//! # Units
//! A **record** is one frame of a recording, from 0. A **tick** is one step of the race clock, [`TICK`] = 0x44 fx32 raw
//! seconds. Record i belongs to race time i × [`TICK`]. Playback shows [`RECORDS_PER_SECOND`] records per real second:
//! race time runs 0.68 % slower than real time. Positions are fx32 raw (`4096` = 1 u = 1 m).
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::cars::{CarLibrary, PoseSource};
//! use tmds_core::ghosts::{Interpolation, advance_ticks, load_medals};
//! use tmds_core::tracks::TrackSource;
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let source = TrackSource::parse("sta/practice/0").unwrap();
//! let medals = load_medals(&vfs, &source)?;
//! let rig = CarLibrary::from_vfs(&vfs)?.rig(source.folder_environment.unwrap());
//! // One clock for all ghosts; per frame:
//! let end = medals.iter().map(|g| g.last_tick()).fold(0.0, f64::max);
//! let ticks = advance_ticks(0.0, 1.0 / 60.0, 1.0, 0.0..=end);
//! for ghost in &medals {
//!     if let Some(pose) = ghost.pose_at(ticks, Interpolation::Off) {
//!         let parts = rig.assemble(&pose, PoseSource::Recording)?;
//!         println!("{:?}", parts.body.to_f64());
//!     }
//! }
//! # Ok(()) }
//! ```

mod file;
mod library;
mod play;
mod record;
mod run;
mod splits;
mod write;

pub use file::{Ghost, GhostHeader, GhostRecord, MAX_RECORDS, Stop, StopReason, StreamEnd};
pub use library::{GHOST_SKINS, Medal, MedalGhost, ghost_skins, load_ghost, load_medals};
pub use play::{
    Interpolation, MAX_INTERPOLATED_STEP, MAX_INTERPOLATED_TURN, advance_ticks, roll_wheels,
    speed_between,
};
pub use record::{
    CarSample, EncodedRecord, GhostState, MAX_RECORD_LEN, MAX_ROW_DOT, PositionField,
    ROW_TOLERANCE, RawRecord, RecordWriter, flags,
};
pub use run::{Crossing, TrackRun, run_track, trigger_look_ahead};
pub use splits::{
    Split, SplitComparison, SplitDifference, SplitPoint, compare_splits, split_difference,
};

pub use write::{GAME_BUFFER, GAME_BUFFER_REST, RecordingHeader, TrackLayout, track_layout};

use crate::vfs::VfsError;

/// `frameTime`: one step of the race clock, fx32 raw seconds.
pub const TICK: i32 = 0x44;
/// `refreshRate`: display frames per second, fx32 raw. The speedometer multiplies by it.
pub const REFRESH_RATE: i32 = 0x3_BD38;
/// Records shown per real second at speed 1 ([`REFRESH_RATE`] as a number).
pub const RECORDS_PER_SECOND: f64 = REFRESH_RATE as f64 / 4096.0;

/// Errors from reading a ghost or using it. A stream that breaks off is **not** one: see [`StreamEnd`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GhostError {
    #[error("the ghost is {len} bytes, too short for its {what} ({needed} bytes)")]
    Truncated {
        what: &'static str,
        len: usize,
        needed: usize,
    },
    /// The game reads nothing more of such a file.
    #[error("ghost version {0}, the game only loads version 4")]
    Version(u32),
    #[error("{laps} laps x {checkpoints} checkpoints do not fit into a file of {len} bytes")]
    TableSize {
        laps: u32,
        checkpoints: u32,
        len: usize,
    },
    #[error("the ghost has more than {limit} {what}")]
    Limit { what: &'static str, limit: usize },
    #[error("{path}: {source}")]
    Vfs {
        path: String,
        #[source]
        source: VfsError,
    },
    #[error("{path}: {source}")]
    File {
        path: String,
        #[source]
        source: Box<GhostError>,
    },
    #[error("{0} has no medal ghosts: only the 90 races have")]
    NoGhosts(String),
    /// Two ghosts, or a ghost and a track, that do not belong together.
    #[error("{0}")]
    Mismatch(String),
}
