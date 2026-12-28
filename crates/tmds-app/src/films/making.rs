//! A film on its way: which encoder takes it, where it goes, and the sound beside it where it has to be silent.

#[cfg(target_arch = "wasm32")]
use std::cell::Cell;

use eframe::egui;
use tmds_video::series::{Series, Wav};
use tmds_video::{Cancel, Encoder, Error, Film, Progress, Settings, Turn};
use web_time::{Duration, Instant};

use super::offers::{Found, in_short};
use super::{Order, To, progress, sentence};
use crate::tracks::film::{Pictures, RaceFilm, Sound};
use crate::widgets::button_here;

/// So often a film whose encoder stands still ([`Error::Stuck`]) is made again by itself, from the beginning.
const AGAIN: u8 = 1;
/// So long the second try waits at most until the files of the first are gone. A drive that has gone may never answer; then the second one says so itself.
#[cfg(not(target_arch = "wasm32"))]
const FILES: Duration = Duration::from_secs(60);

/// A film with any encoder.
trait Goes {
    fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<Made>, Error>;
    fn progress(&self) -> Progress;
    fn cancel(&self) -> Cancel;
    #[cfg(not(target_arch = "wasm32"))]
    fn quiet(&self) -> Duration;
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

    #[cfg(not(target_arch = "wasm32"))]
    fn quiet(&self) -> Duration {
        self.film.quiet()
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
    /// Whether the film has its sound in it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub is_heard: bool,
}

/// How long a film will still take. Only the time counts in which it was worked on: it waits while somebody drives.
#[derive(Default)]
struct Pace {
    last: Option<Duration>,
    worked: Duration,
    /// How long it had been worked on when the first picture was there, and how many there were.
    first: Option<(Duration, u64)>,
}

impl Pace {
    /// A turn is counted for this long at most.
    const LONGEST_TURN: Duration = Duration::from_secs(1);

    /// Once in every turn. `now`: since any beginning.
    fn turn(&mut self, now: Duration, pictures: u64) {
        let since = self.last.map_or(Duration::ZERO, |l| now.saturating_sub(l));
        self.last = Some(now);
        self.worked += since.min(Self::LONGEST_TURN);
        if pictures > 0 {
            self.first.get_or_insert((self.worked, pictures));
        }
    }

    /// `None`: it is anybody's guess yet.
    fn left(&self, pictures: u64, of: u64) -> Option<Duration> {
        let (since, was) = self.first?;
        let (done, took) = (pictures.saturating_sub(was), self.worked - since);
        let is_known = took > Duration::from_secs(2) && done > 0;
        is_known.then(|| took.mul_f64(of.saturating_sub(pictures) as f64 / done as f64))
    }
}

/// All that a film is made of. It is a copy of what was chosen, so a second try is the same film, whatever is on the screen by then.
struct Recipe {
    race: RaceFilm,
    settings: Settings,
    found: Option<Found>,
    to: To,
}

impl Recipe {
    fn film(&self) -> Result<Box<dyn Goes>, Error> {
        let sound = || self.race.sound(self.settings.clock());
        let sound = self.settings.sound.then(sound).transpose();
        let film = Parts {
            sound: sound.map_err(Error::Source)?,
            race: &self.race,
            settings: &self.settings,
        };
        let to = self.to.clone();
        match &self.found {
            None => film.pictures(to),
            Some(found) => film.video(found, to),
        }
    }
}

pub struct Making {
    film: Box<dyn Goes>,
    recipe: Recipe,
    /// 1, or 2 while it is made again.
    attempt: u8,
    /// The encoder has stood still, and the next try has not begun. Since when: what the last one has written may need gigabytes, and goes first.
    between: Option<Instant>,
    /// The film, once it is there and only its sound is not.
    made: Option<Made>,
    beside: Option<Beside>,
    is_heard: bool,
    /// That sound on its way to the disk.
    writing: Option<Writing>,
    cancel: Cancel,
    since: Instant,
    pace: Pace,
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
        let beside = if can_be_heard && !settings.sound {
            let wav = Wav::new(&settings.clock());
            let sound = race.sound(settings.clock()).map_err(Error::Source)?;
            Some(Beside { wav, sound })
        } else {
            None
        };
        let is_heard = settings.sound;
        let recipe = Recipe {
            race,
            settings,
            found,
            to,
        };
        let film = recipe.film()?;
        Ok(Self {
            cancel: film.cancel(),
            film,
            recipe,
            attempt: 1,
            between: None,
            made: None,
            beside,
            is_heard,
            writing: None,
            since: Instant::now(),
            pace: Pace::default(),
        })
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<Finished>, Error> {
        if let Some(since) = self.between {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !is_cleared_away(since) {
                return Ok(Turn::Waiting);
            }
            self.begin_again()?;
        }
        if self.made.is_none() {
            let turn = match self.film.go(more) {
                Err(Error::Stuck) if self.attempt <= AGAIN => {
                    log::info!("the video encoder stood still: the video is made again");
                    self.attempt += 1;
                    self.between = Some(Instant::now());
                    return Ok(Turn::Waiting);
                }
                turn => turn?,
            };
            let pictures = self.film.progress().pictures;
            self.pace.turn(self.since.elapsed(), pictures);
            match turn {
                Turn::Working => return Ok(Turn::Working),
                Turn::Waiting => return Ok(Turn::Waiting),
                Turn::Done(m) => self.made = Some(m),
            }
        }
        let sound = match self.sound_beside(more) {
            Ok(None) if self.writing.is_some() => return Ok(Turn::Waiting),
            Ok(None) if self.beside.is_some() => return Ok(Turn::Working),
            sound => sound.transpose(),
        };
        let mut made: Vec<Made> = self.made.take().into_iter().collect();
        let mut trouble = None;
        match sound {
            None => {}
            Some(Ok(sound)) => made.push(sound),
            Some(Err(Error::Cancelled)) => trouble = Some("Its sound was not saved.".into()),
            Some(Err(e)) => {
                log::info!("no sound beside a video: {e:?}");
                let why = sentence(&e.to_string());
                trouble = Some(format!("Its sound could not be saved. {why}"));
            }
        }
        Ok(Turn::Done(Finished {
            made,
            trouble,
            is_heard: self.is_heard,
        }))
    }

    /// From the first picture on, after an encoder that has stood still.
    fn begin_again(&mut self) -> Result<(), Error> {
        self.between = None;
        self.recipe.race.again();
        self.film = self.recipe.film()?;
        self.cancel = self.film.cancel();
        // How fast the first try was says nothing.
        self.pace = Pace::default();
        Ok(())
    }

    /// Which try this is, from 1 on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attempt(&self) -> u8 {
        self.attempt
    }

    /// Goes on with the sound that is a file of its own. `None`: it is not there yet, or there is none.
    fn sound_beside(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Option<Made>, Error> {
        if let Some(w) = &mut self.writing {
            return w.poll();
        }
        let (Some(b), Some(film)) = (&mut self.beside, &self.made) else {
            return Ok(None);
        };
        // Whoever cancels now has the film.
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if let Some(file) = b.wav.go(&mut b.sound, more)? {
            self.writing = Some(film.with_sound(file)?);
        }
        Ok(None)
    }

    /// Whether the film is there, and only its sound is still being saved.
    pub fn has_the_film(&self) -> bool {
        self.made.is_some()
    }

    /// How many of its pictures there are, and of how many.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn pictures(&self) -> (u64, u64) {
        let p = self.film.progress();
        // What the try before had is gone.
        (
            if self.between.is_some() {
                0
            } else {
                p.pictures
            },
            p.of,
        )
    }

    pub fn words(&self) -> String {
        if self.made.is_some() {
            return "The video is saved. Saving its sound as a file of its own".into();
        }
        let again = "The video encoder stood still. Making it again.";
        if self.between.is_some() {
            return again.into();
        }
        let p = self.film.progress();
        let now = progress(&p, self.pace.left(p.pictures, p.of));
        match self.attempt {
            1 => now,
            _ => format!("{again} {now}"),
        }
    }

    /// For how long nothing has gone on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn quiet(&self) -> Duration {
        self.between
            .map_or_else(|| self.film.quiet(), |since| since.elapsed())
    }

    /// How far it is: other words after every step.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn step(&self) -> String {
        let Progress {
            stage, pictures, ..
        } = self.film.progress();
        let (made, writing) = (self.made.is_some(), self.writing.is_some());
        let attempt = self.attempt;
        if self.between.is_some() {
            return format!("before try {attempt}");
        }
        format!("{stage:?} {pictures}, film {made}, its sound {writing}, in try {attempt}")
    }

    pub fn warning(&self) -> Option<String> {
        if self.between.is_some() {
            return None;
        }
        self.film.progress().warning
    }
}

/// Whether what a try has left is gone, or nobody waits for that any longer. A browser has it in its memory and has let go of it already.
fn is_cleared_away(since: Instant) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return tmds_video::beside::wait_for_all(Duration::ZERO) || since.elapsed() >= FILES;
    #[cfg(target_arch = "wasm32")]
    {
        let _ = since;
        true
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
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let (encoder, time) = still::Still::new(encoder);
        let film = Film::new(self.settings, pictures, self.sound, encoder, gpu)?;
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let film = match time {
            Some(time) => film.with_time(time),
            None => film,
        };
        Ok(Box::new(With { film, made }))
    }
}

/// For tests: encoders that stand still.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub mod still {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use tmds_video::{Encoder, Error, Pixels};

    thread_local! {
        static NEXT: RefCell<VecDeque<Option<u64>>> = const { RefCell::new(VecDeque::new()) };
    }

    /// The next films of this thread, one after the other: their encoders stand still after so many pictures, or not at all. Later ones do not.
    pub fn stand_still(after: &[Option<u64>]) {
        NEXT.with(|n| *n.borrow_mut() = after.iter().copied().collect());
    }

    /// An encoder that takes nothing more from some picture on, and says nothing. What it has written so far is there.
    pub struct Still<E> {
        encoder: E,
        after: u64,
        given: u64,
        /// Seconds that have gone by while it stood still: one with every look at the clock.
        seconds: Arc<AtomicU64>,
    }

    type Time = Box<dyn Fn() -> Duration + Send>;

    impl<E> Still<E> {
        /// And the clock for its film, if it will stand still: nobody waits for two minutes here.
        pub fn new(encoder: E) -> (Self, Option<Time>) {
            let after = NEXT.with(|n| n.borrow_mut().pop_front()).flatten();
            let seconds = Arc::<AtomicU64>::default();
            let clock = Arc::clone(&seconds);
            let time = move || match clock.load(Ordering::Relaxed) {
                0 => Duration::ZERO,
                _ => Duration::from_secs(clock.fetch_add(1, Ordering::Relaxed)),
            };
            let new = Self {
                encoder,
                after: after.unwrap_or(u64::MAX),
                given: 0,
                seconds,
            };
            (new, after.map(|_| Box::new(time) as Time))
        }

        fn is_still(&self) -> bool {
            self.given >= self.after
        }
    }

    impl<E: Encoder> Encoder for Still<E> {
        type Made = E::Made;

        fn pixels(&self) -> Pixels {
            self.encoder.pixels()
        }
        fn wants_picture(&self) -> bool {
            !self.is_still() && self.encoder.wants_picture()
        }
        fn wants_sound(&self) -> bool {
            !self.is_still() && self.encoder.wants_sound()
        }
        fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
            self.given += 1;
            if self.is_still() {
                self.seconds.store(1, Ordering::Relaxed);
            }
            self.encoder.picture(number, pixels)
        }
        fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
            self.encoder.sound(samples)
        }
        fn end_of_pictures(&mut self) -> Result<(), Error> {
            self.encoder.end_of_pictures()
        }
        fn end_of_sound(&mut self) -> Result<(), Error> {
            self.encoder.end_of_sound()
        }
        fn poll(&mut self) -> Result<Option<E::Made>, Error> {
            if self.is_still() {
                return Ok(None);
            }
            self.encoder.poll()
        }
        fn can_stop(&mut self) -> bool {
            self.encoder.can_stop()
        }
        fn stop(&mut self) {
            self.encoder.stop();
        }
        fn saving(&self) -> Option<(u64, u64)> {
            self.encoder.saving()
        }
        fn pulse(&self) -> u64 {
            if self.is_still() {
                0
            } else {
                self.encoder.pulse()
            }
        }
        fn is_encoding(&self) -> bool {
            self.is_still() || self.encoder.is_encoding()
        }
        fn warning(&self) -> Option<String> {
            self.encoder.warning()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, TryRecvError, channel};

    use tmds_video::IfThere;
    use tmds_video::beside::beside;
    use tmds_video::series::Folder;

    use super::super::is_mp4;
    use super::*;

    /// A place that somebody has chosen, and what is to happen if something is there.
    pub type Chosen = (PathBuf, IfThere);

    /// The dialog has asked about a file that was there when it was answered, and about no other. A file that comes later, or that is only met because the ending
    /// was missing, stays.
    pub fn chosen(path: PathBuf, is_video: bool) -> Chosen {
        if is_video && !is_mp4(&path) {
            let mut name = path.into_os_string();
            name.push(".mp4");
            return (name.into(), IfThere::TakeNext);
        }
        let if_there = if is_video && path.exists() {
            IfThere::Replace
        } else {
            IfThere::TakeNext
        };
        (path, if_there)
    }

    /// A sound on its way to the disk, on a thread of its own.
    pub struct Writing(Receiver<Result<Made, Error>>);

    impl Writing {
        pub fn poll(&mut self) -> Result<Option<Made>, Error> {
            match self.0.try_recv() {
                Ok(done) => done.map(Some),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => {
                    Err(Error::Encoder("the file could not be looked after".into()))
                }
            }
        }
    }

    /// Under the film's name. What is there already stays, and nothing half done has such a name.
    #[cfg(windows)]
    fn write_beside(film: &Path, file: &[u8]) -> Result<Made, Error> {
        let saved = tmds_video::working::save_sound(film, file)?;
        Ok(Made::new(saved.path, None, Some(saved.bytes)))
    }

    /// Where there is no video there is none without its sound.
    #[cfg(not(windows))]
    fn write_beside(_: &Path, _: &[u8]) -> Result<Made, Error> {
        Err(Error::NoEncoder("not on this system yet".into()))
    }

    /// Whoever has said yes to replacing a file has said it to a name, and not to losing a game.
    #[cfg(windows)]
    fn may_be_replaced(path: &Path) -> Result<(), Error> {
        use std::io::{Error as IoError, ErrorKind};
        tmds_rpc::never_over(path, &[])
            .map_err(|why| IoError::new(ErrorKind::AlreadyExists, why.to_string()).into())
    }

    #[cfg(all(test, windows))]
    #[test]
    fn a_video_does_not_replace_a_save() {
        let path = std::env::temp_dir().join(format!("tmds-app-save-{}.mp4", std::process::id()));
        std::fs::write(&path, [0xff; 0x10000]).expect("a file");
        let e = may_be_replaced(&path).expect_err("a save");
        assert_eq!(
            e.to_string(),
            "The video could not be written: a save is there, and a save is never written over"
        );
        std::fs::write(&path, "an old video").expect("a file");
        may_be_replaced(&path).expect("harmless");
        std::fs::remove_file(&path).expect("removes");
    }

    /// A finished film, or what belongs to it.
    #[derive(Debug)]
    pub struct Made {
        pub path: PathBuf,
        /// Why it has another name than the one that was asked for.
        why: Option<String>,
        /// In bytes. Nobody has counted those of a folder.
        size: Option<u64>,
        /// What an earlier film has left in the same folder.
        #[cfg(windows)]
        pub left: Vec<tmds_video::working::Leftover>,
        /// For tests: as in a browser, where somebody still has to download it.
        #[cfg(test)]
        pub waits: bool,
    }

    fn name(path: &Path) -> String {
        path.file_name()
            .map_or_else(|| "The file".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The person has chosen it some time ago. Since then it can have become another one under the same name.
    #[cfg(windows)]
    fn is_still_that_folder(folder: &tmds_rpc::VideosFolder) -> Result<(), Error> {
        use tmds_rpc::NotThatFolder;
        folder.check().map_err(|why| match why {
            NotThatFolder::Gone => std::io::Error::from(std::io::ErrorKind::NotFound).into(),
            NotThatFolder::Another => Error::Place(
                "under the name of the folder for videos there is another one now. Ask the person to choose it again, under Programs and AI in the app"
                    .into(),
            ),
        })
    }

    impl Parts<'_> {
        pub fn pictures(self, to: To) -> Result<Box<dyn Goes>, Error> {
            let To::Path { path, .. } = to else {
                return Err(Error::Source("nobody has said where it goes".into()));
            };
            let shelf = Folder::new(&path)?;
            let series = Series::new(self.settings, shelf);
            self.with(series, |path| Made::new(path, None, None))
        }

        #[cfg(windows)]
        pub fn video(self, _: &Found, to: To) -> Result<Box<dyn Goes>, Error> {
            use tmds_video::media_foundation::MediaFoundation;
            let To::Path {
                path,
                if_there,
                folder,
            } = to
            else {
                return Err(Error::Source("nobody has said where it goes".into()));
            };
            if if_there == IfThere::Replace {
                may_be_replaced(&path)?;
            }
            let look = move || folder.as_ref().map_or(Ok(()), is_still_that_folder);
            let encoder = MediaFoundation::after(self.settings, &path, if_there, look)?;
            self.with(encoder, |s| Made {
                left: s.left,
                ..Made::new(s.path, s.why, Some(s.bytes))
            })
        }

        #[cfg(not(windows))]
        pub fn video(self, _: &Found, _: To) -> Result<Box<dyn Goes>, Error> {
            Err(Error::NoEncoder("not on this system yet".into()))
        }
    }

    impl Made {
        pub fn new(path: PathBuf, why: Option<String>, size: Option<u64>) -> Self {
            Self {
                path,
                why,
                size,
                #[cfg(windows)]
                left: Vec::new(),
                #[cfg(test)]
                waits: false,
            }
        }

        pub fn file(&self) -> tmds_session::FilmFile {
            tmds_session::FilmFile {
                path: self.path.clone(),
                size: self.size,
            }
        }

        pub fn elsewhere(&self) -> Option<&str> {
            self.why.as_deref()
        }

        /// Without the folders, which can hold the person's name.
        pub fn words(&self) -> String {
            let saved = format!("Saved as {}.", name(&self.path));
            match &self.why {
                Some(why) => why.clone(),
                None => saved,
            }
        }

        /// The sound beside a film, under the same name.
        pub fn with_sound(&self, file: Vec<u8>) -> Result<Writing, Error> {
            let film = self.path.clone();
            Ok(Writing(beside(move || write_beside(&film, &file))?))
        }

        /// Everything is on the disk.
        #[cfg(not(test))]
        #[expect(clippy::unused_self)]
        pub fn waits(&self) -> bool {
            false
        }

        #[cfg(test)]
        pub fn waits(&self) -> bool {
            self.waits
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
    ) -> Receiver<Option<Chosen>> {
        let (to, answer) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let place = place(&name);
            let _ = to.send(place.map(|p| chosen(p, is_mp4(name.as_ref()))));
            ctx.request_repaint();
        });
        answer
    }

    #[cfg(test)]
    pub fn ask_for(
        _: &egui::Context,
        place: Option<PathBuf>,
        name: String,
    ) -> Receiver<Option<Chosen>> {
        let (to, answer) = channel();
        to.send(place.map(|p| chosen(p, is_mp4(name.as_ref()))))
            .expect("somebody waits");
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
pub use native::{Chosen, Made, Writing, ask_for};

#[cfg(target_arch = "wasm32")]
mod in_a_browser {
    use tmds_video::web::{Web, Zipped};
    use web_sys::Blob;

    use super::*;
    use crate::save::Download;

    const SOUND: &str = "The sound";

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
            if let Err(e) = &held {
                log::warn!("no download: {e}");
            }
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
                Err(_) => format!("The browser did not take {}.", self.name),
            }
        }

        /// Nobody has downloaded it yet.
        pub fn waits(&self) -> bool {
            self.held.is_ok() && !self.has_begun.get()
        }

        pub fn with_sound(&self, file: Vec<u8>) -> Result<Writing, Error> {
            let name = self.name.replace(".mp4", ".wav");
            let blob = crate::save::blob(&file, "audio/wav").map_err(Error::Encoder)?;
            Ok(Writing(Some(Self::new(name, SOUND, &blob, false))))
        }

        pub fn button(&self, ui: &mut egui::Ui, _: bool) {
            let Ok(held) = &self.held else { return };
            let text = match self.what {
                SOUND => "Download the sound",
                _ => "Download it again",
            };
            if button_here(ui, text, "") && held.begin().is_ok() {
                self.has_begun.set(true);
            }
        }
    }

    /// A sound that is there at once.
    pub struct Writing(Option<Made>);

    impl Writing {
        pub fn poll(&mut self) -> Result<Option<Made>, Error> {
            Ok(self.0.take())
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
pub use in_a_browser::{Made, Writing};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use tmds_video::IfThere;

    use super::native::chosen;
    use super::*;

    /// Whoever drives for a minute in between waits no longer for it.
    #[test]
    fn a_pause_is_no_part_of_the_time_that_is_left() {
        let seconds = Duration::from_secs_f64;
        let mut p = Pace::default();
        let mut now = 100.0;
        // 100 pictures a second.
        for n in 0..=300 {
            p.turn(seconds(now), n);
            now += 0.01;
        }
        let before = p.left(300, 1300).expect("known");
        assert!((9.9..10.1).contains(&before.as_secs_f64()), "{before:?}");
        now += 60.0;
        for n in 301..=600 {
            p.turn(seconds(now), n);
            now += 0.01;
        }
        // The pause counts for a second, and not for 60.
        let after = p.left(600, 1300).expect("known");
        assert!((6.9..9.5).contains(&after.as_secs_f64()), "{after:?}");
        assert_eq!(Pace::default().left(0, 10), None);
    }

    #[test]
    fn only_a_file_that_somebody_was_asked_about_is_replaced() {
        let folder = std::env::temp_dir().join(format!("tmds-app-chosen-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        for there in ["race.MP4", "notes.txt", "notes.txt.mp4", "race.mp4.mp4"] {
            std::fs::write(folder.join(there), b"mine").expect("a file");
        }
        let of = |name: &str| {
            let (path, if_there) = chosen(folder.join(name), true);
            let name = path.file_name().expect("a name").display().to_string();
            (name, if_there)
        };
        assert_eq!(of("race.MP4"), ("race.MP4".into(), IfThere::Replace));
        assert_eq!(of("new.mp4"), ("new.mp4".into(), IfThere::TakeNext));
        // They were asked about the notes, and those stay in any case.
        let notes = ("notes.txt.mp4".into(), IfThere::TakeNext);
        assert_eq!(of("notes.txt"), notes);
        assert_eq!(of("other"), ("other.mp4".into(), IfThere::TakeNext));
        std::fs::remove_dir_all(&folder).expect("removes");
    }
}
