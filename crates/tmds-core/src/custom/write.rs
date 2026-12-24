//! The way back: a track into the game's own packed form (`docs/studio/into-the-game.md` §1), as `trackLoaderPack` writes it.
//!
//! Only what the game's editor could have saved is packed: [`NewTrack::problems`] names the rest. What needs the game's catalog, a missing start
//! for one, is [`super::missing`]'s matter.

use std::fmt;

use super::header::{NAME_FIELD_LEN, NO_RETRIES, RetryGoals, SavedDate, TimeGoals};
use super::packed::{PackedPiece, PackedTrack, packed_len};
use super::track::{Missing, missing, starts_multilap};
use crate::pieces::{Catalog, Environment, PieceList};
use crate::tracks::{Difficulty, GRID_SIZE, RALLY_FIRST_ID, TimeOfDay, custom_medal_times};

/// Characters the game's keyboard lets one type (`FileNameEntryScreen`): fewer than the field has room for.
pub const GAME_NAME_LEN: usize = 10;
/// Blocks the game's editor holds: a 127th fits the packed form and the race, but the editor would lose it.
pub const MAX_GAME_PIECES: usize = 126;
/// The most laps the game's editor offers.
pub const MAX_GAME_LAPS: u8 = 50;
/// The most retries an author can have: `TrackInfo::setAuthorRetries` caps them, so that the three goals fit behind them.
pub const MAX_AUTHOR_RETRIES: u8 = 250;

/// What the keys of the game's keyboard write besides digits, `A` to `Z` and the space (`on_screen_keyboard.cpp`, both layouts).
const OTHER_KEYS: &str = "'!,.?\u{C1}\u{C0}\u{C2}\u{C4}\u{C9}\u{C8}\u{CA}\u{CB}\u{CD}\u{CC}\u{CE}\u{CF}\u{D3}\u{D2}\u{D4}\u{D6}\u{DA}\u{D9}\u{DB}\u{DC}\u{C7}\u{D1}\u{DF}\u{BF}\u{A1}";

fn on_the_keyboard(c: char) -> bool {
    c == ' ' || c.is_ascii_digit() || c.is_ascii_uppercase() || OTHER_KEYS.contains(c)
}

/// Why a text is no name for the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameProblem {
    #[error("the game wants a name here")]
    Empty,
    #[error("the game's names have {GAME_NAME_LEN} characters at most, this one has {0}")]
    TooLong(usize),
    /// The game takes spaces at both ends away.
    #[error("a name in the game cannot begin or end with a space")]
    OuterSpace,
    #[error("the game's keyboard does not have the character at place {0}")]
    Character(usize),
}

/// A name as somebody could have typed it in the game: 1 to 10 characters of its keyboard. `Debug` leaves it out, as with
/// [`super::StoredName`].
#[derive(Clone, PartialEq, Eq)]
pub struct GameName(String);

impl GameName {
    /// # Errors
    /// [`NameProblem`]. Lower case is one: [`GameName::suggest`] makes a name of any text.
    pub fn new(text: &str) -> Result<Self, NameProblem> {
        let len = text.chars().count();
        if text.trim_matches(' ').is_empty() {
            return Err(NameProblem::Empty);
        }
        if len > GAME_NAME_LEN {
            return Err(NameProblem::TooLong(len));
        }
        if let Some(i) = text.chars().position(|c| !on_the_keyboard(c)) {
            return Err(NameProblem::Character(i + 1));
        }
        if text.starts_with(' ') || text.ends_with(' ') {
            return Err(NameProblem::OuterSpace);
        }
        Ok(Self(text.to_owned()))
    }

    /// The nearest name the game can have, to be shown before it is used: capital letters, other signs as spaces, cut to its length. `None` if
    /// nothing is left of it.
    pub fn suggest(text: &str) -> Option<Self> {
        let mut out = String::new();
        for c in text.chars() {
            match c {
                '\u{DF}' => out.push(c),
                '\u{C3}' | '\u{C5}' | '\u{E3}' | '\u{E5}' => out.push('A'),
                '\u{C6}' | '\u{E6}' => out.push_str("AE"),
                '\u{D5}' | '\u{D8}' | '\u{F5}' | '\u{F8}' => out.push('O'),
                '\u{152}' | '\u{153}' => out.push_str("OE"),
                '\u{2018}' | '\u{2019}' => out.push('\''),
                c => {
                    for u in c.to_uppercase() {
                        out.push(if on_the_keyboard(u) { u } else { ' ' });
                    }
                }
            }
        }
        let words: Vec<&str> = out.split(' ').filter(|w| !w.is_empty()).collect();
        let cut: String = words.join(" ").chars().take(GAME_NAME_LEN).collect();
        Self::new(cut.trim_end_matches(' ')).ok()
    }

    /// The same name with a number behind it, for a save that has the name already: `MY TRACK 2`. It is cut so that the number fits.
    pub fn numbered(&self, number: u8) -> Self {
        let tail = format!(" {number}");
        let room = GAME_NAME_LEN - tail.len();
        let head: String = self.0.chars().take(room).collect();
        Self(format!("{}{tail}", head.trim_end_matches(' ')))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// Latin-1, zeros behind it: nothing of anybody else's is left there, unlike in a name the game stores (custom-tracks.md §4).
    fn field(&self) -> [u8; NAME_FIELD_LEN] {
        let mut out = [0; NAME_FIELD_LEN];
        for (to, c) in out.iter_mut().zip(self.0.chars()) {
            // All of the keyboard's are below 256.
            *to = u8::try_from(u32::from(c)).unwrap_or(b' ');
        }
        out
    }
}

impl fmt::Debug for GameName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GameName")
    }
}

impl TimeGoals {
    /// No result yet: the author has not finished the track.
    pub const NONE: Self = Self {
        author: 0,
        gold: 0,
        silver: 0,
        bronze: 0,
    };

    /// The goals the game makes of an author's time: 2, 5 and 10 seconds more (`TrackInfo::setAuthorTime`).
    pub fn of_author(author: i32) -> Self {
        let [gold, silver, bronze] = custom_medal_times(author);
        Self {
            author,
            gold,
            silver,
            bronze,
        }
    }
}

impl RetryGoals {
    /// No result yet.
    pub const NONE: Self = Self {
        author: NO_RETRIES,
        gold: NO_RETRIES,
        silver: NO_RETRIES,
        bronze: NO_RETRIES,
    };

    /// The goals the game makes of an author's retries: 1, 2 and 3 more, and 250 at most for the author (`TrackInfo::setAuthorRetries`).
    pub fn of_author(author: u8) -> Self {
        if author == NO_RETRIES {
            return Self::NONE;
        }
        let author = author.min(MAX_AUTHOR_RETRIES);
        Self {
            author,
            gold: author + 1,
            silver: author + 2,
            bronze: author + 3,
        }
    }
}

/// Why a track is not packed. Blocks are counted from 0, as in [`super::Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PackProblem {
    #[error("it has no blocks")]
    NoPieces,
    #[error("it has {0} blocks, and the game's editor takes {MAX_GAME_PIECES} at most")]
    TooManyPieces(usize),
    #[error("piece {0} has the id 0, which is no block")]
    PieceId(usize),
    #[error("piece {0} is turned by more than three quarters")]
    PieceRotation(usize),
    #[error("piece {0} is outside the 20 x 20 x 20 grid")]
    PieceCell(usize),
    #[error("the game's editor has 1 to {MAX_GAME_LAPS} laps, not {0}")]
    Laps(u8),
    #[error("the game's editor does not offer the difficulty bonus")]
    Difficulty,
    #[error("the date is none of the years 2000 to 2099")]
    Date,
    #[error("the times have to go up from the author's to bronze, or all be missing")]
    Times,
    #[error("the retries have to go up from the author's to bronze, or all be missing")]
    Retries,
    #[error("it has no environment or no time of day")]
    NoEnvironment,
    /// The parts of pillars, which the game puts below raised blocks by itself, and numbers that are no block.
    #[error("piece {0} is no block of the game's editor")]
    NotInEditor(usize),
}

/// A track for a save of the game: what its editor stores, and nothing it could not have stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTrack {
    pub name: GameName,
    /// The game puts the profile's name here, and does so again when the track is saved in its editor. `None` leaves it empty.
    pub author: Option<GameName>,
    pub environment: Environment,
    pub time_of_day: TimeOfDay,
    /// Retries count instead of time.
    pub is_platform: bool,
    /// 1, and 2 or more with a multilap start.
    pub laps: u8,
    pub difficulty: Difficulty,
    /// When it was saved, by the person's clock. `hour_again` is not looked at.
    pub date: SavedDate,
    /// For a race. Without the author's time the game lists the track only in its editor.
    pub times: TimeGoals,
    /// For a platform track, the same.
    pub retries: RetryGoals,
    /// In the order of the track, which decides the numbers of checkpoints.
    pub pieces: Vec<PackedPiece>,
}

impl NewTrack {
    /// A track that was read, to be put into another save under a name of the person's choice.
    ///
    /// - **The goals go with it only if it can be raced to the end** ([`missing`]): they tell the game that somebody has done that.
    /// - Without a multilap start the laps are 1, as the game's editor has them.
    ///   Those of the other kind, times of a platform track for one, stay beside them as in the game.
    /// - Whose name was on it before is left out: it can be another person's.
    ///
    /// # Errors
    /// [`PackProblem::NoEnvironment`], and [`NewTrack::check_blocks`]. The other problems are [`NewTrack::pack`]'s to tell.
    pub fn of_packed(
        track: &PackedTrack,
        catalog: &Catalog,
        name: GameName,
        author: Option<GameName>,
        date: SavedDate,
    ) -> Result<Self, PackProblem> {
        let h = &track.header;
        let (Some(environment), Some(time_of_day)) = (h.environment, h.time_of_day) else {
            return Err(PackProblem::NoEnvironment);
        };
        let is_whole = missing(track, catalog)
            .iter()
            .all(|m| *m == Missing::AuthorRun);
        // What is wrong with the goals that count is told. The others are nobody's loss.
        let times = is_whole && (!h.is_platform || h.times.in_order() && !h.times.any_negative());
        let retries = is_whole && (h.is_platform || h.retries.in_order());
        let new = Self {
            name,
            author,
            environment,
            time_of_day,
            is_platform: h.is_platform,
            laps: if starts_multilap(track, catalog) {
                h.lap_count
            } else {
                1
            },
            difficulty: h.difficulty().unwrap_or(Difficulty::Practice),
            date,
            times: if times { h.times } else { TimeGoals::NONE },
            retries: if retries { h.retries } else { RetryGoals::NONE },
            pieces: track.pieces.clone(),
        };
        new.check_blocks(catalog)?;
        Ok(new)
    }

    /// Whether the game's editor offers all of its blocks. [`NewTrack::pack`] does not know the game's catalog: whoever makes a track without
    /// [`NewTrack::of_packed`] asks here.
    ///
    /// # Errors
    /// [`PackProblem::NotInEditor`] with the first that it does not.
    pub fn check_blocks(&self, catalog: &Catalog) -> Result<(), PackProblem> {
        let all = &catalog.env(self.environment).pieces;
        let is_there = |id| all.get(&id).is_some_and(|p| p.list == PieceList::TopFolder);
        let odd = self.pieces.iter().position(|p| !is_there(p.id));
        odd.map_or(Ok(()), |i| Err(PackProblem::NotInEditor(i)))
    }

    /// Whether the game lists it for racing (`TrackInfo::isValidated`), or only in its editor.
    pub fn is_driven(&self) -> bool {
        if self.is_platform {
            self.retries != RetryGoals::NONE
        } else {
            self.times != TimeGoals::NONE
        }
    }

    /// What keeps it from being packed; empty for a good one.
    pub fn problems(&self) -> Vec<PackProblem> {
        let mut out = Vec::new();
        match self.pieces.len() {
            0 => out.push(PackProblem::NoPieces),
            1..=MAX_GAME_PIECES => {}
            n => out.push(PackProblem::TooManyPieces(n)),
        }
        for (i, p) in self.pieces.iter().enumerate() {
            if p.id == 0 {
                out.push(PackProblem::PieceId(i));
            }
            if p.rotation > 3 {
                out.push(PackProblem::PieceRotation(i));
            }
            if p.cell.iter().any(|&c| c >= GRID_SIZE) {
                out.push(PackProblem::PieceCell(i));
            }
        }
        if !(1..=MAX_GAME_LAPS).contains(&self.laps) {
            out.push(PackProblem::Laps(self.laps));
        }
        if self.difficulty == Difficulty::Bonus {
            out.push(PackProblem::Difficulty);
        }
        if !self.date.is_set() {
            out.push(PackProblem::Date);
        }
        if self.times.any_negative() || !self.times.in_order() {
            out.push(PackProblem::Times);
        }
        if !self.retries.in_order() {
            out.push(PackProblem::Retries);
        }
        out
    }

    /// The blocks as the game would store them: in Rally every 57 first, which its editor does when it opens a track, and its race every time.
    /// So the track stays the same when it is saved again there.
    pub fn stored_pieces(&self) -> Vec<PackedPiece> {
        let mut out = self.pieces.clone();
        if self.environment == Environment::Rally {
            out.sort_by_key(|p| p.id != RALLY_FIRST_ID);
        }
        out
    }

    /// The packed track, byte for byte what the game's packer makes of the same values.
    ///
    /// # Errors
    /// Every one of [`NewTrack::problems`].
    pub fn pack(&self) -> Result<Vec<u8>, Vec<PackProblem>> {
        let problems = self.problems();
        // At most 126 by now, and 127 in any case fit the field.
        let (Ok(count), []) = (u8::try_from(self.pieces.len()), problems.as_slice()) else {
            return Err(problems);
        };
        let mut b = BitWriter::with_capacity(packed_len(count));
        let author = self
            .author
            .as_ref()
            .map_or([0; NAME_FIELD_LEN], GameName::field);
        for (t, a) in self.name.field().into_iter().zip(author) {
            b.put(t, 8);
            b.put(a, 8);
        }
        b.put(self.laps, 8);
        b.put(u8::from(self.is_platform), 1);
        b.put(self.retries.author, 8);
        b.put(self.environment.index() as u8, 2);
        b.put(self.time_of_day.index(), 2);
        b.put(self.difficulty.index(), 4);
        let d = &self.date;
        // The hour stands where the second should be (`ov002_track_loader.cpp:218`).
        for (value, width) in [
            (d.year, 7),
            (d.month, 4),
            (d.day, 5),
            (d.hour, 5),
            (d.minute, 6),
            (d.hour, 6),
        ] {
            b.put(value, width);
        }
        let t = &self.times;
        for time in [t.author, t.gold, t.silver, t.bronze] {
            for byte in time.to_be_bytes() {
                b.put(byte, 8);
            }
        }
        for count in [self.retries.gold, self.retries.silver, self.retries.bronze] {
            b.put(count, 8);
        }
        b.put(count, 7);
        for p in self.stored_pieces() {
            b.put(p.id, 8);
            b.put(p.rotation, 2);
            for c in p.cell {
                b.put(c, 6);
            }
        }
        Ok(b.bytes)
    }

    /// Whether this is what a save gives back for it: everything, name and blocks included.
    pub fn is_stored_as(&self, there: &PackedTrack) -> bool {
        let h = &there.header;
        let d = SavedDate {
            hour_again: self.date.hour,
            ..self.date
        };
        h.track_name.text() == self.name.text()
            && h.author_name.text() == self.author.as_ref().map_or("", GameName::text)
            && !h.track_name.has_leftover_bytes()
            && !h.author_name.has_leftover_bytes()
            && h.lap_count == self.laps
            && h.is_platform == self.is_platform
            && h.environment == Some(self.environment)
            && h.time_of_day == Some(self.time_of_day)
            && h.difficulty() == Some(self.difficulty)
            && h.date == d
            && h.times == self.times
            && h.retries == self.retries
            && there.pieces == self.stored_pieces()
            && !there.unused_bits_set
    }
}

/// `TrackLoader::writeBits`: the lowest bit first, what is left of the last byte 0.
struct BitWriter {
    bytes: Vec<u8>,
    used: usize,
}

impl BitWriter {
    fn with_capacity(bytes: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(bytes),
            used: 0,
        }
    }

    fn put(&mut self, value: u8, width: usize) {
        for i in 0..width {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if let Some(last) = self.bytes.last_mut() {
                *last |= (value >> i & 1) << (self.used % 8);
            }
            self.used += 1;
        }
    }
}
