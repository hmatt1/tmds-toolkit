//! Films of the race that are made while the app goes on (`docs/studio/video.md`, part 2). The race is a copy of what was on the screen
//! ([`crate::tracks::film`]); the encoder is the system's or the browser's (`tmds-video`).
//!
//! [`Films::turn`] runs before every pass of the UI, for about 10 ms. So the app can be used meanwhile, on the web as on the desktop. While somebody
//! drives, the film waits: that needs the computer. It goes on while their race is paused or over.

#[cfg(not(target_arch = "wasm32"))]
mod command;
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
    },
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

/// What became of the last film.
struct Told {
    text: String,
    end: End,
    made: Vec<Made>,
    #[cfg(windows)]
    left: Vec<tmds_video::working::Leftover>,
}

struct Wanted {
    race: RaceFilm,
    order: Order,
    job: Option<JobId>,
}

#[derive(Default)]
struct Inner {
    offers: Offers,
    /// Somebody chooses a place for this one.
    #[cfg(not(target_arch = "wasm32"))]
    asking: Option<(Wanted, std::sync::mpsc::Receiver<Option<making::Chosen>>)>,
    /// One that has its place, until it is known whether it can be made.
    waiting: Option<(Wanted, To)>,
    making: Option<(Making, Option<JobId>)>,
    waits_for_a_drive: bool,
    /// What became of the last one, and of those before it that somebody still has to download.
    told: Vec<Told>,
    /// For tests, where no dialog opens: what somebody would choose there.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    chosen: Option<std::path::PathBuf>,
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
        asks || s.waiting.is_some() || s.making.is_some()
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
        job: Option<JobId>,
        make: impl FnOnce(&FilmOrder) -> Result<RaceFilm, Error>,
    ) -> Result<(), Error> {
        if self.is_busy() {
            let text = "a video is being saved already: wait for it, or cancel it";
            return Err(Error::new(Kind::Busy, text));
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
        let wanted = Wanted { race, order, job };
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

    /// Ends the film. Nothing of it stays.
    pub fn cancel(&self) {
        let s = self.0.borrow();
        if let Some((m, _)) = &s.making {
            m.cancel();
        }
        drop(s);
        // One that has not begun just does not.
        let mut s = self.0.borrow_mut();
        s.waiting = None;
    }

    /// Goes on with the film. Once before every pass of the UI, and also while the window is hidden.
    pub fn turn(&self, ctx: &egui::Context, host: &Host) {
        let mut s = self.0.borrow_mut();
        s.offers.poll();
        s.begin_what_waits(ctx, host);
        let Some((making, _)) = &mut s.making else {
            return;
        };
        let drives = match &host.studio().read().drive {
            // Whoever hunts a time stays at the wheel: behind the line, or with the race paused, the car stands.
            Driving::At(w) => w.is_running(),
            other => other.is_on(),
        };
        if drives && !making.is_cancelled() {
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
            Some((m, _)) => m.step(),
            None => format!("asks {}, waits {}", s.asking.is_some(), s.waiting.is_some()),
        }
    }

    /// Whether there is one ([`Films::line`]).
    pub fn has_a_line(&self) -> bool {
        let s = self.0.borrow();
        s.making.is_some() || s.waiting.is_some() || !s.told.is_empty()
    }

    /// The lines about films at the bottom of every page. Nothing without one. The buttons come first: the words are too long for a phone.
    pub fn line(&self, ui: &mut egui::Ui) {
        let mut cancels = false;
        let mut s = self.0.borrow_mut();
        if let Some((making, _)) = &s.making {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                let hover = if making.has_the_film() {
                    "Stop saving the sound. The video is there, and stays."
                } else {
                    "Stop saving this video. Nothing of it stays."
                };
                cancels = button_here(ui, "Cancel", hover);
                ui.label(if s.waits_for_a_drive {
                    "The video waits while you drive.".to_owned()
                } else {
                    making.words()
                });
                if let Some(w) = making.warning() {
                    ui.colored_label(ui.visuals().warn_fg_color, w);
                }
                if cfg!(target_arch = "wasm32") {
                    ui.weak("Keep this tab in front.");
                }
            });
        } else if s.waiting.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                cancels = button_here(ui, "Cancel", "Do not save this video");
                ui.label("Getting ready to save the video\u{2026}");
            });
        }
        s.told.retain_mut(|t| !t.show(ui));
        drop(s);
        if cancels {
            self.cancel();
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
        s.making.as_ref().map_or(Duration::ZERO, |m| m.0.quiet())
    }
}

impl Inner {
    /// A place has been chosen, or it is known now what this computer can do.
    fn begin_what_waits(&mut self, ctx: &egui::Context, host: &Host) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((_, answer)) = &self.asking {
            use std::sync::mpsc::TryRecvError;
            match answer.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Some((path, if_there))) => {
                    let wanted = self.asking.take().map(|(w, _)| w);
                    self.waiting = wanted.map(|w| (w, To::Path { path, if_there }));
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
        let job = wanted.job;
        match Making::new(wanted.race, &wanted.order, found, to) {
            Ok(m) => {
                self.forget_what_is_done();
                self.making = Some((m, job));
                ctx.request_repaint();
            }
            Err(e) => self.tell(host, job, Err(e)),
        }
    }

    /// Of the films before stays only what somebody still has to download, such as the sound of a silent one. Not the film beside it: a browser can have all of that in
    /// its memory.
    fn forget_what_is_done(&mut self) {
        for t in &mut self.told {
            t.made.retain(Made::waits);
            if let Some(m) = t.made.first() {
                t.text = format!("From an earlier video: {}", m.words());
            }
        }
        self.told.retain(Told::waits);
    }

    fn has_ended(&mut self, host: &Host, end: Result<Finished, tmds_video::Error>) {
        let job = self.making.take().and_then(|(_, job)| job);
        self.tell(host, job, end);
    }

    fn tell(&mut self, host: &Host, job: Option<JobId>, end: Result<Finished, tmds_video::Error>) {
        if let Some(job) = job {
            let mut session = host.shell().session();
            match &end {
                #[cfg(not(target_arch = "wasm32"))]
                Ok(Finished { made, .. }) if !made.is_empty() => {
                    session.end_film(job, made[0].path.clone());
                }
                end => session.end_job(job, end.as_ref().map(|_| ()).map_err(as_command_error)),
            }
        }
        // In the system's words, which are not for everybody.
        if let Err(e) = &end {
            log::info!("no video: {e:?}");
        }
        self.forget_what_is_done();
        self.told.push(match end {
            Ok(made) => Told::done(made),
            Err(e) => {
                let is_cancelled = matches!(e, tmds_video::Error::Cancelled);
                Told {
                    end: if is_cancelled {
                        End::Cancelled
                    } else {
                        End::Failed
                    },
                    text: if is_cancelled {
                        "The video was cancelled. Nothing of it was kept.".into()
                    } else {
                        format!("No video was saved. {}", sentence(&e.to_string()))
                    },
                    made: Vec::new(),
                    #[cfg(windows)]
                    left: Vec::new(),
                }
            }
        });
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
    Error::new(kind, e.to_string())
}

impl Told {
    fn done(Finished { made, trouble }: Finished) -> Self {
        let text: Vec<String> = made.iter().map(Made::words).chain(trouble).collect();
        Self {
            text: text.join(" "),
            end: End::Saved,
            #[cfg(windows)]
            left: made.first().map(Made::left_beside_it).unwrap_or_default(),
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
            let mut sound = Made::new(format!("{n}.wav").into(), None);
            sound.waits = true;
            Finished {
                made: vec![Made::new(format!("{n}.mp4").into(), None), sound],
                trouble: None,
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
            films.0.borrow_mut().tell(&host, None, Ok(film(n)));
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
        films.0.borrow_mut().tell(&host, None, cancelled);
        assert_eq!(kept(), [vec!["2.wav"], vec![]]);
        assert!(films.would_be_lost());
        films.0.borrow_mut().told[0].made[0].waits = false;
        assert!(!films.would_be_lost());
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
