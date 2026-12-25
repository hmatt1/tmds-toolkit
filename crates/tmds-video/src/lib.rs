//! Films of a race as .mp4 (R7 of `docs/studio/requirements.md`). The design is in `docs/studio/video.md`.
//!
//! - [`Settings`]: size, rate, quality, start and end. They say how long and about how big the film gets.
//! - [`Clock`]: which moment of the race each picture and each sample of sound shows, exactly.
//! - [`Film`]: asks a [`PictureSource`] and a [`SoundSource`] for them and gives them to an [`Encoder`], a little at a time.
//! - `media_foundation::MediaFoundation` and `web::Web`: the system's and the browser's own encoder. The program brings none of its own.
//! - [`series::Series`]: where there is no encoder, numbered pictures and a sound file.
//!
//! It knows nothing of the game, of windows or of buttons.

pub mod avc;
#[cfg(not(target_arch = "wasm32"))]
pub mod beside;
pub mod clock;
pub mod colour;
pub mod film;
pub mod gpu;
#[cfg(windows)]
pub mod media_foundation;
pub mod mp4;
pub mod series;
pub mod settings;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(windows)]
pub mod working;

pub use clock::{Clock, Moment, Ratio, SAMPLE_RATE, UPDATES};
pub use colour::Pixels;
pub use film::{
    BLOCK, Cancel, Encoder, Filled, Film, Picture, PictureSource, Progress, SoundSource, Stage,
    Turn,
};
pub use settings::{Quality, Settings};

/// What this computer or browser can do with some settings. Ask before starting: the visitor is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Whether an .mp4 can be made. If not, [`Offer::why`] says why, and there is still [`series::Series`].
    pub video: bool,
    /// Whether it will have sound.
    pub sound: bool,
    /// For the visitor, if something is missing.
    pub why: Option<String>,
}

/// What this system can do. It may take some seconds the first time, so ask on a thread. For a browser there is `web::look`.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn look(settings: &Settings) -> Offer {
    let settings = &settings.as_far_as_heard();
    if let Err(e) = settings.check() {
        return Offer {
            video: false,
            sound: false,
            why: Some(e.to_string()),
        };
    }
    #[cfg(windows)]
    let offer = media_foundation::look(settings);
    #[cfg(not(windows))]
    let offer = Offer {
        video: false,
        sound: false,
        why: Some("On this system the toolkit cannot make .mp4 videos yet. It can save numbered pictures and the sound.".into()),
    };
    offer.at_speed(settings)
}

impl Offer {
    /// Says why a film in slow motion is silent, unless there is something worse to say.
    fn at_speed(mut self, settings: &Settings) -> Self {
        if self.video && !settings.can_be_heard() {
            self.why
                .get_or_insert_with(|| settings::NOT_AT_THIS_SPEED.into());
        }
        self
    }
}

/// What happens if there is a file with the film's name already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfThere {
    /// There will be no film.
    Refuse,
    /// Somebody has said that it may be replaced.
    Replace,
    /// It stays, and the film gets the next free name ("race 2.mp4").
    TakeNext,
}

/// Nobody has said that it may be replaced.
#[cfg(not(target_arch = "wasm32"))]
fn there_already() -> Error {
    let why = "there is something with this name already";
    std::io::Error::new(std::io::ErrorKind::AlreadyExists, why).into()
}

/// A size for people.
fn in_words(bytes: u64) -> String {
    match bytes as f64 / 1e9 {
        gb if gb >= 1.0 => format!("{gb:.1} GB"),
        gb => format!("{:.0} MB", (gb * 1e3).max(1.0)),
    }
}

/// What to say of a file that cannot be written. The system's own words and numbers are in the error's `Debug`.
fn why_not_written(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    if let Some(ours) = e.get_ref().filter(|_| e.raw_os_error().is_none()) {
        return ours.to_string();
    }
    match e.kind() {
        K::StorageFull | K::QuotaExceeded => "the disk is full",
        K::FileTooLarge => {
            "this disk cannot hold a file of this size. Choose another disk or a shorter video"
        }
        K::PermissionDenied | K::ReadOnlyFilesystem => {
            "nothing may be written into this folder. Choose another one"
        }
        K::NotFound | K::NotADirectory => "the folder is not there",
        K::InvalidFilename => "it cannot have this name. Choose a shorter or simpler one",
        K::AlreadyExists => "there is something with this name already",
        _ => "the disk did not take it. Try another folder",
    }
    .into()
}

/// Why there is no film. The texts are for the visitor: what a system, a browser or a graphics card says itself is only in `Debug`, for the log.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A setting that cannot be.
    #[error("{why}")]
    Invalid {
        /// Which one, as the commands call it.
        field: &'static str,
        why: String,
    },
    #[error("There is no video encoder here for this: {0}")]
    NoEncoder(String),
    /// Whoever draws or makes the sound has failed.
    #[error("The video could not be drawn: {0}")]
    Source(String),
    /// With what the graphics card says.
    #[error("The graphics card lost a picture. Try again, or choose a smaller size")]
    Gpu(String),
    /// In our own words.
    #[error("The video encoder failed: {0}")]
    Encoder(String),
    /// With what the system or the browser says.
    #[error("The video encoder gave up. Try again, or choose a smaller size")]
    System(String),
    /// It has not moved for [`film::GIVE_UP`], and says nothing either. Windows' own does that now and then on a busy computer (docs/studio/video.md).
    #[error(
        "The video encoder stood still for {} minutes, so the video was given up. Nothing of it is left. Try again",
        film::GIVE_UP.as_secs() / 60
    )]
    Stuck,
    #[error("The video could not be written: {}", why_not_written(.0))]
    File(#[from] std::io::Error),
    #[error(
        "This video may need up to {} while it is made, and {} are free there. Choose another folder, a shorter video or a smaller size",
        in_words(*.needed),
        in_words(*.free)
    )]
    NoRoom { needed: u64, free: u64 },
    /// The place is not what it was when it was chosen. In the words of whoever has looked.
    #[error("The video could not be written: {0}")]
    Place(String),
    #[error("The video was cancelled")]
    Cancelled,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn errors_are_in_our_own_words() {
        // `ERROR_DISK_FULL`, `EDQUOT` or something else: whatever it is, its number is not said.
        for code in [5, 13, 28, 112] {
            let e = Error::from(std::io::Error::from_raw_os_error(code));
            let said = e.to_string();
            assert!(!said.contains("os error"), "{said}");
            assert!(
                said.starts_with("The video could not be written: "),
                "{said}"
            );
            assert!(format!("{e:?}").contains(&code.to_string()), "for the log");
        }
        let said = there_already().to_string();
        assert!(said.ends_with("something with this name already"), "{said}");
        for e in [Error::Gpu("0xDEAD".into()), Error::System("0xDEAD".into())] {
            assert!(!e.to_string().contains("0xDEAD"), "{e}");
        }
    }
}
