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
        why: Some("On this system the toolkit cannot make .mp4 films yet. It can save numbered pictures and the sound.".into()),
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

/// Why there is no film. The texts are for the visitor.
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
    #[error("The film could not be drawn: {0}")]
    Source(String),
    #[error("The graphics card lost a picture: {0}")]
    Gpu(String),
    #[error("The video encoder failed: {0}")]
    Encoder(String),
    #[error("The film could not be written: {0}")]
    File(#[from] std::io::Error),
    #[error(
        "This film may need up to {} while it is made, and {} are free there. Choose another folder, a shorter film or a smaller size",
        in_words(*.needed),
        in_words(*.free)
    )]
    NoRoom { needed: u64, free: u64 },
    #[error("The film was cancelled.")]
    Cancelled,
}
