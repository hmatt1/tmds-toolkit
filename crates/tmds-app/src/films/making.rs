//! A film on its way: which encoder takes it, where it goes, and the sound beside it where it has to be silent.

use std::cell::Cell;

use eframe::egui;
use tmds_video::series::{Series, Wav};
use tmds_video::{Cancel, Encoder, Error, Film, Progress, Settings, Stage, Turn};
use web_time::{Duration, Instant};

use super::offers::{Found, in_short};
use super::{Order, To, progress};
use crate::tracks::film::{Pictures, RaceFilm, Sound};
use crate::widgets::button_here;

/// A film with any encoder.
trait Goes {
    fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<Made>, Error>;
    fn progress(&self) -> Progress;
    fn cancel(&self) -> Cancel;
}

struct With<E: Encoder, F> {
    film: Film<Pictures, Sound, E>,
    made: F,
}

impl<E: Encoder, F: Fn(E::Made) -> Made> Goes for With<E, F> {
    fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<Made>, Error> {
        Ok(match self.film.go(more)? {
            Turn::Working => Turn::Working,
            Turn::Waiting => Turn::Waiting,
            Turn::Done(m) => Turn::Done((self.made)(m)),
        })
    }

    fn progress(&self) -> Progress {
        self.film.progress()
    }

    fn cancel(&self) -> Cancel {
        self.film.cancel()
    }
}

/// The sound of a film that is silent, as a file of its own.
struct Beside {
    wav: Wav,
    sound: Sound,
}

/// What there is in the end: the film, and its sound if that is a file of its own.
pub struct Finished {
    pub made: Vec<Made>,
    /// Why that sound is not there, though the film is.
    pub trouble: Option<String>,
}

pub struct Making {
    film: Box<dyn Goes>,
    /// The film, once it is there and only its sound is not.
    made: Option<Made>,
    beside: Option<Beside>,
    cancel: Cancel,
    /// What of the film was there when its first picture was, and when that was.
    first: Cell<Option<(Instant, u64)>>,
}

impl Making {
    /// `found`: what is known of this computer; `None` for numbered pictures, which need nothing.
    pub fn new(race: RaceFilm, order: &Order, found: Option<Found>, to: To) -> Result<Self, Error> {
        let offer = found.as_ref().map(in_short);
        if let Some(o) = offer.as_ref().filter(|o| !o.video) {
            let why = o.why.clone().unwrap_or_default();
            return Err(Error::NoEncoder(why));
        }
        let can_be_heard = order.sound && order.settings().can_be_heard();
        let settings = Settings {
            sound: can_be_heard && offer.is_none_or(|o| o.sound),
            ..order.settings()
        };
        let sound = || race.sound(settings.clock()).map_err(Error::Source);
        let beside = if can_be_heard && !settings.sound {
            let wav = Wav::new(&settings.clock());
            let sound = sound()?;
            Some(Beside { wav, sound })
        } else {
            None
        };
        let film = Parts {
            sound: settings.sound.then(sound).transpose()?,
            race: &race,
            settings: &settings,
        };
        let film = match found {
            None => film.pictures(to)?,
            Some(found) => film.video(&found, to)?,
        };
        Ok(Self {
            cancel: film.cancel(),
            film,
            made: None,
            beside,
            first: Cell::new(None),
        })
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<Finished>, Error> {
        if self.made.is_none() {
            match self.film.go(more)? {
                Turn::Working => return Ok(Turn::Working),
                Turn::Waiting => return Ok(Turn::Waiting),
                Turn::Done(m) => self.made = Some(m),
            }
        }
        // Whoever cancels now has the film.
        let mut sound = None;
        if let Some(b) = self.beside.as_mut().filter(|_| !self.cancel.is_cancelled()) {
            sound = match b.wav.go(&mut b.sound, more) {
                Ok(None) => return Ok(Turn::Working),
                done => done.transpose(),
            };
        }
        let mut made: Vec<Made> = self.made.take().into_iter().collect();
        let sound = made
            .first()
            .zip(sound)
            .map(|(film, file)| film.with_sound(file?));
        let mut trouble = None;
        match sound.transpose() {
            Ok(sound) => made.extend(sound),
            Err(e) => trouble = Some(format!("Its sound could not be saved. {e}")),
        }
        Ok(Turn::Done(Finished { made, trouble }))
    }

    pub fn words(&self) -> String {
        if self.made.is_some() {
            return "Saving the sound of the video".into();
        }
        let p = self.film.progress();
        if p.stage == Stage::Pictures && p.pictures > 0 && self.first.get().is_none() {
            self.first.set(Some((Instant::now(), p.pictures)));
        }
        let left = self.first.get().and_then(|(since, was)| {
            let (done, took) = (p.pictures - was, since.elapsed());
            // Before that it is anybody's guess.
            let is_known = took > Duration::from_secs(2) && done > 0;
            let share = (p.of - p.pictures) as f64 / done as f64;
            is_known.then(|| took.mul_f64(share))
        });
        progress(&p, left)
    }

    pub fn warning(&self) -> Option<String> {
        self.film.progress().warning
    }
}

/// What a film is made of.
struct Parts<'a> {
    race: &'a RaceFilm,
    settings: &'a Settings,
    sound: Option<Sound>,
}

impl Parts<'_> {
    fn with<E: Encoder + 'static>(
        self,
        encoder: E,
        made: impl Fn(E::Made) -> Made + 'static,
    ) -> Result<Box<dyn Goes>, Error> {
        let gpu = Some(self.race.gpu());
        let pictures = self.race.pictures();
        let film = Film::new(self.settings, pictures, self.sound, encoder, gpu)?;
        Ok(Box::new(With { film, made }))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, channel};

    use tmds_video::series::Folder;

    use super::*;

    /// A finished film, or what belongs to it.
    #[derive(Debug)]
    pub struct Made {
        pub path: PathBuf,
        why: Option<String>,
    }

    fn name(path: &Path) -> String {
        path.file_name()
            .map_or_else(|| "The file".into(), |n| n.to_string_lossy().into_owned())
    }

    impl Parts<'_> {
        pub fn pictures(self, to: To) -> Result<Box<dyn Goes>, Error> {
            let To::Path { path, .. } = to else {
                return Err(Error::Source("nobody has said where it goes".into()));
            };
            let shelf = Folder::new(&path)?;
            let series = Series::new(self.settings, shelf);
            self.with(series, move |_| Made {
                path: path.clone(),
                why: None,
            })
        }

        #[cfg(windows)]
        pub fn video(self, _: &Found, to: To) -> Result<Box<dyn Goes>, Error> {
            use tmds_video::media_foundation::MediaFoundation;
            let To::Path { path, overwrite } = to else {
                return Err(Error::Source("nobody has said where it goes".into()));
            };
            let encoder = MediaFoundation::new(self.settings, &path, overwrite)?;
            self.with(encoder, |saved| Made {
                path: saved.path,
                why: saved.why,
            })
        }

        #[cfg(not(windows))]
        pub fn video(self, _: &Found, _: To) -> Result<Box<dyn Goes>, Error> {
            Err(Error::NoEncoder("not on this system yet".into()))
        }
    }

    impl Made {
        /// Without the folders, which can hold the person's name.
        pub fn words(&self) -> String {
            let saved = format!("Saved as {}.", name(&self.path));
            match &self.why {
                Some(why) => why.clone(),
                None => saved,
            }
        }

        /// The sound beside a film, under the same name. What is there already stays.
        pub fn with_sound(&self, file: Vec<u8>) -> Result<Self, Error> {
            use std::io::Write as _;
            let mut n = 1;
            loop {
                let stem = self.path.file_stem().unwrap_or_default();
                let mut new = stem.to_owned();
                if n > 1 {
                    new.push(format!(" {n}"));
                }
                new.push(".wav");
                let path = self.path.with_file_name(new);
                match std::fs::File::create_new(&path) {
                    Ok(mut f) => {
                        if let Err(e) = f.write_all(&file).and_then(|()| f.sync_all()) {
                            drop(f);
                            let _ = std::fs::remove_file(&path);
                            return Err(e.into());
                        }
                        return Ok(Self { path, why: None });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                    Err(e) => return Err(e.into()),
                }
            }
        }

        #[cfg(windows)]
        pub fn left_beside_it(&self) -> Vec<tmds_video::working::Leftover> {
            let folder = self.path.parent().map(tmds_video::working::leftovers);
            let mut all = folder.and_then(Result::ok).unwrap_or_default();
            // A whole film is somebody's.
            all.retain(|l| !l.is_film);
            all
        }

        pub fn button(&self, ui: &mut egui::Ui, is_first: bool) {
            // One is enough: the others are beside it.
            let can = cfg!(any(windows, target_os = "macos")) && is_first;
            if can && button_here(ui, "Show in folder", "") {
                show(&self.path);
            }
        }
    }

    /// Opens the folder with the file chosen in it.
    fn show(path: &Path) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // Explorer reads its line in its own way: the path in quotes behind the comma. A file's name cannot have quotes.
            let line = format!("/select,\"{}\"", path.display());
            let _ = std::process::Command::new("explorer.exe")
                .raw_arg(line)
                .spawn();
        }
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = path;
    }

    /// Asks on a thread of its own where the film goes, so that the app goes on. `place`: opens the dialog; in tests it is the answer.
    #[cfg(not(test))]
    pub fn ask_for(
        ctx: &egui::Context,
        place: fn(&str) -> Option<PathBuf>,
        name: String,
    ) -> Receiver<Option<PathBuf>> {
        let (to, answer) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = to.send(place(&name));
            ctx.request_repaint();
        });
        answer
    }

    #[cfg(test)]
    pub fn ask_for(
        _: &egui::Context,
        place: Option<PathBuf>,
        _: String,
    ) -> Receiver<Option<PathBuf>> {
        let (to, answer) = channel();
        to.send(place).expect("somebody waits");
        answer
    }

    /// `name` with an ending asks for a file; without one for a folder, in which a new one is made.
    #[cfg(not(test))]
    pub fn ask(name: &str) -> Option<PathBuf> {
        if name.ends_with(".mp4") {
            let dialog = rfd::FileDialog::new().set_file_name(name);
            return dialog.add_filter("Video", &["mp4"]).save_file();
        }
        let folder = rfd::FileDialog::new().pick_folder()?;
        let free = |n: u32| match n {
            1 => folder.join(name),
            n => folder.join(format!("{name} {n}")),
        };
        (1..1000).map(free).find(|p| !p.exists())
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub use native::ask;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Made, ask_for};

#[cfg(target_arch = "wasm32")]
mod in_a_browser {
    use tmds_video::web::{Web, Zipped};
    use web_sys::Blob;

    use super::*;
    use crate::save::Download;

    /// A finished film, or what belongs to it. The browser keeps it for as long as this lives.
    pub struct Made {
        name: String,
        what: &'static str,
        /// Why it could not be handed over.
        held: Result<Download, String>,
        /// A browser takes one file by itself. For the next one somebody has to click.
        has_begun: Cell<bool>,
    }

    impl Made {
        fn new(name: String, what: &'static str, blob: &Blob, begins: bool) -> Self {
            let held = Download::new(&name, blob);
            let begun = begins.then(|| held.as_ref().is_ok_and(|d| d.begin().is_ok()));
            Self {
                name,
                what,
                held,
                has_begun: Cell::new(begun == Some(true)),
            }
        }

        pub fn words(&self) -> String {
            match &self.held {
                Ok(_) if self.has_begun.get() => {
                    let name = &self.name;
                    format!("Your browser is downloading {name}. Check that it arrived.")
                }
                Ok(_) => format!("{} is ready.", self.what),
                Err(e) => format!("The browser did not take {}: {e}", self.name),
            }
        }

        pub fn with_sound(&self, file: Vec<u8>) -> Result<Self, Error> {
            let name = self.name.replace(".mp4", ".wav");
            let blob = crate::save::blob(&file, "audio/wav").map_err(Error::Encoder)?;
            Ok(Self::new(name, "The sound", &blob, false))
        }

        pub fn button(&self, ui: &mut egui::Ui, is_first: bool) {
            let Ok(held) = &self.held else { return };
            let text = match (is_first, self.has_begun.get()) {
                (true, _) => "Download it again",
                (false, _) => "Download the sound",
            };
            if button_here(ui, text, "") && held.begin().is_ok() {
                self.has_begun.set(true);
            }
        }
    }

    impl Parts<'_> {
        pub fn pictures(self, to: To) -> Result<Box<dyn Goes>, Error> {
            let To::Ask(name) = to;
            let series = Series::new(self.settings, Zipped::default());
            let name = format!("{name}.zip");
            self.with(series, move |b| {
                Made::new(name.clone(), "The file", &b, true)
            })
        }

        pub fn video(self, found: &Found, to: To) -> Result<Box<dyn Goes>, Error> {
            let To::Ask(name) = to;
            let encoder = Web::new(self.settings, found)?;
            self.with(encoder, move |b| {
                Made::new(name.clone(), "The video", &b, true)
            })
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use in_a_browser::Made;
