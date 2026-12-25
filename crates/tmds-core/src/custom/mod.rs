//! Custom tracks: the packed form in which the game saves and sends them. Spec: `docs/formats/custom-tracks.md`.
//! Where they lie in a save file: [`crate::save`].
//!
//! - [`PackedTrack::decode`]: every field, with the size rule; [`PackedTrack::problems`] names what is wrong (§1).
//! - [`TrackHeader`]: names, date, difficulty, goals as stored (§3, §4). [`StoredName`] keeps a name out of `Debug`.
//! - [`CustomTrack::load`]: the placed track, as raced, in the form of the built-in ones (§2).
//! - [`missing`]: what a track lacks before it can be raced to the end (§5).
//! - [`NewTrack::pack`]: the way back, for a copy of a save (`docs/studio/into-the-game.md`), and [`Ready`] what there is to say before. [`GameName`] is a name the game could have.
//!
//! # Names are personal
//! Only [`StoredName::text`] and [`StoredName::shown`] give a name out. No error, no `Debug` and no
//! [`crate::tracks::TrackTable`] holds one, and the bytes behind a name's end are dropped while decoding.
//!
//! ```no_run
//! # fn demo(rom: &[u8], save: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::custom::CustomTrack;
//! use tmds_core::save::SaveFile;
//! use tmds_core::tracks::{CustomSource, PlaceOptions, TrackLibrary};
//! let rom = tmds_core::rom::Rom::open(rom)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let lib = TrackLibrary::from_rom(&rom, &vfs)?;
//! let save = SaveFile::parse(save)?;
//! for slot in save.used_slots() {
//!     let name = slot.header().map_or("", |h| h.track_name.shown());
//!     println!("{} {name} {}", slot.number, slot.problem_text().unwrap_or_default());
//! }
//! let options = PlaceOptions::default();
//! let t = CustomTrack::load(&lib, &vfs, CustomSource::Slot(12), save.track(12)?, None, options)?;
//! for m in &t.missing {
//!     println!("{m}");
//! }
//! # Ok(()) }
//! ```

mod header;
mod packed;
mod ready;
mod track;
mod write;

pub use header::{
    MAX_NAME_LEN, NAME_FIELD_LEN, NO_RETRIES, Note, RetryGoals, SavedDate, StoredName, TimeGoals,
    TrackHeader,
};
pub use packed::{
    HEADER_BITS, MAX_PACKED_LEN, MIN_PACKED_LEN, PIECE_BITS, PackedPiece, PackedTrack, Problem,
    packed_len,
};
pub use ready::{Named, NotReady, Ready};
pub use track::{CustomTrack, Missing, WornTrack, missing};
pub use write::{
    GAME_NAME_LEN, GameName, MAX_AUTHOR_RETRIES, MAX_GAME_LAPS, MAX_GAME_PIECES, NameProblem,
    NewTrack, PackProblem,
};

use crate::tracks::TrackError;

/// Why a custom track cannot be read or drawn. The texts hold no name and no byte of the file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CustomError {
    #[error("{len} bytes are too few for a packed track: the smallest has {MIN_PACKED_LEN}")]
    TooShort { len: usize },
    #[error("its {len} bytes do not fit its {pieces} pieces, which need {needed}")]
    Size {
        len: usize,
        pieces: u8,
        needed: usize,
    },
    #[error("{path}: {}", problems_text(problems))]
    Refused {
        path: String,
        problems: Vec<Problem>,
    },
    #[error("it has blocks of your own on it, which only the toolkit knows")]
    OwnBlocks,
    /// The number of the game's block that it stands for.
    #[error(
        "a block of your own is missing that stands for {0:#04x} there, or it is another version of it"
    )]
    MissingBlock(u8),
    #[error("this layout is not written as it should be")]
    Layout,
    #[error(transparent)]
    Track(#[from] TrackError),
}

/// The first problem, and how many more there are.
pub(crate) fn problems_text(problems: &[Problem]) -> String {
    match problems {
        [] => "it cannot be drawn".to_owned(),
        [one] => one.to_string(),
        [first, rest @ ..] => format!("{first} (and {} more)", rest.len()),
    }
}
