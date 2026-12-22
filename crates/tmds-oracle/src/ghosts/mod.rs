//! M6 reference: the game's own recordings, and a race driven by one, host-built from the decompilation (see `docs/oracle.md`,
//! "M6").
//!
//! [`GhostGame`] is a session (it holds the one lock around game code while it lives). The recordings are the car oracle's
//! ([`crate::cars`]), here without a car model:
//!
//! - [`GhostGame::load`]: `CarRecording::loadFile`; [`GhostGame::checkpoint_time`]: `getCheckpointTime`;
//! - [`GhostGame::restart`], [`GhostGame::step`]: `GhostPlayer::reset`, `start` and `update` (`readFrame`, `Player::update`), and
//!   `Speedometer::update`;
//! - with a [`GameTrack`], each step also runs `triggerListUpdate` with the ghost as the player the race follows, and with it
//!   `RaceState::onCheckpoint`, `onFinishLine`, the HUD's split against the ghost's own table, and the times the local player
//!   records ([`GhostGame::written`]);
//! - [`GhostGame::live_begin`], [`GhostGame::live_start`], [`GhostGame::live_step`]: the same race with the local player at the
//!   wheel, recorded as the game records it, returns to a checkpoint included (`LocalPlayer::reset`);
//! - [`GhostGame::split`]: `raceHudShowSplitGhost` alone;
//! - [`GhostGame::write_begin`], [`GhostGame::write`]: `CarRecording::writeFrame`.
//!
//! The game reads a record without looking whether it is whole. [`GhostGame::load`] therefore counts the records that end before both
//! the declared size and the file's end, a caller can lower that number ([`GhostGame::withhold_after`]), and no other record
//! reaches game code. What the gate refuses is [`OracleError::GhostsRejected`]. Without the decompilation at build time
//! [`GhostGame::open`] returns [`OracleError::NotBuilt`].

use crate::cars::{RecordedPose, Rows};
use crate::error::OracleError;
use crate::tracks::{GamePiece, GameTrigger};

/// The largest buffer [`GhostGame::write_begin`] takes (the game's own is 0x1E000 bytes).
pub const MAX_WRITE_BUFFER: u32 = 1 << 20;

fn rejected(why: impl Into<String>) -> OracleError {
    OracleError::GhostsRejected(why.into())
}

/// A file as `loadFile` read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameFile {
    pub finish_time: u32,
    pub data_size: u32,
    pub lap_count: u32,
    pub checkpoint_count: u32,
    pub checkpoint_times: Vec<u32>,
    /// The frame data, as far as the file held it.
    pub data: Vec<u8>,
    /// Where each whole record ends in it, by the gate's count.
    pub ends: Vec<usize>,
}

/// What the race needs of a track, from the track oracle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTrack {
    /// 0 Stadium, 1 Desert, 2 Rally.
    pub environment: i32,
    pub laps: i32,
    /// `RaceTrack::checkpointCount`, with the start of a multilap track.
    pub checkpoints: i32,
    /// Id and checkpoint number of each piece.
    pub pieces: Vec<[i32; 2]>,
    pub start_piece: i32,
    pub triggers: Vec<GameTrigger>,
}

impl GameTrack {
    pub fn pieces_of(pieces: &[GamePiece]) -> Vec<[i32; 2]> {
        pieces.iter().map(|p| [p.id, p.checkpoint_number]).collect()
    }

    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn check(&self) -> Result<(), OracleError> {
        let n = self.pieces.len() as i32;
        let is_piece = |i: i32| (0..n).contains(&i);
        let ok = (0..=2).contains(&self.environment)
            && (1..=255).contains(&self.laps)
            && (0..=127).contains(&self.checkpoints)
            && self.pieces.len() <= 127
            && is_piece(self.start_piece)
            // The game's list holds 127; its search for a free entry would run off a full one.
            && self.triggers.len() <= 64
            && self
                .triggers
                .iter()
                .all(|t| t.checkpoint == t.piece.is_some_and(is_piece));
        if ok {
            Ok(())
        } else {
            Err(rejected(format!(
                "a track of environment {}, {} laps, {} checkpoints, {n} pieces, start {}, {} triggers",
                self.environment,
                self.laps,
                self.checkpoints,
                self.start_piece,
                self.triggers.len()
            )))
        }
    }
}

/// The split the HUD shows: the cells of `SplitTimeDisplay`'s nine sprites (sign, digits, separators), as set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameSplit {
    /// The checkpoint's number; `None` at the finish.
    pub checkpoint: Option<i32>,
    /// `RaceState::lapsLeft` when it was shown.
    pub laps_left: i32,
    /// The race clock, fx32 raw seconds.
    pub clock: i32,
    pub time: [i32; 9],
    pub difference: [i32; 9],
    /// Whether the time and the difference are shown, and for how many frames.
    pub shown: (bool, bool, i32),
}

/// The game after one update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameStep {
    pub pose: RecordedPose,
    /// `packedMatrix`: the rows and position the differences are added to.
    pub packed: Rows,
    /// Where the next record starts.
    pub position: usize,
    /// `Player::velocity` and `speed`, fx32 raw u/s.
    pub velocity: [i32; 3],
    pub speed: i32,
    /// The speedometer's hundreds, tens and units; `None`: hidden.
    pub speedometer: [Option<i32>; 3],
    /// The race clock while the triggers were tested.
    pub clock: i32,
    /// The points passed in this update, in order.
    pub passed: Vec<GameSplit>,
    pub checkpoints_passed: i32,
    pub laps_left: i32,
    pub finished: bool,
}

/// A return to a checkpoint in a live race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameReturn {
    /// Where the player is put: the start matrix `trackSceneSetStartPoint` makes of the respawn point.
    pub to: Rows,
    pub error: ReturnError,
}

/// Deliberate errors, for tests of the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnError {
    /// As the game does it.
    None,
    /// The car is put there, but `LocalPlayer::reset` does not run.
    NoReset,
    /// `triggerListUpdate` also runs right after the reset, before the car's step.
    TestedTwice,
}

/// The live race after one update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLive {
    /// `Player::velocity`, fx32 raw u/s: from where the player was, or was put, to where the physics left the car.
    pub velocity: [i32; 3],
    /// The race clock while the triggers were tested.
    pub clock: i32,
    /// The points passed in this update, in order.
    pub passed: Vec<GameSplit>,
    /// `RaceState::skipFinishLine`: the first crossing of the line, which counts nothing, is still to come.
    pub skip_finish_line: bool,
    pub finished: bool,
}

/// `writeFrame`'s own state after a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWriter {
    pub packed: Rows,
    /// As stored: the car's value >> 6, and >> 3 clamped.
    pub steering: i32,
    pub body_roll: i32,
    pub compressions: u32,
    /// Bytes written so far.
    pub position: usize,
}

#[cfg(tmds_oracle_game)]
pub use session::GhostGame;
#[cfg(not(tmds_oracle_game))]
pub use stub::GhostGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;

    /// Not built: [`GhostGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct GhostGame {
        never: Infallible,
    }

    macro_rules! unreachable_methods {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            impl GhostGame {
                $(pub fn $name(&mut self $(, _: $arg)*) -> Result<$ret, OracleError> {
                    match self.never {}
                })*
            }
        };
    }

    impl GhostGame {
        pub fn open() -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
    }

    unreachable_methods! {
        load(&[u8]) -> Option<GameFile>;
        withhold_after(usize) -> usize;
        checkpoint_time(u32, u32) -> u32;
        track(&GameTrack) -> ();
        restart(Rows) -> ();
        step() -> GameStep;
        live_begin(Rows, u32) -> ();
        live_start() -> ();
        live_step(Rows, Option<GameReturn>) -> GameLive;
        split(Option<u8>, i32, i32, i32) -> GameSplit;
        write_begin(bool, u32, u32, u32) -> ();
        write(Rows, i32, i32, [i32; 4]) -> GameWriter;
        set_checkpoint_time(u32, u32, u32) -> ();
        written() -> (Vec<u8>, Vec<u32>);
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::cars::{gate, recorded_pose};
    use crate::ffi;
    use std::sync::MutexGuard;

    /// A session with the game's recordings. Holds the lock; dropping it frees everything the game made.
    pub struct GhostGame {
        /// Whole records of the loaded file that may be played.
        records: Option<usize>,
        /// Records left since the last restart.
        left: Option<usize>,
        writing: bool,
        _guard: MutexGuard<'static, ()>,
    }

    fn fault(why: String) -> OracleError {
        OracleError::GhostsFault(why)
    }

    fn flat(m: &Rows) -> [i32; 12] {
        std::array::from_fn(|i| m[i / 3][i % 3])
    }

    fn rows(m: &[i32]) -> Rows {
        std::array::from_fn(|r| std::array::from_fn(|c| m[r * 3 + c]))
    }

    fn split(s: &ffi::GhostsRawSplit) -> GameSplit {
        GameSplit {
            checkpoint: (s.number != 255).then_some(s.number),
            laps_left: s.laps_left,
            clock: s.clock,
            time: s.time_cells,
            difference: s.difference_cells,
            shown: (s.time_shown != 0, s.difference_shown != 0, s.frames),
        }
    }

    impl GhostGame {
        /// Takes the lock.
        pub fn open() -> Result<Self, OracleError> {
            let guard = crate::lock::game();
            ffi::cars_end();
            ffi::ghosts_end();
            Ok(Self {
                records: None,
                left: None,
                writing: false,
                _guard: guard,
            })
        }

        /// `CarRecording::loadFile`. `None`: the game read nothing (another version than 4). Ends everything before it.
        pub fn load(&mut self, file: &[u8]) -> Result<Option<GameFile>, OracleError> {
            crate::tracks::gate::ghost(file).map_err(rejected)?;
            let version = file.get(..4).ok_or_else(|| rejected("no version"))?;
            let ends = if version == 4u32.to_le_bytes() {
                gate::ghost_records(file).map_err(rejected)?
            } else {
                Vec::new()
            };
            self.records = None;
            self.left = None;
            self.writing = false;
            if !ffi::ghosts_load(file).map_err(fault)? {
                return Ok(None);
            }
            self.records = Some(ends.len());
            let f = ffi::ghosts_header().map_err(fault)?;
            Ok(Some(GameFile {
                finish_time: f.words[0],
                data_size: f.words[1],
                lap_count: f.words[2],
                checkpoint_count: f.words[3],
                checkpoint_times: f.times,
                data: f.data,
                ends,
            }))
        }

        fn loaded(&self) -> Result<usize, OracleError> {
            self.records.ok_or_else(|| rejected("no ghost is loaded"))
        }

        /// Lets only the first `records` records reach the game: how many whole ones that withholds.
        pub fn withhold_after(&mut self, records: usize) -> Result<usize, OracleError> {
            let all = self.loaded()?;
            let withheld = all
                .checked_sub(records)
                .ok_or_else(|| rejected(format!("{records} of {all} whole records")))?;
            self.records = Some(records);
            self.left = None;
            Ok(withheld)
        }

        /// `getCheckpointTime`.
        pub fn checkpoint_time(&mut self, checkpoint: u32, lap: u32) -> Result<u32, OracleError> {
            self.loaded()?;
            ffi::ghosts_time(checkpoint, lap).map_err(fault)
        }

        /// The track of the race that [`Self::restart`] starts.
        pub fn track(&mut self, t: &GameTrack) -> Result<(), OracleError> {
            self.loaded()?;
            t.check()?;
            self.left = None;
            let triggers: Vec<[i32; 14]> = t
                .triggers
                .iter()
                .map(|t| {
                    let mut v = [0; 14];
                    v[0] = i32::from(t.checkpoint);
                    v[1] = t.piece.unwrap_or(-1);
                    v[2..].copy_from_slice(&flat(&t.matrix));
                    v
                })
                .collect();
            ffi::ghosts_track(
                t.environment,
                t.laps,
                t.checkpoints,
                &t.pieces,
                t.start_piece,
                &triggers,
            )
            .map_err(fault)
        }

        /// The race from the start, the car on this start matrix, the clock at 0.
        pub fn restart(&mut self, start: Rows) -> Result<(), OracleError> {
            let records = self.loaded()?;
            self.left = None;
            ffi::ghosts_restart(flat(&start)).map_err(fault)?;
            self.left = Some(records);
            Ok(())
        }

        fn passed(s: &ffi::GhostsRawStep) -> Result<Vec<GameSplit>, OracleError> {
            (0..s.events)
                .map(|i| ffi::ghosts_event(i).map(|e| split(&e)).map_err(fault))
                .collect()
        }

        /// One update with the next record.
        pub fn step(&mut self) -> Result<GameStep, OracleError> {
            let left = self.left.ok_or_else(|| rejected("not started"))?;
            self.left = Some(
                left.checked_sub(1)
                    .ok_or_else(|| rejected("no whole record left"))?,
            );
            let s = ffi::ghosts_step().map_err(fault)?;
            if s.recorded[17] != 0 {
                return Err(fault("the recording ended early".into()));
            }
            Ok(GameStep {
                pose: recorded_pose(&s.recorded),
                packed: rows(&s.packed),
                position: s.recorded[16] as u32 as usize,
                velocity: s.velocity,
                speed: s.speed,
                speedometer: std::array::from_fn(|i| {
                    (s.digit_visible[i] != 0).then_some(s.digit_cells[i])
                }),
                clock: s.clock,
                passed: Self::passed(&s)?,
                checkpoints_passed: s.checkpoints_passed,
                laps_left: s.laps_left,
                finished: s.finished != 0,
            })
        }

        /// The local player's race on the track, before the countdown: the car on the start matrix, a new recording into a buffer of
        /// `size` bytes. The loaded ghost is the HUD's target.
        pub fn live_begin(&mut self, start: Rows, size: u32) -> Result<(), OracleError> {
            self.loaded()?;
            if !(1..=MAX_WRITE_BUFFER).contains(&size) {
                return Err(rejected(format!("a buffer of {size} bytes")));
            }
            self.left = None;
            ffi::ghosts_live_begin(flat(&start), size).map_err(fault)
        }

        /// The countdown is over: the next update is recorded, and the clock runs.
        pub fn live_start(&mut self) -> Result<(), OracleError> {
            ffi::ghosts_live_start().map_err(fault)
        }

        /// One update of the race, in which the physics takes the car to `after`; before that the player may return to a checkpoint.
        pub fn live_step(
            &mut self,
            after: Rows,
            back: Option<GameReturn>,
        ) -> Result<GameLive, OracleError> {
            let error = match back.map(|b| b.error) {
                None | Some(ReturnError::None) => 0,
                Some(ReturnError::NoReset) => 1,
                Some(ReturnError::TestedTwice) => 2,
            };
            let to = back.map(|b| flat(&b.to));
            let s = ffi::ghosts_live_step(flat(&after), to, error).map_err(fault)?;
            Ok(GameLive {
                velocity: s.velocity,
                clock: s.clock,
                passed: Self::passed(&s)?,
                skip_finish_line: s.skip_finish_line != 0,
                finished: s.finished != 0,
            })
        }

        /// `raceHudShowSplitGhost` against the loaded ghost: at a checkpoint (`None`: the finish) with `laps_left` of `laps` laps to
        /// go and the clock at `clock`.
        pub fn split(
            &mut self,
            checkpoint: Option<u8>,
            laps: i32,
            laps_left: i32,
            clock: i32,
        ) -> Result<GameSplit, OracleError> {
            self.loaded()?;
            if checkpoint == Some(255) {
                return Err(rejected("checkpoint 255 is the finish to the game"));
            }
            ffi::ghosts_split(checkpoint.map_or(255, i32::from), laps, laps_left, clock)
                .map(|s| split(&s))
                .map_err(fault)
        }

        /// A new recording (`CarRecording::begin` in mode 0, `rewind`, `resume`) into a buffer of `size` bytes, with or without
        /// detail (`recordDetail`).
        pub fn write_begin(
            &mut self,
            detail: bool,
            laps: u32,
            checkpoints: u32,
            size: u32,
        ) -> Result<(), OracleError> {
            if !(1..=MAX_WRITE_BUFFER).contains(&size) || laps > 255 || checkpoints > 255 {
                return Err(rejected(format!(
                    "a buffer of {size} bytes, {laps} laps x {checkpoints} checkpoints"
                )));
            }
            self.writing = false;
            ffi::ghosts_write_begin(detail, laps, checkpoints, size).map_err(fault)?;
            self.writing = true;
            Ok(())
        }

        fn is_writing(&self) -> Result<(), OracleError> {
            if self.writing {
                Ok(())
            } else {
                Err(rejected("nothing is being recorded"))
            }
        }

        /// One frame of a car with this matrix, steering, `bodyRoll` and (drawn) wheel compressions.
        pub fn write(
            &mut self,
            matrix: Rows,
            steering: i32,
            body_roll: i32,
            compression: [i32; 4],
        ) -> Result<GameWriter, OracleError> {
            self.is_writing()?;
            let s = ffi::ghosts_write(flat(&matrix), steering, body_roll, compression)
                .map_err(fault)?;
            Ok(GameWriter {
                packed: rows(&s[..12]),
                steering: s[12],
                body_roll: s[13],
                compressions: s[14] as u32,
                position: s[15] as u32 as usize,
            })
        }

        /// `setCheckpointTime` of the recording under way.
        pub fn set_checkpoint_time(
            &mut self,
            checkpoint: u32,
            lap: u32,
            time: u32,
        ) -> Result<(), OracleError> {
            self.is_writing()?;
            ffi::ghosts_set_time(checkpoint, lap, time).map_err(fault)
        }

        /// The bytes written, and the checkpoint table: of [`Self::write_begin`]'s recording, or the one a race with a track
        /// makes for its times.
        pub fn written(&mut self) -> Result<(Vec<u8>, Vec<u32>), OracleError> {
            ffi::ghosts_written().map_err(fault)
        }
    }

    impl Drop for GhostGame {
        fn drop(&mut self) {
            ffi::ghosts_end();
        }
    }
}

#[cfg(all(test, tmds_oracle_game))]
mod tests {
    use crate::ffi;

    /// The glue's second line behind the safe layer's checks, called directly.
    #[test]
    fn the_glue_refuses_on_its_own() {
        let _g = crate::lock::game();
        ffi::ghosts_end();
        let refuses = |r: Result<(), String>, what: &str| {
            let why = r.expect_err(what);
            assert!(why.contains(what), "{why}");
        };
        let order = "out of order";
        refuses(ffi::ghosts_header().map(drop), order);
        refuses(ffi::ghosts_time(0, 0).map(drop), order);
        refuses(ffi::ghosts_track(0, 1, 1, &[[0, 0]], 0, &[]), order);
        refuses(ffi::ghosts_restart([0; 12]), order);
        refuses(ffi::ghosts_step().map(drop), order);
        refuses(ffi::ghosts_split(0, 1, 1, 0).map(drop), order);
        refuses(ffi::ghosts_live_begin([0; 12], 0x100), order);
        refuses(ffi::ghosts_live_start(), order);
        refuses(ffi::ghosts_live_step([0; 12], None, 0).map(drop), order);
        refuses(ffi::ghosts_event(0).map(drop), order);
        let nothing = "nothing is being recorded";
        refuses(ffi::ghosts_write([0; 12], 0, 0, [0; 4]).map(drop), nothing);
        refuses(ffi::ghosts_written().map(drop), nothing);
        refuses(ffi::ghosts_set_time(0, 0, 0), nothing);
        refuses(ffi::ghosts_write_begin(true, 1, 1, 0), "no buffer");

        // Version 4, four bytes declared, no table; one whole record of five bytes, so not whole within the size.
        let file: Vec<u8> = [4u32, 0, 4, 0, 0]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .chain([8, 1, 0, 1, 0])
            .collect();
        assert_eq!(ffi::ghosts_load(&file), Ok(true));
        refuses(
            ffi::ghosts_track(0, 1, 1, &[[0, 0]], 1, &[]),
            "no such track",
        );
        let mut trigger = [0; 14];
        (trigger[0], trigger[1]) = (1, 1);
        refuses(
            ffi::ghosts_track(0, 1, 1, &[[0, 0]], 0, &[trigger]),
            "no such piece",
        );
        refuses(ffi::ghosts_step().map(drop), order);
        ffi::ghosts_restart([0; 12]).expect("a start");
        refuses(ffi::ghosts_step().map(drop), "not whole");
        ffi::ghosts_end();
    }
}
