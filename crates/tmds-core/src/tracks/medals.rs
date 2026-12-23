//! Times and medals (`docs/formats/tracks.md` §2.5): races from `AuthorTime` and the medal ghosts' finish times,
//! platform tracks from `PlatformProgression` (retries), puzzles from `PuzzleProgression` (times), custom tracks
//! by the +2/+5/+10 s rule; and the HUD's time format.

use std::fmt;

use super::TrackError;
use super::source::Difficulty;
use super::table::{MAX_ROWS, row_fields, short_key};
use crate::bytes::u32_at;
use crate::lua::{Evaluated, Value};
use crate::pieces::lua_read::Fields;

/// VFS paths of the progression chunks.
pub const PLATFORM_PROGRESSION_PATH: &str = "Scripts/config/PlatformProgression.luac";
pub const PUZZLE_PROGRESSION_PATH: &str = "Scripts/config/PuzzleProgression.luac";
/// Rows per progression table (5 difficulties × 3).
pub const PROGRESSION_ROWS: usize = 15;
/// The only ghost version the game loads.
pub const GHOST_VERSION: u32 = 4;
/// The HUD's clamp (`HudTimer::updateDigits`; fx32 raw, seconds).
pub const HUD_MAX_TIME: i32 = 0x176_FFD7;

/// A time as the HUD shows it (`HudTimer::updateDigits`, §2.5): minutes, seconds, hundredths of the raw fx32
/// seconds clamped to `0..=0x176FFD7`. Displays as `m:ss.hh` (the census form; the HUD itself shows two
/// minute digits, the tens clamped to 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudTime {
    /// Whole minutes, 0..=99.
    pub minutes: i32,
    /// Whole seconds, 0..=59.
    pub seconds: i32,
    /// Hundredths of a second, 0..=99.
    pub hundredths: i32,
}

impl HudTime {
    /// From fx32 raw seconds.
    pub fn from_raw(raw: i32) -> Self {
        let t = raw.clamp(0, HUD_MAX_TIME);
        let whole = t >> 12;
        let frac = t - (whole << 12);
        let minutes = whole / 60;
        Self {
            minutes,
            seconds: whole - minutes * 60,
            hundredths: super::fx::mul(frac, 100 << 12) >> 12,
        }
    }

    /// The HUD's eight cells: two minute digits (tens clamped to 9), two seconds, two hundredths.
    pub fn digits(&self) -> [u8; 6] {
        let d = |v: i32| (v.clamp(0, 9)) as u8;
        [
            d((self.minutes / 10).min(9)),
            d(self.minutes % 10),
            d(self.seconds / 10),
            d(self.seconds % 10),
            d(self.hundredths / 10),
            d(self.hundredths % 10),
        ]
    }
}

impl fmt::Display for HudTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{:02}.{:02}",
            self.minutes, self.seconds, self.hundredths
        )
    }
}

/// `TrackInfo::setAuthorTime` (custom tracks and editor test drives): gold = t + 2 s, silver = gold + 3 s,
/// bronze = silver + 5 s with s32 wrap-around; all 0 when t is 0. fx32 raw seconds in and out; returns (gold,
/// silver, bronze).
pub fn custom_medal_times(author: i32) -> [i32; 3] {
    if author == 0 {
        return [0; 3];
    }
    let gold = author.wrapping_add(0x2000);
    let silver = gold.wrapping_add(0x3000);
    [gold, silver, silver.wrapping_add(0x5000)]
}

/// The two ghost header words the track view reads (`CarRecording::loadFile`): `finishTime` when the first word
/// is version 4, else `None` (the game loads nothing). A file shorter than the words is `None` too. fx32 raw seconds; the game keeps the word
/// as an s32, so a value above `i32::MAX` is negative there.
pub fn ghost_finish_time(bytes: &[u8]) -> Option<u32> {
    (u32_at(bytes, 0)? == GHOST_VERSION).then(|| u32_at(bytes, 4))?
}

/// Medal targets by mode (§2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medals {
    /// Built-in races, all fx32 raw seconds: author from `AuthorTime`, gold/silver/bronze the `finishTime` of
    /// ghosts 2, 1, 0 (`None` when the ghost is missing or not version 4). The grade is strict: < author, < gold,
    /// < silver, < bronze.
    ///
    /// Custom races: all four as stored in the track; `None` is a stored 0, "no goal".
    Race {
        author: i32,
        gold: Option<u32>,
        silver: Option<u32>,
        bronze: Option<u32>,
    },
    /// Platform: retry counts from `PlatformProgression` `[6..8]` (0..=255, always `Some`). Custom platform tracks: as
    /// stored (0..=254); `None` is a stored 255, "no goal".
    Platform {
        gold_retries: Option<i32>,
        silver_retries: Option<i32>,
        bronze_retries: Option<i32>,
    },
    /// Puzzle: fx32 raw seconds from `PuzzleProgression` `[6..8]`.
    Puzzle { gold: i32, silver: i32, bronze: i32 },
    /// No medals (prebuilds, a progression row missing, or a custom track without goals).
    None,
}

/// A `PlatformProgression` row (`loadPlatformProgression`). The game keeps the medal and retry counts as `u8`
/// (`PlatformProgressionEntry::medals`) and the coppers as `s16`: larger numbers lose their high bits, as here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformRow {
    /// `difficultyIndex([1])`: the first four characters matched, 7 for none.
    pub difficulty: u8,
    /// `[2] >> 12` − 1: the slot it is stored at.
    pub index: usize,
    /// `(u8)([3..5] >> 12)`: gold/silver/bronze medal counts required to unlock.
    pub required_medals: [i32; 3],
    /// `(u8)([6..8] >> 12)`: gold/silver/bronze retry targets (counts).
    pub retries: [i32; 3],
    /// `(s16)([9] >> 12)`: the reward in coppers.
    pub coppers: i32,
}

/// A `PuzzleProgression` row (`loadPuzzleProgression`; medal counts `u8` and coppers `s16`, as in [`PlatformRow`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PuzzleRow {
    /// As [`PlatformRow::difficulty`].
    pub difficulty: u8,
    /// As [`PlatformRow::index`].
    pub index: usize,
    /// `(u8)([3..5] >> 12)`: gold/silver/bronze medal counts required to unlock.
    pub required_medals: [i32; 3],
    /// `[6..8]`: gold/silver/bronze time targets (fx32 raw, seconds).
    pub times: [i32; 3],
    /// `(s16)([9] >> 12)`: the reward in coppers.
    pub coppers: i32,
}

/// Both progression tables, rows at their index (`self->platforms[index]`, ...): a later row with the same
/// index replaces an earlier one, as in the game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Progression {
    pub platforms: [Option<PlatformRow>; PROGRESSION_ROWS],
    pub puzzles: [Option<PuzzleRow>; PROGRESSION_ROWS],
}

/// `difficultyIndex`: the first difficulty whose first four characters match, 7 if none.
fn difficulty_index(s: &[u8]) -> u8 {
    const NAMES: [&str; 7] = [
        "practice", "easy", "medium", "hard", "extreme", "bonus", "custom",
    ];
    for (i, n) in NAMES.iter().enumerate() {
        // strncmp(name, n, 4): equal over the first 4 bytes or up to a common end.
        let a = &s[..s.len().min(4)];
        let b = &n.as_bytes()[..n.len().min(4)];
        if a == b {
            return i as u8;
        }
    }
    7
}

fn read_rows<T>(
    ev: &Evaluated,
    path: &str,
    global: &str,
    mut row: impl FnMut(&Fields, &dyn Fn(usize) -> Result<i32, TrackError>, u8) -> Result<T, TrackError>,
    index_of: impl Fn(&T) -> usize,
    out: &mut [Option<T>; PROGRESSION_ROWS],
) -> Result<(), TrackError> {
    let schema = |at: String, reason: String| TrackError::Schema {
        path: path.into(),
        at,
        reason,
    };
    let Some(Value::Table(t)) = ev.global(global.as_bytes()) else {
        return Err(schema(global.into(), "is missing or not a table".into()));
    };
    for (n, (k, v)) in ev.entries(t).enumerate() {
        if n >= MAX_ROWS {
            return Err(TrackError::Limit {
                path: path.into(),
                what: "progression rows",
                limit: MAX_ROWS,
            });
        }
        let at = format!("{global}[{}]", short_key(ev, k));
        let Value::Table(r) = v else {
            return Err(schema(
                at,
                format!("row is a {}, expected a table", v.type_name()),
            ));
        };
        let f = row_fields(ev, r).map_err(|e| schema(at.clone(), e))?;
        let d = f
            .string(ev, 1)
            .map_err(|e| schema(at.clone(), format!("difficulty: {e}")))?;
        let num = |i: usize| f.number_or_zero(i).map_err(|e| schema(at.clone(), e));
        let value = row(&f, &num, difficulty_index(d))?;
        let i = index_of(&value);
        let slot = out.get_mut(i).ok_or_else(|| {
            schema(
                at.clone(),
                format!("index {} is outside 1..15", i.wrapping_add(1)),
            )
        })?;
        *slot = Some(value);
    }
    Ok(())
}

/// `(u8)(n >> 12)`, as the game stores medal and retry counts.
fn count(raw: i32) -> i32 {
    i32::from((raw >> 12) as u8)
}

/// `(s16)(n >> 12)`, as the game stores coppers.
fn coppers(raw: i32) -> i32 {
    i32::from((raw >> 12) as i16)
}

fn index(raw: i32) -> usize {
    // `[2] >> 12` then `index--` in a u8: outside 1..15 the game writes past the table (or, from 257 on, wraps
    // around into it); both are rejected.
    usize::try_from((raw >> 12).wrapping_sub(1)).unwrap_or(usize::MAX)
}

impl Progression {
    /// Reads both tables from evaluated `config/PlatformProgression` and `config/PuzzleProgression`.
    pub fn read(platform: &Evaluated, puzzle: &Evaluated) -> Result<Self, TrackError> {
        let mut out = Progression::default();
        read_rows(
            platform,
            PLATFORM_PROGRESSION_PATH,
            "PlatformProgression",
            |_, num, difficulty| {
                Ok(PlatformRow {
                    difficulty,
                    index: index(num(2)?),
                    required_medals: [count(num(3)?), count(num(4)?), count(num(5)?)],
                    retries: [count(num(6)?), count(num(7)?), count(num(8)?)],
                    coppers: coppers(num(9)?),
                })
            },
            |r| r.index,
            &mut out.platforms,
        )?;
        read_rows(
            puzzle,
            PUZZLE_PROGRESSION_PATH,
            "PuzzleProgression",
            |_, num, difficulty| {
                Ok(PuzzleRow {
                    difficulty,
                    index: index(num(2)?),
                    required_medals: [count(num(3)?), count(num(4)?), count(num(5)?)],
                    times: [num(6)?, num(7)?, num(8)?],
                    coppers: coppers(num(9)?),
                })
            },
            |r| r.index,
            &mut out.puzzles,
        )?;
        Ok(out)
    }

    /// `getPlatformMedalTargets` for track n of a difficulty: the row at `n + difficulty × 3`.
    pub fn platform(&self, d: Difficulty, n: u8) -> Option<&PlatformRow> {
        let i = usize::from(n) + usize::from(d.index()) * 3;
        self.platforms.get(i)?.as_ref()
    }

    /// `getPuzzleMedalTargets`.
    pub fn puzzle(&self, d: Difficulty, n: u8) -> Option<&PuzzleRow> {
        let i = usize::from(n) + usize::from(d.index()) * 3;
        self.puzzles.get(i)?.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_format() {
        // 1:05.25 and 12:34.99 (0.9999 s truncates to 99 hundredths).
        assert_eq!(HudTime::from_raw((65 << 12) + 0x400).to_string(), "1:05.25");
        assert_eq!(
            HudTime::from_raw((754 << 12) + 0xFFF).to_string(),
            "12:34.99"
        );
        assert_eq!(
            HudTime::from_raw((754 << 12) + 0xFFF).digits(),
            [1, 2, 3, 4, 9, 9]
        );
        assert_eq!(HudTime::from_raw(-5).to_string(), "0:00.00");
        assert_eq!(
            HudTime::from_raw(i32::MAX).minutes,
            (HUD_MAX_TIME >> 12) / 60
        );
    }

    #[test]
    fn custom_rule() {
        assert_eq!(custom_medal_times(0), [0, 0, 0]);
        assert_eq!(custom_medal_times(0x1000), [0x3000, 0x6000, 0xB000]);
        assert_eq!(custom_medal_times(i32::MAX)[0], i32::MIN + 0x1FFF);
    }

    #[test]
    fn ghost_header() {
        let mut b = 4u32.to_le_bytes().to_vec();
        b.extend_from_slice(&0x12345u32.to_le_bytes());
        assert_eq!(ghost_finish_time(&b), Some(0x12345));
        assert_eq!(ghost_finish_time(&b[..6]), None);
        b[0] = 3;
        assert_eq!(ghost_finish_time(&b), None);
    }

    #[test]
    fn difficulty_names_match_by_four_characters() {
        assert_eq!(difficulty_index(b"practice"), 0);
        assert_eq!(difficulty_index(b"extr"), 4);
        assert_eq!(difficulty_index(b"nope"), 7);
    }
}
