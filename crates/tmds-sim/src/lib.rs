//! TrackMania DS driving, exactly as the game computes it: with the same start and the same buttons, every number equals the
//! game's, step by step. No drawing, no sound, no I/O, no floating point.
//!
//! - [`World`]: what does not change in a race, the track ([`TrackMap`]) and the car ([`CarModel`]). Any number of cars on any
//!   number of threads can share it.
//! - [`State`]: everything that does. Copy it to save it, assign it to restore it.
//! - [`step`]: one update of 1/59.83 of a second, from the [`Buttons`] held in it.
//! - [`Trace`]: a look into the step, stage by stage and value by value. `&mut ()` looks at nothing and costs nothing.
//!
//! The rules are `docs/formats/physics.md` and `docs/formats/collision.md`; how they were compared with the game's own code is
//! in `docs/oracle.md`, "M10".
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::{cars::CarLibrary, rom::Rom, vfs::Vfs};
//! use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
//! use tmds_sim::{Buttons, World, step};
//! let rom = Rom::open(bytes)?;
//! let vfs = Vfs::from_rom(&rom)?;
//! let (tracks, cars) = (TrackLibrary::from_rom(&rom, &vfs)?, CarLibrary::from_vfs(&vfs)?);
//! let track = tracks.load(&vfs, &TrackSource::parse("sta/easy/0").unwrap(), PlaceOptions::default())?;
//! let world = World::load(&vfs, &tracks, &cars, &track)?;
//! let mut state = world.start(Buttons::NONE);
//! for _ in 0..600 {
//!     step(&world, &mut state, Buttons::ACCELERATE, &mut ())?;
//! }
//! println!("{:?} m from the origin", state.car.body.position.map(|v| v / 4096));
//! # Ok(()) }
//! ```

#![deny(clippy::float_arithmetic)]

mod buttons;
mod car;
mod map;
pub mod math;
mod near;
mod physics;
mod race;
mod rays;
mod state;
pub mod trace;

use std::sync::Arc;

pub use buttons::Buttons;
pub use car::{CarModel, NETWORK_BOUNCE, model_height};
pub use map::{
    Body, GRID, MAX_TRIANGLES, MAX_TRIGGERS, Mesh, NO_PIECE, Piece, PieceParts, TrackMap,
    TrackParts, Triangle, Trigger,
};
pub use math::Frame;
pub use near::{MAX_SHAPES, NearPieces, Shape, cell_ahead};
pub use physics::step_car;
pub use race::{step, step_frames};
pub use rays::{FirstHits, Hit, MAX_RAYS, Ray, RayKind, Target, cast_rays};
pub use state::{AirTurn, CarState, RaceState, State, TriggerState, Wheel};
pub use trace::{Detail, Stage, Trace};

use tmds_core::cars::CarLibrary;
use tmds_core::tracks::{Track, TrackKind, TrackLibrary};
use tmds_core::vfs::Vfs;

/// Why a [`World`] cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupError {
    /// The track has no start piece to put a car on.
    NoStart,
    Track(String),
    Car(String),
    Mesh(String),
    /// A file of the game is missing or damaged: its path, and why.
    File(String, String),
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetupError::NoStart => f.write_str("the track has no start"),
            SetupError::Track(why) => write!(f, "this track cannot be driven: {why}"),
            SetupError::Car(why) => write!(f, "this car cannot be driven: {why}"),
            SetupError::Mesh(why) => write!(f, "a collision mesh cannot be used: {why}"),
            SetupError::File(path, why) => write!(f, "{path}: {why}"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Why a drive cannot go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stop {
    /// Six pieces are close to the car. The game has room for five and writes the sixth outside its own memory, so what the
    /// real game does from here on cannot be known (collision.md 3.4).
    SixthNearPiece { piece: u8 },
    /// The car has crossed the finish and rolled out.
    RaceOver,
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::SixthNearPiece { piece } => write!(
                f,
                "sixth near piece ({piece}): here the original game writes outside its own memory, so the drive cannot be \
                 continued exactly"
            ),
            Stop::RaceOver => f.write_str("the race is over"),
        }
    }
}

impl std::error::Error for Stop {}

/// The rules around the drive (physics.md 8.4). The car is the same in all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Rules {
    /// Races, quick races and platform tracks, built-in or your own. A platform track's result is
    /// [`RaceState::respawn_count`] instead of the time.
    #[default]
    Race,
    /// A puzzle's drive: always one lap, and one more update after the run-out.
    Puzzle,
    /// The track editor's drive from the start to the finish. After the finish nothing puts the car back.
    TestDrive,
}

/// What does not change in a race. Cloning it is cheap: track and car are shared.
#[derive(Debug, Clone)]
pub struct World {
    pub track: Arc<TrackMap>,
    pub car: Arc<CarModel>,
    pub rules: Rules,
}

impl World {
    /// With the rules of a race.
    pub fn new(track: Arc<TrackMap>, car: Arc<CarModel>) -> Self {
        Self {
            track,
            car,
            rules: Rules::Race,
        }
    }

    pub fn with_rules(self, rules: Rules) -> Self {
        Self { rules, ..self }
    }

    /// A track of the game with its own car, and a puzzle with its own rules.
    pub fn load(
        vfs: &Vfs<'_>,
        tracks: &TrackLibrary,
        cars: &CarLibrary,
        track: &Track,
    ) -> Result<Self, SetupError> {
        Ok(Self::new(
            Arc::new(TrackMap::load(vfs, tracks, track)?),
            Arc::new(CarModel::load(vfs, cars, track.placement.environment)?),
        )
        .with_rules(match track.source.kind {
            TrackKind::Puzzle => Rules::Puzzle,
            _ => Rules::Race,
        }))
    }
}
