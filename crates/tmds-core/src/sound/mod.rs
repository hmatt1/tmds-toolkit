//! Sound effects: the recordings of `audio/sound_data.sdat` as PCM. Spec: `docs/formats/sound.md`.
//!
//! - [`SoundLibrary`]: the 47 effects with a title, a group and what the game does with each ([`Playback`]), and the
//!   four pieces of music by name.
//! - [`SoundEffect::decode`]: an effect as 16-bit samples at its own rate, with its loop point ([`Pcm`]).
//! - [`SoundArchive`], [`Wave`]: the archive below it: names, files, every wave, and which bytes belong to what.
//! - [`horn_for_skin`], [`engine_sounds`]: the effects that belong to a car.
//! - [`EngineSounds`], [`SideTables`]: what the game mixes them with in a race (`docs/formats/race-sound.md`).
//!
//! - [`Song`], [`Synth`]: the music, which is stored as notes for the game's own instruments, and what plays them as the DS does (5).
//!
//! Every effect is one stored recording with nothing else to apply; an effect that would need a synthesiser is an error
//! (4.2).
//!
//! The library holds names and offsets, not sound. Decoding takes the archive's bytes again
//! (`rom.file(SOUND_DATA_PATH)`, no copy) and makes one effect at a time, at most 12 s of samples.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::sound::{SOUND_DATA_PATH, SoundLibrary};
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let archive = rom.file(SOUND_DATA_PATH).ok_or("no sounds")?;
//! let library = SoundLibrary::parse(archive)?;
//! let effect = library.effect("horn_00/horn").ok_or("no horn")?;
//! let pcm = effect.decode(archive)?;
//! println!("{}: {} samples at {:.0} Hz", effect.title, pcm.samples().len(), pcm.rate_hz());
//! # Ok(()) }
//! ```

mod archive;
mod driver;
mod effects;
mod music;
mod race;
mod sequence;
mod synth;
mod wave;

pub use archive::{
    Bank, EffectArchive, EffectRecord, Instrument, MAX_LIST, MAX_NAME, SequenceRecord,
    SoundArchive, WaveArchive,
};
#[doc(hidden)]
pub use driver::{DriverTables, driver_tables};
pub use effects::{
    Music, Playback, SoundEffect, SoundGroup, SoundLibrary, engine_sounds, horn_for_skin,
    race_music,
};
pub use music::{Note, OUTPUT_EFFECT, Song};
pub use race::{CAR_AUDIO_PATH, ENGINE_GEARS, EngineRange, EngineSounds, SideTables};
pub use synth::{FADE_S, MIXER_HZ, Registers, Synth, listening_copy};
#[doc(hidden)]
pub use synth::{Hardware, LOOKS_LATER};
pub use wave::{BASE_CLOCK_HZ, MAX_SAMPLES, Pcm, Wave, WaveFormat};

/// The game's sounds, in the ROM's NitroFS.
pub const SOUND_DATA_PATH: &str = "audio/sound_data.sdat";
/// The Download Play sound set. The main program never loads this copy; the Download Play programs carry their own.
pub const NETWORK_SOUND_DATA_PATH: &str = "audio/sound_dataNetwork.sdat";

/// Errors from the sound archive.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SoundError {
    #[error("{what}: {len} bytes at {offset:#x} are past the end of its {size} bytes")]
    OutOfBounds {
        what: &'static str,
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("{what} is {found:#x}, expected {expected:#x}")]
    Unexpected {
        what: &'static str,
        found: u64,
        expected: u64,
    },
    #[error("{what}: {found} is more than the limit {limit}")]
    Limit {
        what: &'static str,
        found: u64,
        limit: u64,
    },
    #[error("{what} {number} does not exist: there are {count}")]
    Missing {
        what: &'static str,
        number: usize,
        count: usize,
    },
    #[error("a name at {offset:#x} is not plain text of at most {MAX_NAME} bytes")]
    Name { offset: usize },
    #[error("the wave at {offset:#x}: {reason}")]
    Wave { offset: usize, reason: &'static str },
    #[error("{effect} is not one plain recording: {reason}")]
    NeedsSynthesiser {
        effect: String,
        reason: &'static str,
    },
    #[error("the notes at {offset:#x}: {reason}")]
    Notes { offset: usize, reason: &'static str },
    #[error(
        "the notes at {offset:#x} have the command {command:#04x} ({meaning}), which none of the game's music has and this tool can't play"
    )]
    Command {
        offset: usize,
        command: u8,
        meaning: &'static str,
    },
    #[error("{name} can't be played: {reason}")]
    NeedsMore { name: String, reason: &'static str },
    #[error("{path}: {reason}")]
    Config { path: &'static str, reason: String },
}
