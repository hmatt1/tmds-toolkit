//! The header of a packed track (`docs/formats/custom-tracks.md` §1.2, §3, §4): names, mode, date, medal goals.

use std::fmt;

use super::CustomError;
use super::packed::{Bits, MIN_PACKED_LEN};
use crate::pieces::Environment;
use crate::tracks::{Difficulty, HudTime, Medals, TimeOfDay};

/// Bytes a name takes in the header.
pub const NAME_FIELD_LEN: usize = 12;
/// Characters of a name at most: the game clears the twelfth byte (`SavedTracks::parseInfo`), which can hold a letter
/// of another name (§4).
pub const MAX_NAME_LEN: usize = 11;
/// The value of a retry count that means "none".
pub const NO_RETRIES: u8 = 0xFF;

/// A track's or author's name, cut where it ends. The bytes behind the end are not part of it and can be personal
/// (§4), so they are dropped while decoding; only whether there were any is kept.
///
/// The text comes out of [`StoredName::text`] and [`StoredName::shown`] alone: `Debug` leaves it out and there is no
/// `Display`, so that a name does not reach a log or a failed test's output by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredName {
    text: String,
    leftover: bool,
}

impl StoredName {
    fn new(field: &[u8; NAME_FIELD_LEN]) -> Self {
        let end = field
            .iter()
            .take(MAX_NAME_LEN)
            .position(|&b| b == 0)
            .unwrap_or(MAX_NAME_LEN);
        let (name, rest) = field.split_at(end);
        Self {
            text: name.iter().map(|&b| visible(b)).collect(),
            leftover: rest.iter().any(|&b| b != 0),
        }
    }

    /// The name as plain text, empty for an empty name. Control characters and other invisible ones are replaced by
    /// U+FFFD. Not markup, and not fit for a file name.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The name for a list: `(no name)` when there is nothing to see.
    pub fn shown(&self) -> &str {
        if self.text.trim().is_empty() {
            "(no name)"
        } else {
            &self.text
        }
    }

    /// Whether bytes other than 0 follow the name in its field.
    pub fn has_leftover_bytes(&self) -> bool {
        self.leftover
    }
}

impl fmt::Debug for StoredName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredName")
            .field("leftover", &self.leftover)
            .finish_non_exhaustive()
    }
}

/// Latin-1, with a visible sign for what cannot be seen (§4: controls, the no-break space, the soft hyphen).
fn visible(b: u8) -> char {
    match b {
        0x00..=0x1F | 0x7F..=0xA0 | 0xAD => char::REPLACEMENT_CHARACTER,
        b => char::from(b),
    }
}

/// When the track was last saved, by the console's clock (§1.2). The fields as stored, whatever they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedDate {
    /// Years from 2000 (7 bits).
    pub year: u8,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    /// The field after the minute. The game writes the **hour** again, not the second.
    pub hour_again: u8,
}

impl SavedDate {
    /// Whether it is a date and time of the years 2000 to 2099.
    pub fn is_set(&self) -> bool {
        let days = match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if self.year.is_multiple_of(4) => 29,
            2 => 28,
            _ => 0,
        };
        self.year <= 99 && (1..=days).contains(&self.day) && self.hour <= 23 && self.minute <= 59
    }

    /// The date and time so many seconds after the beginning of 1970, by whatever clock counted them. `None` outside of 2000 to 2099.
    pub fn at(seconds: i64) -> Option<Self> {
        let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
        // Days from 2000-01-01 on. Every fourth year is a leap year here, 2000 too.
        let days = days - 10_957;
        if !(0..36_525).contains(&days) {
            return None;
        }
        let (year, mut day) = {
            let (four, day) = (days / 1461, days % 1461);
            let year = if day < 366 { 0 } else { (day - 1) / 365 };
            let before = if year == 0 { 0 } else { 365 * year + 1 };
            (4 * four + year, day - before)
        };
        let february = if year % 4 == 0 { 29 } else { 28 };
        let mut month = 1;
        for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
            if day < length {
                break;
            }
            day -= length;
            month += 1;
        }
        let small = |v: i64| u8::try_from(v).unwrap_or(0);
        let hour = small(second / 3600);
        Some(Self {
            year: small(year),
            month,
            day: small(day + 1),
            hour,
            minute: small(second / 60 % 60),
            hour_again: hour,
        })
    }

    /// The reverse of [`SavedDate::text`]: `2010-05-17 14:03`, and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let number = |from: usize, len: usize| -> Option<u32> {
            let digits = b.get(from..from + len)?;
            digits.iter().try_fold(0, |v, c| {
                c.is_ascii_digit().then(|| v * 10 + u32::from(c - b'0'))
            })
        };
        let signs = [(4, b'-'), (7, b'-'), (10, b' '), (13, b':')];
        if b.len() != 16 || signs.iter().any(|(i, c)| b[*i] != *c) {
            return None;
        }
        let small = |from| u8::try_from(number(from, 2)?).ok();
        let hour = small(11)?;
        let date = Self {
            year: u8::try_from(number(0, 4)?.checked_sub(2000)?).ok()?,
            month: small(5)?,
            day: small(8)?,
            hour,
            minute: small(14)?,
            hour_again: hour,
        };
        date.is_set().then_some(date)
    }

    /// `2010-05-17 14:03`, or `None` when the fields are not a date.
    pub fn text(&self) -> Option<String> {
        self.is_set().then(|| {
            format!(
                "{}-{:02}-{:02} {:02}:{:02}",
                2000 + u32::from(self.year),
                self.month,
                self.day,
                self.hour,
                self.minute
            )
        })
    }
}

/// The four times of a race track, fx32 raw seconds as stored; 0 means none (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeGoals {
    pub author: i32,
    pub gold: i32,
    pub silver: i32,
    pub bronze: i32,
}

impl TimeGoals {
    /// A stored time as the HUD shows it, `None` for "none".
    pub fn shown(raw: i32) -> Option<HudTime> {
        (raw != 0).then(|| HudTime::from_raw(raw))
    }

    fn all(&self) -> [i32; 4] {
        [self.author, self.gold, self.silver, self.bronze]
    }

    pub(super) fn any_negative(&self) -> bool {
        self.all().iter().any(|&t| t < 0)
    }

    /// Author, gold, silver, bronze from short to long, or no time at all.
    pub(super) fn in_order(&self) -> bool {
        self.all() == [0; 4] || (self.all().is_sorted() && !self.all().contains(&0))
    }
}

/// The four retry counts of a platform track as stored; [`NO_RETRIES`] means none (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryGoals {
    /// The author's best. The game gives no author medal for it.
    pub author: u8,
    pub gold: u8,
    pub silver: u8,
    pub bronze: u8,
}

impl RetryGoals {
    /// A stored count, `None` for "none".
    pub fn shown(count: u8) -> Option<u8> {
        (count != NO_RETRIES).then_some(count)
    }

    fn all(&self) -> [u8; 4] {
        [self.author, self.gold, self.silver, self.bronze]
    }

    pub(super) fn in_order(&self) -> bool {
        self.all() == [NO_RETRIES; 4]
            || (self.all().is_sorted() && !self.all().contains(&NO_RETRIES))
    }
}

/// Everything a packed track holds besides its pieces. Both kinds of goals are stored whatever the type of track; only
/// the type's own count ([`TrackHeader::medals`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackHeader {
    pub track_name: StoredName,
    /// The name of the profile that saved the track.
    pub author_name: StoredName,
    /// Laps as stored. They count only on a track with a multilap start.
    pub lap_count: u8,
    /// A platform track (retries count) instead of a race (time counts).
    pub is_platform: bool,
    /// `None` for the value 3, which stands for no environment.
    pub environment: Option<Environment>,
    /// `None` for the value 3, which stands for no time of day.
    pub time_of_day: Option<TimeOfDay>,
    /// The author's choice, 0..15: a label only. See [`TrackHeader::difficulty`].
    pub difficulty_raw: u8,
    pub date: SavedDate,
    pub times: TimeGoals,
    pub retries: RetryGoals,
    /// Pieces the track says it has, 0..127.
    pub piece_count: u8,
}

impl TrackHeader {
    /// Reads the header of a packed track. Checks nothing but that there are enough bytes: the size rule and the
    /// values are [`super::PackedTrack`]'s matter.
    ///
    /// # Errors
    /// [`CustomError::TooShort`] below [`MIN_PACKED_LEN`] bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, CustomError> {
        if bytes.len() < MIN_PACKED_LEN {
            return Err(CustomError::TooShort { len: bytes.len() });
        }
        Ok(Self::read(&mut Bits::new(bytes)))
    }

    pub(super) fn read(b: &mut Bits<'_>) -> Self {
        let mut names = [[0u8; NAME_FIELD_LEN]; 2];
        for i in 0..NAME_FIELD_LEN {
            for name in &mut names {
                name[i] = b.byte();
            }
        }
        let lap_count = b.byte();
        let is_platform = b.small(1) != 0;
        let author_retries = b.byte();
        let environment = Environment::from_index(b.small(2).into());
        let time_of_day = TimeOfDay::from_index(b.small(2).into());
        let difficulty_raw = b.small(4);
        let date = SavedDate {
            year: b.small(7),
            month: b.small(4),
            day: b.small(5),
            hour: b.small(5),
            minute: b.small(6),
            hour_again: b.small(6),
        };
        let times = TimeGoals {
            author: b.time(),
            gold: b.time(),
            silver: b.time(),
            bronze: b.time(),
        };
        let retries = RetryGoals {
            author: author_retries,
            gold: b.byte(),
            silver: b.byte(),
            bronze: b.byte(),
        };
        let piece_count = b.small(7);
        let [track_name, author_name] = names.map(|n| StoredName::new(&n));
        Self {
            track_name,
            author_name,
            lap_count,
            is_platform,
            environment,
            time_of_day,
            difficulty_raw,
            date,
            times,
            retries,
            piece_count,
        }
    }

    /// The difficulty the author chose, `None` for the values the editor never writes.
    pub fn difficulty(&self) -> Option<Difficulty> {
        // Bonus (5) is a group of built-in tracks, not a choice in the editor.
        Difficulty::from_index(self.difficulty_raw.into()).filter(|&d| d != Difficulty::Bonus)
    }

    /// Whether the author has finished the track (`TrackInfo::isValidated`). Without that the game lists it only in the
    /// editor.
    pub fn has_author_run(&self) -> bool {
        if self.is_platform {
            self.retries.author != NO_RETRIES
        } else {
            self.times.author != 0
        }
    }

    /// The goals that count for this type of track, **as stored**, in the form the built-in tracks have. The game never
    /// works them out again (§3). `Medals::None` when all four are "none". The author's best of a platform track has no
    /// place there: it is [`RetryGoals::author`].
    pub fn medals(&self) -> Medals {
        if self.is_platform {
            let r = &self.retries;
            if r.all() == [NO_RETRIES; 4] {
                return Medals::None;
            }
            let goal = |count: u8| RetryGoals::shown(count).map(i32::from);
            return Medals::Platform {
                gold_retries: goal(r.gold),
                silver_retries: goal(r.silver),
                bronze_retries: goal(r.bronze),
            };
        }
        let t = &self.times;
        if t.all() == [0; 4] {
            return Medals::None;
        }
        // The same bits as an unsigned number, as the ghosts' times are kept: a negative time stays one.
        let goal = |raw: i32| (raw != 0).then_some(raw as u32);
        Medals::Race {
            author: t.author,
            gold: goal(t.gold),
            silver: goal(t.silver),
            bronze: goal(t.bronze),
        }
    }

    /// The oddities of the header (§1.4).
    pub(super) fn notes(&self, out: &mut Vec<Note>) {
        if self.difficulty().is_none() {
            out.push(Note::UnknownDifficulty(self.difficulty_raw));
        }
        if !self.date.is_set() {
            out.push(Note::DateNotSet);
        }
        if self.is_platform {
            if !self.retries.in_order() {
                out.push(Note::GoalsOutOfOrder);
            }
        } else if self.times.any_negative() {
            out.push(Note::NegativeTime);
        } else if !self.times.in_order() {
            out.push(Note::GoalsOutOfOrder);
        }
    }
}

/// Something odd about a track that does not keep it from being shown. `Display` says it in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Note {
    #[error("unused bits at its end are set")]
    UnusedBits,
    #[error("its difficulty is unknown (value {0})")]
    UnknownDifficulty(u8),
    #[error("its date is not set")]
    DateNotSet,
    #[error("one of its times is negative")]
    NegativeTime,
    #[error("its medal goals are not in the usual order")]
    GoalsOutOfOrder,
    /// The start is an ordinary one, so the race is one lap.
    #[error("it says {0} laps, but without a multilap start it is driven once")]
    LapsIgnored(u8),
    /// As with built-in tracks, the game draws all of the pieces.
    #[error("{0} cell(s) of the grid are filled by more than one block")]
    SharedCells(usize),
}
