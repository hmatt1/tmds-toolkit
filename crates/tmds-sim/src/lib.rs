//! TrackMania DS driving, as the game computes it: the same start and the same buttons give the same drive. No drawing, no sound, no I/O,
//! no floating point.
//!
//! **Bit for bit, as far as tested.** `tmds-sim` was compared with the game without any tolerance, in two ways, and no difference was found:
//! with the game's own code, rebuilt for the PC from a decompilation, on all 90 races, the 33 other built-in tracks, every block of the editor
//! and 550 made-up layouts; with the original game in an emulator: 206 recorded runs, all 90 races, all 15 platform tracks and 7 puzzles as they
//! are given to the finish, one puzzle with the missing blocks placed, and 19 tracks that are not in the game (one built in its editor, 18 made up), 681,387 steps, with loops, half loops, a speed trap,
//! several laps, crashes and respawns. No real Nintendo DS was compared. Where the game would write outside its own memory (a sixth nearby piece), the simulation stops.
//!
//! - [`World`]: what does not change in a race, the track ([`TrackMap`]) and the car ([`CarModel`]). Any number of cars on any
//!   number of threads can share it.
//! - [`State`]: everything that does. Copy it to save it, assign it to restore it.
//! - [`step`]: one update of 1/59.83 of a second, from the [`Buttons`] held in it.
//! - [`step_batch`]: one update of many cars, on all cores with the feature `parallel`.
//! - [`Drive`]: a whole drive with its buttons, to change, go back in, and write as a ghost ([`ghost`]). [`Driver`]: driving one live.
//! - [`pack`]: thousands of drives on one track in one file, buttons only.
//! - [`trial`]: a car that tries one block by itself.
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

mod batch;
mod buttons;
mod car;
mod carry;
mod drive;
pub mod driver;
mod from_here;
pub mod ghost;
mod map;
pub mod math;
mod near;
pub mod pack;
mod physics;
mod race;
mod rays;
pub mod record;
mod state;
pub mod trace;
pub mod trial;
mod words;

use std::sync::Arc;

pub use batch::{CARS_A_THREAD, Worlds, step_batch};
pub use buttons::Buttons;
pub use car::{CarChanges, CarModel, NETWORK_BOUNCE, model_height};
pub use drive::{Attempt, Drive, DriveError, MAX_UPDATES, Mark, Progress, SAVE_EVERY};
pub use driver::{Driver, Status, Turn};
pub use from_here::Place;
pub use map::{
    Body, GRID, MAX_TRIANGLES, MAX_TRIGGERS, Mesh, NO_PIECE, Piece, PieceParts, TrackId, TrackMap,
    TrackParts, Triangle, Trigger,
};
pub use math::Frame;
pub use near::{MAX_SHAPES, NearPieces, Shape, cell_ahead};
pub use physics::{StepValues, step_car};
pub use race::{Events, PutBack, RunStart, step, step_frames};
pub use rays::{FirstHits, Hit, MAX_RAYS, Ray, RayKind, Target, cast_rays};
pub use state::{AirTurn, CarState, RaceState, State, TriggerState, Wheel};
pub use trace::{Detail, Stage, Trace};
pub use words::{BadState, CAR_WORDS, RACE_WORDS, SIM_VERSION};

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
    /// The drive is as long as one can be: [`MAX_UPDATES`]. Only [`Drive::live`] says so.
    Longest,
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
            Stop::Longest => f.write_str("the drive is as long as one can be"),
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
    /// Only of [`World::from_here`].
    pub from: Option<Place>,
}

impl Rules {
    /// Those by which the game has a track driven.
    pub fn of(track: &Track) -> Self {
        match track.source.kind {
            TrackKind::Puzzle => Self::Puzzle,
            _ => Self::Race,
        }
    }
}

impl World {
    /// With the rules of a race. Whoever has a track asks [`Rules::of`] as well: a puzzle has its own.
    pub fn new(track: Arc<TrackMap>, car: Arc<CarModel>) -> Self {
        Self {
            track,
            car,
            rules: Rules::Race,
            from: None,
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
        .with_rules(Rules::of(track)))
    }
}
