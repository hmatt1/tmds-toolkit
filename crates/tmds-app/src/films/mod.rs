//! Films of the race that are made while the app goes on (`docs/studio/video.md`, part 2). The race is a copy of what was on the screen
//! ([`crate::tracks::film`]); the encoder is the system's or the browser's (`tmds-video`).
//!
//! [`Films::turn`] runs before every pass of the UI, for about 10 ms. So the app can be used meanwhile, on the web as on the desktop. While somebody
//! drives, the film waits: that needs the computer. It goes on while their race is paused or over.

#[cfg(not(target_arch = "wasm32"))]
pub mod command;
mod making;
mod offers;

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui;
use tmds_session::{Driving, Error, JobId, Kind, State};
#[cfg(not(target_arch = "wasm32"))]
use tmds_video::IfThere;
use tmds_video::{Offer, Quality, Ratio, Settings, Stage, Turn};
use web_time::{Duration, Instant};

use crate::host::Host;
use crate::tracks::film::{FilmOrder, RaceFilm, Shown};
use crate::widgets::button_here;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub use making::still::stand_still;
use making::{Finished, Made, Making};
use offers::Offers;

/// What a turn takes between two pictures of the window. One that is hidden has about ten turns a second, and nothing else to do.
const SEEN: Duration = Duration::from_millis(10);
#[cfg(not(target_arch = "wasm32"))]
const HIDDEN: Duration = Duration::from_millis(90);
/// The race goes on for so many steps after the finish: a second and a half.
const AFTER_THE_FINISH: f64 = 90.0;
/// The longest side: the pictures of the app are not larger either.
const LONGEST: u32 = 4096;

/// What somebody has chosen for a film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// The first step, and the one after the last.
    pub from: i64,
    pub to: i64,
    /// Whether the game's countdown is in it. A ghost with a head start is before step 0 without one.
    pub countdown: bool,
    pub size: (u32, u32),
    pub rate: Ratio,
    pub quality: Quality,
    pub speed: Ratio,
    pub sound: bool,
    /// Whether the game's music is in that sound.
    pub music: bool,
    pub shown: Shown,
    /// Numbered pictures and the sound as a file, and no .mp4.
    pub as_pictures: bool,
}

impl Order {
    pub fn settings(&self) -> Settings {
        Settings {
            size: self.size,
            rate: self.rate,
            quality: self.quality,
            from_step: self.from,
            to_step: self.to,
            speed: self.speed,
            sound: self.sound,
        }
    }

    fn film(&self) -> FilmOrder {
        FilmOrder {
            size: self.size,
            rate: self.rate,
            countdown: self.countdown,
            shown: self.shown,
            music: self.music,
        }
    }

    /// # Errors
    /// What cannot be, before anything is asked of an encoder.
    pub fn check(&self) -> Result<(), Error> {
        let (w, h) = self.size;
        if w.max(h) > LONGEST {
            let text = format!("a video can have {LONGEST} pixels on its longer side at most");
            return Err(Error::invalid(text).with("field", "size_px"));
        }
        let settings = Settings {
            sound: self.sound && self.settings().can_be_heard(),
            ..self.settings()
        };
        let checked = if self.as_pictures {
            settings.check_pictures()
        } else {
            let checked = settings.check();
            #[cfg(target_arch = "wasm32")]
            let checked = checked.and_then(|()| tmds_video::web::not_too_big(&settings));
            checked
        };
        checked.map_err(|e| match e {
            tmds_video::Error::Invalid { field, why } => Error::invalid(why).with("field", field),
            e => Error::new(Kind::Failed, e.to_string()),
        })
    }
}

/// Where a race can be filmed: its first step, a moment after the followed ghost has finished, and its end. The ends are excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ends {
    pub start: i64,
    pub finish: i64,
    pub end: i64,
}

impl Ends {
    pub fn of(s: &State) -> Self {
        let end = s.end().floor() as i64 + 1;
        let finish = s.focus().and_then(|(key, d)| {
            let split = d.splits.last().filter(|_| d.time_raw().is_some())?;
            let offset = s.race.as_ref()?.entry(key)?.offset;
            Some((d.tick_of(split) + f64::from(offset) + AFTER_THE_FINISH).floor() as i64)
        });
        let start = s.race.as_ref().map_or(0.0, |r| {
            // With or without the countdown on the visitor's own timeline.
            r.on(&s.doc)
                .map(|e| f64::from(e.offset))
                .fold(0.0, f64::min)
        });
        Self {
            start: start.floor() as i64,
            finish: finish.unwrap_or(end).min(end),
            end,
        }
    }

    /// The first step there can be: with the countdown before the race.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn first(&self) -> i64 {
        self.start.min(-tmds_session::COUNTDOWN)
    }
}

/// Where a film goes.
#[derive(Clone, Debug)]
pub enum To {
    /// Somebody is asked for the place; in a browser it is a download. The name is without an ending.
    Ask(String),
    #[cfg(not(target_arch = "wasm32"))]
    Path {
        path: std::path::PathBuf,
        // Elsewhere there are only numbered pictures so far, which never replace anything.
        #[cfg_attr(not(windows), allow(dead_code))]
        if_there: IfThere,
        /// Whose folder it is in, if that has to be looked at once more before anything is written: the one for programs.
        #[cfg_attr(not(windows), allow(dead_code))]
        folder: Option<tmds_rpc::VideosFolder>,
    },
}

/// There is one at a time.
pub fn busy() -> Error {
    let text = "a video is being saved already: wait for it, or cancel it";
    Error::new(Kind::Busy, text).with("why", "video")
}

/// Whether a file is called like a video.
#[cfg(not(target_arch = "wasm32"))]
fn is_mp4(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Saved,
    Cancelled,
    Failed,
}

/// For whom a film is.
#[derive(Clone, Debug, Default)]
pub struct Whose {
    /// Of whoever has asked for it by a command.
    pub job: Option<JobId>,
    /// The name of a program that works in the app. `None`: the person.
    pub program: Option<String>,
    /// The person has cancelled it.
    pub is_stopped: bool,
}

impl Whose {
    /// Of whoever has asked for it by a command.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn of(job: JobId, program: Option<String>) -> Self {
        Self {
            job: Some(job),
            program,
            is_stopped: false,
        }
    }

    fn stopped(self) -> Self {
        Self {
            is_stopped: true,
            ..self
        }
    }

    /// Nothing comes of it: whoever has asked for it is told why.
    fn has_failed(&self, host: &Host, e: &tmds_video::Error) {
        let Some(job) = self.job else { return };
        let mut session = host.shell().session();
        #[cfg(not(target_arch = "wasm32"))]
        let e = match e {
            tmds_video::Error::Cancelled => cancelled(if self.is_stopped {
                Some(tmds_session::OffBy::Person)
            } else {
                session.called_off_by(job)
            }),
            e => as_command_error(e),
        };
        #[cfg(target_arch = "wasm32")]
        let e = as_command_error(e);
        session.end_job(job, Err(e));
    }

    /// What holds it back, or that nothing does any more.
    #[cfg(not(target_arch = "wasm32"))]
    fn waits(&self, host: &Host, what_for: Option<&'static str>) {
        if let Some(job) = self.job {
            host.shell().session().film_waits(job, what_for);
        }
    }

    /// A program's is called by its name wherever the person reads of it.
    fn words(&self, text: String) -> String {
        match &self.program {
            Some(name) => format!("{name}: {text}"),
            None => text,
        }
    }
}

/// What became of the last film.
struct Told {
    is_programs: bool,
    text: String,
    end: End,
    made: Vec<Made>,
    #[cfg(windows)]
    left: Vec<tmds_video::working::Leftover>,
}

struct Wanted {
    race: RaceFilm,
    order: Order,
    whose: Whose,
}

/// The film that is being made.
struct Current {
    making: Making,
    whose: Whose,
}

/// A program's film that has been put aside: the person's comes first.
enum Aside {
    Wanted(Wanted, To),
    Making(Box<Current>),
}

impl Aside {
    fn whose(&self) -> &Whose {
        match self {
            Self::Wanted(w, _) => &w.whose,
            Self::Making(c) => &c.whose,
        }
    }
}

#[derive(Default)]
struct Inner {
    offers: Offers,
    /// Somebody chooses a place for this one.
    #[cfg(not(target_arch = "wasm32"))]
    asking: Option<(Wanted, std::sync::mpsc::Receiver<Option<making::Chosen>>)>,
    /// One that has its place, until it is known whether it can be made.
    waiting: Option<(Wanted, To)>,
    making: Option<Current>,
    aside: Option<Aside>,
    /// Jobs of films that were called off before they had begun.
    given_up: Vec<Whose>,
    waits_for_a_drive: bool,
    /// What became of the last one, and of those before it that somebody still has to download.
    told: Vec<Told>,
    /// For tests, where no dialog opens: what somebody would choose there.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    chosen: Option<std::path::PathBuf>,
    /// For tests: tracks are still being built.
    #[cfg(all(test, windows))]
    track_is_late: bool,
    /// And so long somebody waits for one.
    #[cfg(all(test, windows))]
    patience: Option<Duration>,
}

/// The film that is being made, if there is one. The app and the view with the race have the same.
#[derive(Clone, Default)]
pub struct Films(Rc<RefCell<Inner>>);

impl Films {
    /// Whether one is being made, or about to be.
    pub fn is_busy(&self) -> bool {
        let s = self.0.borrow();
        #[cfg(not(target_arch = "wasm32"))]
        let asks = s.asking.is_some();
        #[cfg(target_arch = "wasm32")]
        let asks = false;
        asks || s.waiting.is_some() || s.making.is_some() || s.aside.is_some()
    }

    /// The same, but a program's does not count: it waits until the person's is done.
    pub fn is_busy_for_the_person(&self) -> bool {
        let s = self.0.borrow();
        let is_theirs = |w: Option<&Whose>| w.is_some_and(|w| w.program.is_some());
        let first = s.waiting.as_ref().map(|(w, _)| &w.whose);
        let first = first.or(s.making.as_ref().map(|c| &c.whose));
        #[cfg(not(target_arch = "wasm32"))]
        if s.asking.is_some() {
            return true;
        }
        first.is_some() && !is_theirs(first)
    }

    /// Whether something would be lost with the window or the page: a film on its way, or a file that nobody has downloaded yet.
    pub fn would_be_lost(&self) -> bool {
        self.is_busy() || self.0.borrow().told.iter().any(Told::waits)
    }

    /// What this computer can do for such a film. `None`: not known yet; it is being tried.
    pub fn offer(&self, ctx: &egui::Context, order: &Order) -> Option<Offer> {
        if order.as_pictures {
            return Some(Offer {
                video: true,
                sound: order.sound && order.settings().can_be_heard(),
                why: None,
            });
        }
        let mut s = self.0.borrow_mut();
        let found = s.offers.of(ctx, &order.settings())?;
        Some(offers::in_short(&found))
    }

    /// Begins with a film. `make`: gets its race from the view, for what was chosen.
    ///
    /// # Errors
    /// One is being made already, or this one cannot be.
    pub fn begin(
        &self,
        ctx: &egui::Context,
        order: Order,
        to: To,
        whose: Whose,
        make: impl FnOnce(&FilmOrder) -> Result<RaceFilm, Error>,
    ) -> Result<(), Error> {
        let is_busy = match whose.program {
            Some(_) => self.is_busy(),
            None => self.is_busy_for_the_person(),
        };
        if is_busy {
            return Err(busy());
        }
        order.check()?;
        // Or a command could replace any file, whatever it is.
        #[cfg(not(target_arch = "wasm32"))]
        if let To::Path { path, .. } = &to
            && !order.as_pictures
            && !is_mp4(path)
        {
            let text = "a video's name has to end in .mp4";
            return Err(Error::invalid(text).with("field", "to"));
        }
        let race = make(&order.film())?;
        let mut s = self.0.borrow_mut();
        let to = match to {
            To::Ask(name) if !order.as_pictures => To::Ask(format!("{name}.mp4")),
            to => to,
        };
        s.put_aside();
        let wanted = Wanted { race, order, whose };
        #[cfg(not(target_arch = "wasm32"))]
        if let To::Ask(name) = to {
            #[cfg(test)]
            let place = s.chosen.clone();
            #[cfg(not(test))]
            let place = making::ask;
            s.asking = Some((wanted, making::ask_for(ctx, place, name)));
            return Ok(());
        }
        s.waiting = Some((wanted, to));
        ctx.request_repaint();
        Ok(())
    }

    /// What somebody chooses in the next dialog.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn choose_next(&self, place: Option<std::path::PathBuf>) {
        self.0.borrow_mut().chosen = place;
    }

    /// No encoder works from now on.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn take_the_encoder_away(&self) {
        self.0.borrow_mut().offers.none = true;
    }

    /// Nobody knows yet what the encoder can do, or now they do.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn the_encoder_is_late(&self, yes: bool) {
        self.0.borrow_mut().offers.late = yes;
    }

    /// Every track is still being built, or now they are there.
    #[cfg(all(test, windows))]
    pub fn the_track_is_late(&self, yes: bool) {
        self.0.borrow_mut().track_is_late = yes;
    }

    /// So long a program waits for a track.
    #[cfg(all(test, windows))]
    pub fn wait_so_long(&self, most: Duration) {
        self.0.borrow_mut().patience = Some(most);
    }

    /// This computer can make no video with its sound in it.
    #[cfg(all(test, windows))]
    pub fn the_encoder_is_silent(&self) {
        self.0.borrow_mut().offers.silent = true;
    }

    /// Ends the film. Nothing of it stays.
    pub fn cancel(&self) {
        let mut s = self.0.borrow_mut();
        if let Some(c) = &mut s.making {
            c.making.cancel();
            c.whose.is_stopped = true;
        }
        // One that has not begun just does not.
        let waited = s.waiting.take().map(|(w, _)| w.whose);
        s.given_up.extend(waited.map(Whose::stopped));
    }

    /// Ends the one that was put aside.
    fn cancel_aside(&self) {
        self.0.borrow_mut().cancel_aside(true);
    }

    /// Goes on with the film. Once before every pass of the UI, and also while the window is hidden.
    pub fn turn(&self, ctx: &egui::Context, host: &Host) {
        let mut s = self.0.borrow_mut();
        s.offers.poll();
        s.end_what_is_off(host);
        s.take_up_again(host);
        s.begin_what_waits(ctx, host);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(aside) = &s.aside {
            aside.whose().waits(host, Some("video"));
        }
        let Some(Current { making, whose }) = &mut s.making else {
            return;
        };
        let drives = match &host.studio().read().drive {
            // Whoever hunts a time stays at the wheel: behind the line, or with the race paused, the car stands.
            Driving::At(w) => w.is_running(),
            other => other.is_on(),
        };
        if drives && !making.is_cancelled() {
            #[cfg(not(target_arch = "wasm32"))]
            whose.waits(host, Some("drive"));
            // The drive draws the next frame.
            s.waits_for_a_drive = true;
            return;
        }
        let start = Instant::now();
        #[cfg(not(target_arch = "wasm32"))]
        let is_hidden = crate::widgets::window_is_hidden(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        let budget = if is_hidden { HIDDEN } else { SEEN };
        #[cfg(target_arch = "wasm32")]
        let budget = SEEN;
        let mut more = || start.elapsed() < budget;
        let turn = making.go(&mut more);
        // Nobody waits for the next picture of a hidden window, and it comes late.
        #[cfg(not(target_arch = "wasm32"))]
        let turn = {
            let mut turn = turn;
            while is_hidden && matches!(turn, Ok(Turn::Waiting)) && more() {
                std::thread::sleep(Duration::from_millis(1));
                turn = making.go(&mut more);
            }
            turn
        };
        let end = match turn {
            Ok(Turn::Working | Turn::Waiting) => None,
            Ok(Turn::Done(made)) => Some(Ok(made)),
            Err(e) => Some(Err(e)),
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(job) = whose.job {
            let (done, of) = making.pictures();
            let mut session = host.shell().session();
            session.film_goes_on(job, done, of);
            session.film_is_made_again(job, making.attempt());
            drop(session);
            whose.waits(host, None);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = whose;
        s.waits_for_a_drive = false;
        ctx.request_repaint();
        if let Some(end) = end {
            s.has_ended(host, end);
        }
    }

    /// How far the film is, for tests that wait for it: other words after every step.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn step(&self) -> String {
        let s = self.0.borrow();
        match &s.making {
            Some(c) => c.making.step(),
            None => format!("asks {}, waits {}", s.asking.is_some(), s.waiting.is_some()),
        }
    }

    /// Whether there is one ([`Films::line`]).
    pub fn has_a_line(&self) -> bool {
        let s = self.0.borrow();
        s.making.is_some() || s.waiting.is_some() || s.aside.is_some() || !s.told.is_empty()
    }

    /// The lines about films at the bottom of every page. Nothing without one. The buttons come first: the words are too long for a phone.
    pub fn line(&self, ui: &mut egui::Ui) {
        let (mut cancels, mut cancels_aside) = (false, false);
        let mut s = self.0.borrow_mut();
        if let Some(Current { making, whose }) = &s.making {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                let hover = if making.has_the_film() {
                    "Stop saving the sound. The video is there, and stays."
                } else {
                    "Stop saving this video. Nothing of it stays."
                };
                cancels = button_here(ui, "Cancel", hover);
                ui.label(whose.words(if s.waits_for_a_drive {
                    "The video waits while you drive.".to_owned()
                } else {
                    making.words()
                }));
                if let Some(w) = making.warning() {
                    ui.colored_label(ui.visuals().warn_fg_color, w);
                }
                if cfg!(target_arch = "wasm32") {
                    ui.weak("Keep this tab in front.");
                }
            });
        } else if let Some((wanted, _)) = &s.waiting {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                cancels = button_here(ui, "Cancel", "Do not save this video");
                let text = "Getting ready to save the video\u{2026}".to_owned();
                ui.label(wanted.whose.words(text));
            });
        }
        if let Some(aside) = &s.aside {
            ui.horizontal_wrapped(|ui| {
                let hover = "Stop saving this video. Nothing of it stays.";
                cancels_aside = ui
                    .push_id("aside", |ui| button_here(ui, "Cancel", hover))
                    .inner;
                let text = "This video waits until yours is saved.".to_owned();
                ui.label(aside.whose().words(text));
            });
        }
        s.told.retain_mut(|t| !t.show(ui));
        drop(s);
        if cancels {
            self.cancel();
        }
        if cancels_aside {
            self.cancel_aside();
        }
    }

    /// What became of the last film, and whether something went wrong.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn told(&self) -> Option<(String, bool)> {
        let s = self.0.borrow();
        let last = s.told.last();
        last.map(|t| (t.text.clone(), t.end == End::Failed))
    }

    /// Whether the last film is there.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_saved(&self) -> bool {
        self.0.borrow().told.last().map(|t| t.end) == Some(End::Saved)
    }

    /// Why the last film is there under another name than the one that was asked for.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn elsewhere(&self) -> Option<String> {
        let s = self.0.borrow();
        let first = s.told.last()?.made.first()?;
        first.elsewhere().map(str::to_owned)
    }

    /// Lets go of a film that does not even end when it is cancelled. What its threads still wait for is no longer anybody's.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn abandon(&self, host: &Host) {
        let why = "it did not go on any more".to_owned();
        let mut s = self.0.borrow_mut();
        if s.making.is_some() {
            s.has_ended(host, Err(tmds_video::Error::Encoder(why)));
        }
    }

    /// For how long nothing has gone on with the film.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn quiet(&self) -> Duration {
        let s = self.0.borrow();
        s.making
            .as_ref()
            .map_or(Duration::ZERO, |c| c.making.quiet())
    }
}

impl Inner {
    /// The person wants to save one: a program's waits from now on.
    fn put_aside(&mut self) {
        let is_programs = |w: &Whose| w.program.is_some();
        if self.making.as_ref().is_some_and(|c| is_programs(&c.whose)) {
            self.aside = self.making.take().map(|c| Aside::Making(Box::new(c)));
        } else if (self.waiting.as_ref()).is_some_and(|(w, _)| is_programs(&w.whose)) {
            self.aside = self.waiting.take().map(|(w, to)| Aside::Wanted(w, to));
        }
    }

    /// The person's is done, or they have changed their mind.
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    fn take_up_again(&mut self, host: &Host) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.asking.is_some() {
            return;
        }
        if self.waiting.is_some() || self.making.is_some() {
            return;
        }
        match self.aside.take() {
            None => {}
            Some(Aside::Wanted(w, to)) => {
                #[cfg(not(target_arch = "wasm32"))]
                w.whose.waits(host, None);
                self.waiting = Some((w, to));
            }
            Some(Aside::Making(c)) => self.making = Some(*c),
        }
    }

    /// `by_the_person`: with the button, and not by whoever has asked for it.
    fn cancel_aside(&mut self, by_the_person: bool) {
        match self.aside.take() {
            None => {}
            Some(Aside::Wanted(w, _)) => self.given_up.push(Whose {
                is_stopped: by_the_person,
                ..w.whose
            }),
            Some(Aside::Making(mut c)) => {
                c.making.cancel();
                c.whose.is_stopped |= by_the_person;
                self.aside = Some(Aside::Making(c));
            }
        }
    }

    /// Ends what nobody wants any more: whoever has asked for it has called it off, or is gone.
    fn end_what_is_off(&mut self, host: &Host) {
        let is_off = |w: &Whose| {
            let session = host.shell().session();
            w.job.is_some_and(|j| session.is_called_off(j))
        };
        if let Some(c) = self.making.as_ref().filter(|c| is_off(&c.whose)) {
            c.making.cancel();
        }
        if self.waiting.as_ref().is_some_and(|(w, _)| is_off(&w.whose)) {
            let waited = self.waiting.take();
            self.given_up.extend(waited.map(|(w, _)| w.whose));
        }
        if self.aside.as_ref().is_some_and(|a| is_off(a.whose())) {
            self.cancel_aside(false);
        }
        // One that was put aside takes away what there is of it, without waiting for its turn.
        if let Some(Aside::Making(c)) = &mut self.aside
            && c.making.is_cancelled()
        {
            let end = match c.making.go(&mut || false) {
                Ok(Turn::Working | Turn::Waiting) => None,
                Ok(Turn::Done(made)) => Some(Ok(made)),
                Err(e) => Some(Err(e)),
            };
            if let (Some(end), whose) = (end, c.whose.clone()) {
                self.aside = None;
                self.tell(host, whose, end);
            }
        }
        for whose in std::mem::take(&mut self.given_up) {
            whose.has_failed(host, &tmds_video::Error::Cancelled);
        }
    }

    /// A place has been chosen, or it is known now what this computer can do.
    fn begin_what_waits(&mut self, ctx: &egui::Context, host: &Host) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((_, answer)) = &self.asking {
            use std::sync::mpsc::TryRecvError;
            match answer.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Some((path, if_there))) => {
                    let wanted = self.asking.take().map(|(w, _)| w);
                    let to = To::Path {
                        path,
                        if_there,
                        folder: None,
                    };
                    self.waiting = wanted.map(|w| (w, to));
                }
                // They changed their mind.
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.asking = None;
                    return;
                }
            }
        }
        let Some((wanted, _)) = &self.waiting else {
            return;
        };
        let found = if wanted.order.as_pictures {
            None
        } else {
            match self.offers.of(ctx, &wanted.order.settings()) {
                None => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                found => found,
            }
        };
        let Some((wanted, to)) = self.waiting.take() else {
            return;
        };
        let whose = wanted.whose;
        match Making::new(wanted.race, &wanted.order, found, to) {
            Ok(making) => {
                self.forget_what_is_done(whose.program.is_some());
                self.making = Some(Current { making, whose });
                ctx.request_repaint();
            }
            Err(e) => self.tell(host, whose, Err(e)),
        }
    }

    /// Of the films before stays only what somebody still has to download, such as the sound of a silent one. Not the film beside it: a browser can have all of that in
    /// its memory. What became of a program's film pushes out nothing about the person's, nor the other way round.
    fn forget_what_is_done(&mut self, of_programs: bool) {
        for t in self
            .told
            .iter_mut()
            .filter(|t| t.is_programs == of_programs)
        {
            t.made.retain(Made::waits);
            if let Some(m) = t.made.first() {
                t.text = format!("From an earlier video: {}", m.words());
            }
        }
        self.told
            .retain(|t| t.waits() || t.is_programs != of_programs);
    }

    fn has_ended(&mut self, host: &Host, end: Result<Finished, tmds_video::Error>) {
        let whose = self.making.take().map(|c| c.whose);
        self.tell(host, whose.unwrap_or_default(), end);
    }

    fn tell(&mut self, host: &Host, whose: Whose, end: Result<Finished, tmds_video::Error>) {
        match &end {
            #[cfg(not(target_arch = "wasm32"))]
            Ok(Finished {
                made,
                trouble,
                is_heard,
            }) if !made.is_empty() => {
                let made = tmds_session::FilmMade {
                    film: made[0].file(),
                    sound: made.get(1).map(Made::file),
                    is_heard: *is_heard,
                    warning: trouble.clone(),
                };
                if let Some(job) = whose.job {
                    host.shell().session().end_film(job, made);
                }
            }
            Ok(_) => {
                if let Some(job) = whose.job {
                    host.shell().session().end_job(job, Ok(()));
                }
            }
            Err(e) => whose.has_failed(host, e),
        }
        // In the system's words, which are not for everybody.
        if let Err(e) = &end {
            log::info!("no video: {e:?}");
        }
        let is_programs = whose.program.is_some();
        self.forget_what_is_done(is_programs);
        let mut told = match end {
            Ok(made) => Told::done(made),
            Err(e) => {
                let is_cancelled = matches!(e, tmds_video::Error::Cancelled);
                Told {
                    is_programs,
                    end: if is_cancelled {
                        End::Cancelled
                    } else {
                        End::Failed
                    },
                    text: if is_cancelled {
                        "The video was cancelled. Nothing of it stays.".into()
                    } else {
                        format!("No video was saved. {}", sentence(&e.to_string()))
                    },
                    made: Vec::new(),
                    #[cfg(windows)]
                    left: Vec::new(),
                }
            }
        };
        told.is_programs = is_programs;
        told.text = whose.words(told.text);
        self.told.push(told);
    }
}

/// The same for whoever has called a command.
fn as_command_error(e: &tmds_video::Error) -> Error {
    let kind = match e {
        tmds_video::Error::Cancelled => Kind::Cancelled,
        tmds_video::Error::Invalid { .. } => Kind::Invalid,
        tmds_video::Error::NoEncoder(_) => Kind::Unavailable,
        tmds_video::Error::File(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Kind::Exists,
        _ => Kind::Failed,
    };
    let said = Error::new(kind, e.to_string());
    match why_in_a_word(e) {
        Some(why) => said.with("why", why),
        None => said,
    }
}

/// Nobody wants it any more. If that was the person, whoever has asked for it is not to begin again by itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn cancelled(by: Option<tmds_session::OffBy>) -> Error {
    match by {
        Some(tmds_session::OffBy::Person) => {
            let text =
                "the person has stopped this video: do not begin it again unless they ask you to";
            Error::new(Kind::Cancelled, text).with("why", "the_persons")
        }
        _ => as_command_error(&tmds_video::Error::Cancelled),
    }
}

/// For whoever goes by it and not by the sentence. Every error has one, but for what they have called off themselves.
fn why_in_a_word(e: &tmds_video::Error) -> Option<&'static str> {
    use std::io::ErrorKind as K;
    use tmds_video::Error as E;
    Some(match e {
        E::Cancelled => return None,
        E::Invalid { .. } => "setting",
        E::NoEncoder(_) => "no_encoder",
        E::Encoder(_) | E::System(_) | E::Stuck => "encoder",
        E::Source(_) => "not_drawn",
        E::Gpu(_) => "graphics",
        E::NoRoom { .. } => "storage_full",
        E::Place(_) => "folder_changed",
        E::File(e) => match e.kind() {
            K::StorageFull | K::QuotaExceeded => "storage_full",
            K::NotFound | K::NotADirectory => "folder_gone",
            K::PermissionDenied | K::ReadOnlyFilesystem => "cannot_write",
            K::InvalidFilename => "path_too_long",
            K::FileTooLarge => "file_too_large",
            K::AlreadyExists => "exists",
            _ => "disk",
        },
    })
}

impl Told {
    #[cfg_attr(not(windows), allow(unused_mut))]
    fn done(
        Finished {
            mut made, trouble, ..
        }: Finished,
    ) -> Self {
        let text: Vec<String> = made.iter().map(Made::words).chain(trouble).collect();
        Self {
            is_programs: false,
            text: text.join(" "),
            end: End::Saved,
            #[cfg(windows)]
            left: made
                .first_mut()
                .map(|m| std::mem::take(&mut m.left))
                .unwrap_or_default(),
            made,
        }
    }

    /// Whether somebody still has to download something of it.
    fn waits(&self) -> bool {
        self.made.iter().any(Made::waits)
    }

    /// Whether somebody has seen it.
    fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let mut ok = false;
        ui.horizontal_wrapped(|ui| {
            for (i, m) in self.made.iter().enumerate() {
                m.button(ui, i == 0);
            }
            let hover = if self.waits() {
                "Hide this line, without downloading that file"
            } else {
                "Hide this line"
            };
            ok = button_here(ui, "OK", hover);
            if self.end == End::Failed {
                ui.colored_label(ui.visuals().error_fg_color, &self.text);
            } else {
                ui.label(&self.text);
            }
        });
        #[cfg(windows)]
        self.offer_to_clean_up(ui);
        ok
    }

    /// What was left in the same folder when the program was ended in the middle of a film.
    #[cfg(windows)]
    fn offer_to_clean_up(&mut self, ui: &mut egui::Ui) {
        let bytes: u64 = self.left.iter().map(|l| l.bytes).sum();
        if self.left.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let removes = button_here(ui, "Remove it", "");
            ui.label(format!(
                "An earlier video in this folder was not finished. It takes {}.",
                crate::data_source::human_size(bytes)
            ));
            if removes {
                // What cannot be removed stays, and is offered again the next time.
                for l in self.left.drain(..) {
                    let _ = l.remove();
                }
            }
        });
    }
}

/// An error's text as a sentence.
pub fn sentence(text: &str) -> String {
    let mut all = text.chars();
    let first = all.next().map(|c| c.to_uppercase().to_string());
    let text = first.unwrap_or_default() + all.as_str();
    if text.ends_with('.') {
        text
    } else {
        text + "."
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// As in a browser without AAC: each film has its sound beside it, for which somebody has to click.
    #[test]
    fn only_the_sound_that_waits_is_kept() {
        let ctx = egui::Context::default();
        let host = Host::here(&ctx);
        let films = Films::default();
        let film = |n: u32| {
            let mut sound = Made::new(format!("{n}.wav").into(), None, None);
            sound.waits = true;
            Finished {
                made: vec![Made::new(format!("{n}.mp4").into(), None, None), sound],
                trouble: None,
                is_heard: false,
            }
        };
        let kept = || -> Vec<Vec<String>> {
            let s = films.0.borrow();
            let names = |t: &Told| {
                let names = t.made.iter().map(|m| m.path.display().to_string());
                names.collect()
            };
            s.told.iter().map(names).collect()
        };
        for n in 1..=3 {
            let mut s = films.0.borrow_mut();
            s.tell(&host, Whose::default(), Ok(film(n)));
        }
        // The films before are gone, and with them what a browser had in its memory.
        let want = [vec!["1.wav"], vec!["2.wav"], vec!["3.mp4", "3.wav"]];
        assert_eq!(kept(), want);
        assert!(films.would_be_lost() && !films.is_busy());
        let first = films.0.borrow().told[0].text.clone();
        assert!(first.starts_with("From an earlier video: "), "{first}");
        // Somebody has downloaded two of them.
        for i in [0, 2] {
            for m in &mut films.0.borrow_mut().told[i].made {
                m.waits = false;
            }
        }
        // One that is cancelled takes nothing with it.
        let cancelled = Err(tmds_video::Error::Cancelled);
        let nobodys = Whose::default();
        films.0.borrow_mut().tell(&host, nobodys, cancelled);
        assert_eq!(kept(), [vec!["2.wav"], vec![]]);
        assert!(films.would_be_lost());
        films.0.borrow_mut().told[0].made[0].waits = false;
        assert!(!films.would_be_lost());
    }

    /// A program goes by a word, whatever the sentence is.
    #[test]
    fn whatever_goes_wrong_has_a_word() {
        use std::io::ErrorKind as K;
        use tmds_video::Error as E;
        let of = |kind: K| E::File(kind.into());
        let why = || "x".to_owned();
        for (e, word) in [
            (of(K::StorageFull), "storage_full"),
            (of(K::NotFound), "folder_gone"),
            (of(K::PermissionDenied), "cannot_write"),
            (of(K::InvalidFilename), "path_too_long"),
            (of(K::FileTooLarge), "file_too_large"),
            (of(K::AlreadyExists), "exists"),
            (of(K::Other), "disk"),
            (E::NoRoom { needed: 9, free: 1 }, "storage_full"),
            (E::Place(why()), "folder_changed"),
            (E::NoEncoder(why()), "no_encoder"),
            (E::Encoder(why()), "encoder"),
            (E::System(why()), "encoder"),
            (E::Source(why()), "not_drawn"),
            (E::Gpu(why()), "graphics"),
        ] {
            let said = as_command_error(&e);
            assert_eq!(said.why(), Some(word), "{e:?}");
        }
        use tmds_session::OffBy;
        for (by, word) in [
            (None, None),
            (Some(OffBy::Caller), None),
            (Some(OffBy::Person), Some("the_persons")),
        ] {
            let e = cancelled(by);
            assert_eq!((e.kind, e.why()), (Kind::Cancelled, word));
        }
    }

    /// What an earlier film has left is told by the thread that has made this one. Here nobody looks into the folder: it can have thousands of files.
    #[cfg(windows)]
    #[test]
    fn nobody_waits_for_the_folder() {
        let folder = std::env::temp_dir().join(format!("tmds-app-left-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let old = folder.join("old.mp4.tmds-video-encoding1");
        std::fs::write(&old, b"").expect("a file");
        let left = tmds_video::working::leftovers(&folder).expect("the folder");
        assert_eq!(left.len(), 1);
        let host = Host::here(&egui::Context::default());
        for told in [Vec::new(), left] {
            let films = Films::default();
            let mut film = Made::new(folder.join("new.mp4"), None, Some(5));
            film.left.clone_from(&told);
            let made = Finished {
                made: vec![film],
                trouble: None,
                is_heard: true,
            };
            films.0.borrow_mut().tell(&host, Whose::default(), Ok(made));
            assert_eq!(films.0.borrow().told[0].left, told);
        }
        std::fs::remove_dir_all(&folder).expect("removes");
    }

    /// The film is there, and its sound is not: that is said, and not only to the person.
    #[test]
    fn a_lost_sound_is_told() {
        let ctx = egui::Context::default();
        let host = Host::here(&ctx);
        let films = Films::default();
        let who = tmds_session::Caller::Connection(1);
        let end = |made: &[&str], trouble: Option<&str>, is_heard| {
            let job = host.shell().session().begin_film(who);
            let film = Finished {
                made: made
                    .iter()
                    .map(|n| Made::new((*n).into(), None, Some(5)))
                    .collect(),
                trouble: trouble.map(str::to_owned),
                is_heard,
            };
            let whose = Whose::of(job, Some("a program".into()));
            films.0.borrow_mut().tell(&host, whose, Ok(film));
            let params = serde_json::json!({ "job": job.to_string() });
            let is = host.shell().session().call(who, "jobs.get", params);
            let is = is.expect("known");
            assert_eq!(is["state"], "done");
            (is["sound"].clone(), is["warning"].clone())
        };
        let lost = "Its sound could not be saved. The disk is full.";
        assert_eq!(end(&["a.mp4"], None, true).0, "inside");
        assert_eq!(end(&["a.mp4", "a.wav"], None, false).0, "file");
        assert_eq!(
            end(&["a.mp4"], Some(lost), false),
            ("none".into(), lost.into())
        );
    }

    #[test]
    fn the_last_part_is_the_disks() {
        let p = |bytes, of| tmds_video::Progress {
            stage: Stage::Saving { bytes, of },
            pictures: 9,
            of: 9,
            warning: None,
        };
        let of = |bytes, of| progress(&p(bytes, of), None);
        assert!(of(0, 0).ends_with("0 %"), "nobody knows how much it is yet");
        assert!(of(199, 200).ends_with("99 %"));
        assert!(of(200, 200).ends_with("waiting for the disk"));
    }
}

/// A length for people: `1:12`.
pub fn length(seconds: f64) -> String {
    let all = seconds.round() as u64;
    format!("{}:{:02}", all / 60, all % 60)
}

/// How far a film is, for people. `left`: how long it will still take, if that is known.
fn progress(p: &tmds_video::Progress, left: Option<Duration>) -> String {
    match p.stage {
        Stage::Pictures => {
            let left = left.map_or_else(String::new, |l| {
                let s = l.as_secs();
                match s {
                    0..=90 => format!(", about {} seconds left", s.max(1)),
                    _ => format!(", about {} minutes left", (s + 30) / 60),
                }
            });
            format!("Saving a video: {} of {} pictures{left}", p.pictures, p.of)
        }
        Stage::Encoding => "Saving a video: the last pictures".into(),
        Stage::Saving { bytes, of } if of > 0 && bytes >= of => {
            "Saving a video: waiting for the disk".into()
        }
        Stage::Saving { bytes, of } => {
            let part = 100 * bytes / of.max(1);
            format!("Saving a video: putting the file together, {part} %")
        }
    }
}
