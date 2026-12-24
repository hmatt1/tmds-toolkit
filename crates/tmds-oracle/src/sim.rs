//! M10 reference: the game's own race update, host-built from the decompilation (see `docs/oracle.md`, "M10").
//!
//! [`SimGame`] is a session (it holds the one lock around game code while it lives): a track is given with [`SimGame::track`],
//! which begins its race as the game does; [`SimGame::update`] runs `RaceModeRace::update`, and in it `updateRace`. The state can
//! be read and set in parts, as rows of raw numbers in the glue's order: the car, the near pieces, the race. The car's step can
//! also be run alone, whole or stage by stage, and so can the near pieces and the rays.
//!
//! Without the decompilation at build time [`SimGame::open`] returns [`OracleError::NotBuilt`].

use crate::cars::{CarFiles, Rows};
use crate::error::OracleError;

/// A piece as the track's loader placed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamePiece {
    pub id: u8,
    pub cell: [i32; 3],
    /// Without the model's offset.
    pub position: [i32; 3],
    pub rotation: u8,
    pub raised: bool,
    pub checkpoint_number: Option<u8>,
    pub matrix: Rows,
    pub collision_name: String,
    /// The catalog's ground offset, raised offset and direction.
    pub offsets_and_direction: [[i32; 3]; 3],
    /// Id, matrix and collision name of each pillar.
    pub pillars: Vec<(u8, Rows, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTrigger {
    pub checkpoint: bool,
    pub piece: usize,
    pub matrix: Rows,
}

/// Which of the game's race states runs the update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GameRules {
    /// `RaceModeRace`.
    Race,
    /// `QuickRace`.
    Quick,
    /// `PlatformRace`: platform tracks, and your own ones made as such.
    Platform,
    /// `PuzzleTestDrive`.
    Puzzle,
    /// `EditorTestDrive` from the track's start.
    TestDrive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRaceTrack {
    pub rules: GameRules,
    /// Somebody has built it: then a race has no ghost menu before it.
    pub is_own: bool,
    /// 0 Stadium, 1 Desert, 2 Rally.
    pub environment: usize,
    pub laps: u8,
    pub checkpoint_count: u8,
    /// Of the car's `lod1` model.
    pub model_height: i32,
    pub pieces: Vec<GamePiece>,
    /// `[y][x][z]`, 0xFF empty.
    pub grid: Vec<u8>,
    /// Finish lines, then checkpoints.
    pub triggers: Vec<GameTrigger>,
    /// Only of a [`GameRules::TestDrive`]: it begins in this cell, with this rotation, and counts nothing.
    pub from: Option<([u8; 3], u8)>,
}

/// How a call of the game's code ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameEnd {
    Done,
    /// The game would have written a sixth near piece outside its object. The session's race is over.
    SixthPiece,
}

/// The near pieces: slots 0..4 and `current` (-1: none), and the shapes after the ground plane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameNear {
    pub slots: [i32; 6],
    /// Piece, pillar (-1: the piece itself), and the matrix the shape's mesh is asked through: the inverse of the place the mesh
    /// has now.
    pub shapes: Vec<(i32, i32, Rows)>,
}

/// The recording under way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRecording {
    pub bytes: Vec<u8>,
    pub finish_time: i32,
    pub checkpoint_times: Vec<u32>,
}

/// A car as rows of numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameCar {
    /// What a step reads (`carFields` in `cpp/sim_race.cpp`).
    pub words: Vec<i32>,
    /// What it works out besides (`carExtras`).
    pub extras: Vec<i32>,
}

#[cfg(not(tmds_oracle_game))]
pub use stub::SimGame;

#[cfg(tmds_oracle_game)]
pub use session::SimGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;
    use std::marker::PhantomData;

    /// Not built: [`SimGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct SimGame<'a> {
        never: Infallible,
        _cars: PhantomData<&'a CarFiles>,
    }

    macro_rules! unreachable_methods {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            impl SimGame<'_> {
                $(pub fn $name(&mut self $(, _: $arg)*) -> Result<$ret, OracleError> {
                    match self.never {}
                })*
            }
        };
    }

    impl<'a> SimGame<'a> {
        pub fn open(_: &'a CarFiles, _: Vec<(String, Vec<u8>)>) -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
    }

    unreachable_methods! {
        track(&GameRaceTrack, u32) -> GameEnd;
        update(u16, i32) -> GameEnd;
        car() -> GameCar;
        at_stop() -> (GameCar, [i32; 12]);
        set_car(&[i32]) -> ();
        car_step(u16) -> ();
        car_stage(usize, u16) -> ();
        race() -> Vec<i32>;
        set_race(&[i32]) -> ();
        horns() -> i32;
        shown() -> ([i32; 6], [u16; 2]);
        set_shown(&[i32; 6], u16) -> ();
        near() -> GameNear;
        set_near(&[i32; 6], &[[i32; 4]]) -> ();
        near_update(&[i32; 3], &[i32; 3]) -> GameEnd;
        cast(&[[i32; 7]]) -> Vec<[i32; 9]>;
        arithmetic(&[i32; 3], &[i32; 3], i32, i32, &Rows) -> [i32; 38];
        recording() -> GameRecording;
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::cars::CarGame;
    use crate::ffi_sim::{self as ffi, Failure};

    /// A session with the game's race. Dropping it frees everything the game made.
    pub struct SimGame<'a> {
        /// The files the game reads the collision meshes from; they stay in place until [`ffi::end`].
        _files: Vec<(String, Vec<u8>)>,
        /// The car reference's session, whose vehicles this one uses. It holds the lock, so it goes last.
        _cars: CarGame<'a>,
    }

    impl Drop for SimGame<'_> {
        fn drop(&mut self) {
            // Before the files and the lock.
            ffi::end();
        }
    }

    fn fault(f: Failure) -> OracleError {
        OracleError::SimFault(match f {
            Failure::Fault(why) => why,
            Failure::SixthPiece => "a sixth near piece".into(),
        })
    }

    fn ended(r: Result<(), Failure>) -> Result<GameEnd, OracleError> {
        match r {
            Ok(()) => Ok(GameEnd::Done),
            Err(Failure::SixthPiece) => Ok(GameEnd::SixthPiece),
            Err(f) => Err(fault(f)),
        }
    }

    fn flat(m: &Rows) -> [i32; 12] {
        std::array::from_fn(|i| m[i / 3][i % 3])
    }

    impl<'a> SimGame<'a> {
        /// `meshes`: every `.hzc` file a track may use, by its path. The game's own reader does not check indices, so the M3
        /// oracle's gate does it here.
        pub fn open(
            cars: &'a CarFiles,
            meshes: Vec<(String, Vec<u8>)>,
        ) -> Result<Self, OracleError> {
            let mut game = CarGame::open(cars)?;
            game.load([true; 3], 0)?;
            ffi::end();
            let given = meshes.iter().try_for_each(|(path, bytes)| {
                crate::m3::hzc::check_layout(bytes, &|_| Ok(()))
                    .map_err(|why| OracleError::SimRejected(format!("{path}: {why}")))?;
                ffi::file(path, bytes).map_err(fault)
            });
            if let Err(e) = given {
                // The glue holds pointers to files that are gone in a moment.
                ffi::end();
                return Err(e);
            }
            Ok(Self {
                _files: meshes,
                _cars: game,
            })
        }

        /// A track, and its race begun as the game does: the loading state, `menu_updates` updates behind the ghost menu, the
        /// menu's end. Platform, puzzle and test drives have no such menu.
        pub fn track(
            &mut self,
            t: &GameRaceTrack,
            menu_updates: u32,
        ) -> Result<GameEnd, OracleError> {
            let rejected = |why: &str| Err(OracleError::SimRejected(why.into()));
            let n = t.pieces.len();
            if t.environment > 2 || !(1..=126).contains(&n) {
                return rejected("the track's numbers");
            }
            if t.pieces
                .iter()
                .any(|p| p.rotation > 3 || p.pillars.len() > 4)
            {
                return rejected("a piece's numbers");
            }
            if t.triggers.len() > ffi::MAX_TRIGGERS || t.triggers.iter().any(|x| x.piece >= n) {
                return rejected("the triggers");
            }
            let Ok(grid) = <&[u8; 8000]>::try_from(&t.grid[..]) else {
                return rejected("the grid's size");
            };
            if grid.iter().any(|&c| c != 0xFF && usize::from(c) >= n) {
                return rejected("the grid names a piece that does not exist");
            }
            ffi::begin(
                t.environment as i32,
                t.laps.into(),
                t.checkpoint_count.into(),
                t.model_height,
                t.rules as i32,
                t.is_own,
            )
            .map_err(fault)?;
            for p in &t.pieces {
                let [ground, raised, direction] = p.offsets_and_direction;
                let mut info = [0; 9];
                info[..3].copy_from_slice(&ground);
                info[3..6].copy_from_slice(&raised);
                info[6..].copy_from_slice(&direction);
                let raw = ffi::RawPiece {
                    id: p.id.into(),
                    cell: p.cell,
                    position: p.position,
                    rotation: p.rotation.into(),
                    raised: p.raised,
                    checkpoint_number: p.checkpoint_number.map_or(0xFF, i32::from),
                    matrix: flat(&p.matrix),
                    info,
                };
                ffi::piece(&raw, &p.collision_name).map_err(fault)?;
                for (id, matrix, name) in &p.pillars {
                    ffi::pillar((*id).into(), &flat(matrix), name).map_err(fault)?;
                }
            }
            for x in &t.triggers {
                ffi::trigger(x.checkpoint, x.piece as i32, &flat(&x.matrix)).map_err(fault)?;
            }
            if let Some((cell, rotation)) = t.from {
                if cell.iter().any(|c| *c >= 20) || rotation > 3 {
                    return rejected("the place to begin at");
                }
                // The cursor's place, and 2 u above it (`TrackEditor::toggleTestDrive`).
                let [x, y, z] = cell.map(i32::from);
                let point = [x * 0x20000, y * 0x8000 + 0x2000, z * 0x20000];
                ffi::from(&point, rotation.into()).map_err(fault)?;
            }
            ended(ffi::race(grid, menu_updates.min(100_000) as i32))
        }

        /// One update with these buttons on the pad, as raw as the hardware gives them. `frames`: the pictures it stands for.
        pub fn update(&mut self, buttons: u16, frames: i32) -> Result<GameEnd, OracleError> {
            ended(ffi::update(buttons, frames))
        }

        pub fn car(&mut self) -> Result<GameCar, OracleError> {
            let (words, extras) = ffi::get_car().map_err(fault)?;
            Ok(GameCar { words, extras })
        }

        /// The last update as the emulator's trace tool sees it: the car and the race where `LocalPlayer::update` began. The race:
        /// started, finish time, clock, clock running, buttons now and before, five near slots, `current`.
        pub fn at_stop(&mut self) -> Result<(GameCar, [i32; 12]), OracleError> {
            let (words, extras, race) = ffi::get_stop().map_err(fault)?;
            Ok((GameCar { words, extras }, race))
        }

        /// Sets everything of the car that a step reads. A gear the car does not have is refused.
        pub fn set_car(&mut self, words: &[i32]) -> Result<(), OracleError> {
            ffi::set_car(words).map_err(fault)
        }

        /// `CarPhysics::update` alone.
        pub fn car_step(&mut self, buttons: u16) -> Result<(), OracleError> {
            ffi::car_step(buttons).map_err(fault)
        }

        /// Stage 0..=11 of `CarPhysics::update`.
        pub fn car_stage(&mut self, stage: usize, buttons: u16) -> Result<(), OracleError> {
            ffi::car_stage(stage as i32, buttons).map_err(fault)
        }

        /// The race's words (`raceFields` in `cpp/sim_race.cpp`), then side, inside and armed of each trigger.
        pub fn race(&mut self) -> Result<Vec<i32>, OracleError> {
            ffi::get_race().map_err(fault)
        }

        pub fn set_race(&mut self, words: &[i32]) -> Result<(), OracleError> {
            ffi::set_race(words).map_err(fault)
        }

        /// What the recorder reads of the car: steering, lean, four drawn compressions; and the pad's cleaned buttons, now and
        /// before.
        /// How often the horn was sounded in the last update.
        pub fn horns(&mut self) -> Result<i32, OracleError> {
            ffi::horns().map_err(fault)
        }

        pub fn shown(&mut self) -> Result<([i32; 6], [u16; 2]), OracleError> {
            let (shown, keys) = ffi::get_shown().map_err(fault)?;
            Ok((shown, keys.map(|k| k as u16)))
        }

        pub fn set_shown(&mut self, shown: &[i32; 6], buttons: u16) -> Result<(), OracleError> {
            ffi::set_shown(shown, buttons).map_err(fault)
        }

        pub fn near(&mut self) -> Result<GameNear, OracleError> {
            let (slots, shapes) = ffi::get_near().map_err(fault)?;
            Ok(GameNear {
                slots,
                shapes: shapes
                    .iter()
                    .map(|s| {
                        let rows =
                            std::array::from_fn(|r| std::array::from_fn(|c| s[2 + r * 3 + c]));
                        (s[0], s[1], rows)
                    })
                    .collect(),
            })
        }

        /// Each shape: piece, pillar, and the piece and pillar whose place its mesh has.
        pub fn set_near(
            &mut self,
            slots: &[i32; 6],
            shapes: &[[i32; 4]],
        ) -> Result<(), OracleError> {
            ffi::set_near(slots, shapes).map_err(fault)
        }

        /// `raceTrackUpdate` alone.
        pub fn near_update(
            &mut self,
            position: &[i32; 3],
            velocity: &[i32; 3],
        ) -> Result<GameEnd, OracleError> {
            ended(ffi::near_update(position, velocity))
        }

        /// Up to 12 segments (start, direction, length) cast at once. Per hit: segment, distance, normal, point, surface; the hits
        /// of one segment in the order of its list.
        pub fn cast(&mut self, segments: &[[i32; 7]]) -> Result<Vec<[i32; 9]>, OracleError> {
            ffi::cast(segments).map_err(fault)
        }

        /// `a.x * b.x`, `a.x / b.x`, `k` times the wide inverse of `b.x`, `a . b`, `a x b`, length and unit of `a`, `a` through
        /// `matrix`, the turn by `angle` about the unit of `a` (12), the inverse of `matrix` (12), as the game works them out.
        pub fn arithmetic(
            &mut self,
            a: &[i32; 3],
            b: &[i32; 3],
            k: i32,
            angle: i32,
            matrix: &Rows,
        ) -> Result<[i32; 38], OracleError> {
            if angle == i32::MIN {
                return Err(OracleError::SimRejected(
                    "an angle outside the table".into(),
                ));
            }
            ffi::arithmetic(a, b, k, angle, &flat(matrix)).map_err(fault)
        }

        pub fn recording(&mut self) -> Result<GameRecording, OracleError> {
            let (bytes, finish_time, checkpoint_times) = ffi::recording().map_err(fault)?;
            Ok(GameRecording {
                bytes,
                finish_time,
                checkpoint_times,
            })
        }
    }
}
