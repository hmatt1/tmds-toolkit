//! Programs that have joined the app (`docs/studio/scripting.md` 8). Each has a thread that reads and writes its lines ([`tmds_rpc::join`]), and a
//! [`Seat`] here, on the app's thread, where its calls run between two frames. A seat has no files: no path that a program sends is ever looked at in the app.
//!
//! Nobody comes in before the person has switched it on ([`Door::let_in`]), and [`Door::stop`] ends all of it at once.

use std::cell::{Cell, OnceCell, RefCell, RefMut};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::Value as Json;
use tmds_core::cars::CarLibrary;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_rpc::join::{Events, Guest, Server};
use tmds_rpc::{Begun, Calls, Event, Seat, Tracks, VideosFolder, Waits};
use tmds_session::{
    Caller, CommandKind, Error, JobId, JobState, Kind, OffBy, Options, Session, Shell, Spec,
    can_drive, spec, track_title,
};

use super::videos::{AT_ONCE, Videos};
use crate::films::Films;
use crate::films::command::{ByProgram, Later};
use crate::rom_source::RomSource;
use crate::viewers::SourceView;

/// How long calls may take of a turn: little while somebody looks. A hidden window has only about ten turns per second, and nothing else to do.
const SEEN: Duration = Duration::from_millis(4);
const HIDDEN: Duration = Duration::from_millis(50);
/// While the person drives, every picture counts.
const DRIVEN: Duration = Duration::from_millis(1);
/// After a call its program is given so long to send the next one in the same turn, while somebody looks: it needs a tenth of that, and one call for each
/// frame would be sixty in a second. In a hidden window it is all that is left of the turn.
const NEXT: Duration = Duration::from_micros(500);
/// How often somebody who waits looks whether the call was called off.
const LOOK: Duration = Duration::from_millis(10);

/// How far a call has got. Its program may call it off at any time.
#[derive(Default)]
enum Stage {
    #[default]
    Waiting,
    /// It was called off before it had begun: it does not run.
    Off,
    Running,
    /// It has run, and waits for its job: what to say if nobody wants to wait any more.
    ForJob(Error),
}

type Shared = Arc<Mutex<Stage>>;

fn lock(s: &Shared) -> MutexGuard<'_, Stage> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Call {
    who: u32,
    method: String,
    params: Json,
    options: Options,
    stage: Shared,
    answer: Sender<Reply>,
}

struct Reply {
    result: Result<Json, Error>,
    /// What this call has changed is told after its answer.
    events: Vec<Event>,
}

enum Message {
    Came {
        who: u32,
        process: Option<u32>,
        events: Arc<Events>,
        /// Which time it was that programs were let in.
        round: u32,
    },
    Call(Call),
    Left(u32),
}

// --- on a program's thread ----------------------------------------------------------------------------------

/// Where programs come in. It can be asked on any thread.
#[derive(Clone)]
pub struct Entrance {
    to: Sender<Message>,
    ctx: egui::Context,
    next: Arc<AtomicU32>,
    round: u32,
}

impl Entrance {
    /// Makes somebody of whoever has come. `None`: the app is gone.
    pub fn welcome(&self, process: Option<u32>) -> Option<Guest> {
        let events = Arc::new(Events::default());
        let calls = self.come(process, &events)?;
        Some(Guest {
            calls: Box::new(calls),
            events,
        })
    }

    fn come(&self, process: Option<u32>, events: &Arc<Events>) -> Option<Remote> {
        // A number is never given again, so that nobody is taken for another.
        let who = 1 + self.next.fetch_add(1, Ordering::Relaxed);
        let came = Message::Came {
            who,
            process,
            events: Arc::clone(events),
            round: self.round,
        };
        self.to.send(came).ok()?;
        self.ctx.request_repaint();
        Some(Remote {
            line: Arc::new(LineOf {
                who,
                to: self.to.clone(),
                ctx: self.ctx.clone(),
            }),
            told: Vec::new(),
        })
    }

    /// For tests that need no pipe.
    #[cfg(test)]
    pub fn caller(&self) -> Remote {
        self.come(None, &Arc::default()).expect("the app is there")
    }
}

struct LineOf {
    who: u32,
    to: Sender<Message>,
    ctx: egui::Context,
}

impl Drop for LineOf {
    fn drop(&mut self) {
        if self.to.send(Message::Left(self.who)).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

/// What a program's thread has of the app.
#[derive(Clone)]
pub struct Remote {
    line: Arc<LineOf>,
    told: Vec<Event>,
}

fn over() -> Error {
    let text = "the person has stopped programs from joining, or the app is closed";
    Error::unavailable("app_gone", text)
}

impl Calls for Remote {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        let (answer, wait) = channel();
        let stage = Shared::default();
        let call = Call {
            who: self.line.who,
            method: method.to_owned(),
            params,
            options: *options,
            stage: Arc::clone(&stage),
            answer,
        };
        self.line.to.send(Message::Call(call)).map_err(|_| over())?;
        // Also wakes a hidden window.
        self.line.ctx.request_repaint();
        loop {
            match wait.recv_timeout(LOOK) {
                Ok(reply) => {
                    self.told = reply.events;
                    return reply.result;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(over()),
                Err(RecvTimeoutError::Timeout) if cancelled() => {
                    let mut stage = lock(&stage);
                    match &*stage {
                        Stage::Waiting => {
                            *stage = Stage::Off;
                            let text = "this call was called off";
                            return Err(Error::new(Kind::Cancelled, text));
                        }
                        // What it has begun goes on.
                        Stage::ForJob(e) => return Err(e.clone()),
                        // It is done in a moment, and says itself what has become of it.
                        Stage::Running | Stage::Off => {}
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.told)
    }
}

// --- the game's tracks --------------------------------------------------------------------------------------

/// The game that is open in the app, read once more only as far as that takes no copy of it.
struct Game {
    rom: Rc<RomSource>,
    read: OnceCell<Result<(TrackLibrary, CarLibrary), String>>,
}

impl Game {
    fn with<T>(
        &self,
        track: TrackSource,
        balloon_variant: u8,
        run: impl FnOnce(
            &tmds_core::vfs::Vfs<'_>,
            &(TrackLibrary, CarLibrary),
            &tmds_core::tracks::Track,
        ) -> Result<T, String>,
    ) -> Result<T, Error> {
        let done = self.rom.with_views(|rom, vfs| {
            let read = self.read.get_or_init(|| {
                let tracks = TrackLibrary::from_rom(rom, vfs).map_err(|e| e.to_string())?;
                let cars = CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
                Ok((tracks, cars))
            });
            let read = read.as_ref().map_err(Clone::clone)?;
            let options = PlaceOptions { balloon_variant };
            let placed = read.0.load(vfs, &track, options);
            run(vfs, read, &placed.map_err(|e| e.to_string())?)
        });
        done.and_then(|d| d).map_err(tmds_rpc::failed)
    }
}

impl Tracks for Game {
    fn about(&self, track: TrackSource) -> Result<Json, Error> {
        self.with(track, 0, |vfs, (tracks, _), t| {
            tmds_rpc::about(&track, t, tracks, vfs)
        })
    }
}

// --- on the app's thread ------------------------------------------------------------------------------------

/// What of the app a turn of the programs needs besides the session.
#[derive(Default)]
pub struct Around<'a> {
    /// The views of the game that is open: one of them opens tracks.
    pub views: &'a mut [Box<dyn SourceView>],
    pub game: Option<&'a Rc<RomSource>>,
    pub films: Option<&'a Films>,
    /// Where programs may have their videos put.
    pub videos: Option<VideosFolder>,
}

/// The session as a seat needs it.
struct Here<'a> {
    shell: &'a Shell,
    ctx: &'a egui::Context,
    films: Option<&'a Films>,
    game: Option<&'a Game>,
    views: RefCell<&'a mut [Box<dyn SourceView>]>,
    /// Tracks that are being opened, with their jobs.
    opening: &'a RefCell<Vec<(JobId, TrackSource)>>,
    opened: Cell<bool>,
    videos: &'a RefCell<Videos>,
    /// Videos that begin as soon as their track is built, with their jobs.
    later: &'a RefCell<Vec<(JobId, Later)>>,
}

impl tmds_rpc::Host for Here<'_> {
    fn session(&self) -> RefMut<'_, Session> {
        self.shell.session()
    }

    fn tracks(&self) -> Result<&dyn Tracks, Error> {
        let game = self.game.map(|g| g as &dyn Tracks);
        game.ok_or_else(|| Error::needs("game", "no game is open in the app"))
    }

    fn open(&self, track: TrackSource, balloon: Option<u8>) -> Result<JobId, Error> {
        self.tracks()?;
        if can_drive(&track) && !self.can_open(&track) {
            let text = "puzzles and tracks that somebody has built are the person's for now: they open them in the app";
            return Err(Error::unavailable("the_persons", text));
        }
        if !can_drive(&track) {
            let text = "only races and platform tracks can be opened here; in tracks.list they have can_drive";
            return Err(Error::unavailable("no_race", text));
        }
        let race = |s: &Session| {
            let race = s.state().race.as_ref();
            race.map(|r| (r.source, r.balloon))
        };
        let is_open = race(&self.session()).is_some_and(|r| r.0 == track);
        if !is_open {
            let mut views = self.views.borrow_mut();
            for v in views.iter_mut() {
                v.open_track(track);
            }
            self.opened.set(true);
        }
        let now = race(&self.session()).filter(|r| r.0 == track);
        let Some((_, shown)) = now else {
            return Err(tmds_rpc::failed("this track cannot be opened".into()));
        };
        if balloon.is_some_and(|b| b != shown) {
            let text = "which balloons a track has is chosen in the app: leave balloon out";
            return Err(Error::unavailable("the_persons", text).with("balloon", shown));
        }
        let job = self.session().begin_job();
        self.opening.borrow_mut().push((job, track));
        Ok(job)
    }

    fn can_open(&self, track: &TrackSource) -> bool {
        // Puzzles and what somebody has built are the person's for now.
        can_drive(track) && track.kind != TrackKind::Puzzle && track.as_custom().is_none()
    }

    fn world(&self, balloon: u8) -> Result<tmds_sim::World, Error> {
        self.shell.world(balloon).map_err(tmds_rpc::failed)
    }

    fn video_plan(&self, params: &Json) -> Result<Json, Error> {
        let films = self
            .films
            .ok_or_else(|| Error::needs("track", "no track is open"))?;
        films.get_plan(self.ctx, &self.shell.studio(), params.clone())
    }

    fn rights(&self) -> Json {
        self.videos.borrow().rights()
    }

    fn video_export(
        &self,
        who: Caller,
        name: &str,
        params: Json,
        dry: bool,
    ) -> Result<(Json, Option<JobId>), Error> {
        let mut videos = self.videos.borrow_mut();
        let Some(folder) = videos.folder().cloned() else {
            let text = "the person has not chosen a folder for programs' videos: ask them to do so under Programs and AI in the app";
            let e = Error::new(Kind::NotAllowed, text).with("why", "no_right");
            return Err(e.with("right", "app.write"));
        };
        let films = self
            .films
            .ok_or_else(|| Error::needs("track", "no track is open"))?;
        let by = ByProgram {
            name,
            folder: &folder,
            left: videos.left(),
            at_once: AT_ONCE,
        };
        if !self.later.borrow().is_empty() {
            return Err(crate::films::busy());
        }
        let looked = films.look_at(self.ctx, self.shell, &by, params);
        let (plan, later) = looked.inspect_err(|e| {
            // Whoever only asks bothers nobody.
            if e.why() == Some("used_up") && !dry {
                videos.refuse();
            }
        })?;
        if dry {
            return Ok((plan, None));
        }
        let job = {
            let mut session = self.session();
            let job = session.begin_film(who);
            // So it is told of from the start, also as long as it waits.
            session.film_goes_on(job, 0, plan["pictures"].as_u64().unwrap_or(0));
            job
        };
        videos.has_begun(job, later.at_most);
        self.later.borrow_mut().push((job, later));
        drop(videos);
        // Most begin at once, and what cannot be is the call's own error. That includes a drive: whoever drives themselves and waits for this answer would wait for ever.
        self.begin_films(true)?;
        Ok((plan, Some(job)))
    }
}

impl Here<'_> {
    /// Begins with the videos whose track is there by now. A track that was opened where nobody looks is built for that. `is_new`: the last one was asked for in this
    /// moment.
    ///
    /// # Errors
    /// What has ended the last job that nothing comes of.
    fn begin_films(&self, is_new: bool) -> Result<(), Error> {
        let Some(films) = self.films else {
            return Ok(());
        };
        let mut last = Ok(());
        self.later.borrow_mut().retain_mut(|(job, later)| {
            let e = match self.begin_film(films, *job, later) {
                Ok(()) => {
                    self.shell.session().film_waits(*job, None);
                    return false;
                }
                Err(e) => e,
            };
            let waits_for = Later::waits_for(&e).filter(|w| !(is_new && *w == "drive"));
            let waited = waits_for.map(|w| later.has_waited(w, films.patience()));
            let e = match waited {
                Some(Ok(())) => {
                    self.shell.session().film_waits(*job, waits_for);
                    self.ctx.request_repaint();
                    return true;
                }
                Some(Err(too_long)) => too_long,
                None => e,
            };
            self.shell.session().end_job(*job, Err(e.clone()));
            last = Err(e);
            false
        });
        last
    }

    fn begin_film(&self, films: &Films, job: JobId, later: &Later) -> Result<(), Error> {
        let off = self.shell.session().called_off_by(job);
        if off.is_some() {
            return Err(crate::films::cancelled(off));
        }
        let mut views = self.views.borrow_mut();
        // Not under the hands of somebody who drives: that needs the computer.
        if !self.shell.session().state().drive.is_on() {
            views.iter_mut().for_each(|v| v.load_unseen());
        }
        films.begin_later(self.ctx, self.shell, &views, later, job)
    }
}

/// A program that has joined.
struct Joined {
    who: u32,
    process: Option<u32>,
    seat: Seat,
    events: Arc<Events>,
    waiting: Vec<(Waits, Sender<Reply>)>,
    /// What it has changed, in words, the last thing last.
    did: Vec<String>,
}

/// What the person is told of a program.
pub struct Shown {
    pub name: String,
    pub process: Option<u32>,
    pub did: Vec<String>,
    pub drives: bool,
    /// How much of a video of theirs is done, in percent.
    pub films: Option<u64>,
}

/// How long calls may take of this turn.
fn budget(hidden: bool, is_driven: bool) -> Duration {
    match (hidden, is_driven) {
        (true, _) => HIDDEN,
        (false, true) => DRIVEN,
        (false, false) => SEEN,
    }
}

/// How many different things are remembered of what a program did.
const DEEDS: usize = 4;

/// One more. What was done before moves to the end.
fn note(did: &mut Vec<String>, new: String) {
    // It is on one track at a time.
    let is_same = |d: &String| *d == new || d.starts_with(OPENED) && new.starts_with(OPENED);
    did.retain(|d| !is_same(d));
    did.push(new);
    if did.len() > DEEDS {
        did.remove(0);
    }
}

const OPENED: &str = "opened ";

/// What a call has done, for the person: "changed ghosts". `None`: nothing that they could see.
fn deed(s: &Spec) -> Option<&'static str> {
    if s.kind == CommandKind::Query {
        return None;
    }
    Some(match s.name {
        "calls.cancel" | "jobs.cancel" | "events.subscribe" => return None,
        "video.export" => "started a video",
        "edit.undo" => "took something back",
        "edit.redo" => "did something again",
        "ghosts.follow" => "chose what to watch",
        "tracks.open" => "opened a track",
        name => match name.split('.').next()? {
            "build" | "own" => "built",
            "camera" => "moved the camera",
            "crowds" => "changed a training",
            "drive" => "drove",
            "effects" => "changed effects",
            "ghosts" => "changed ghosts",
            "lines" => "changed lines",
            "physics" => "used the physics lab",
            "playback" => "played",
            "runs" => "changed runs",
            "sound" => "changed the sound",
            "timeline" => "used the timeline",
            _ => return None,
        },
    })
}

pub struct Door {
    messages: Receiver<Message>,
    entrance: Entrance,
    server: Option<Server>,
    all: Vec<Joined>,
    opening: RefCell<Vec<(JobId, TrackSource)>>,
    videos: RefCell<Videos>,
    later: RefCell<Vec<(JobId, Later)>>,
    /// Who was here last and said their name, and what they did.
    last: Option<(String, Vec<String>)>,
    game: Option<Game>,
    /// For tests: the next turn breaks, outside of every call.
    #[cfg(test)]
    pub breaks: bool,
    /// And each call takes so long. How many there were.
    #[cfg(test)]
    pub slow: (Duration, usize),
    /// Where an app that can be joined says so. `None`: nowhere, and nobody can.
    pub folder: Option<PathBuf>,
}

impl Door {
    pub fn new(ctx: egui::Context) -> Self {
        let (to, messages) = channel();
        Self {
            messages,
            entrance: Entrance {
                to,
                ctx,
                next: Arc::default(),
                round: 0,
            },
            server: None,
            all: Vec::new(),
            opening: RefCell::default(),
            videos: RefCell::default(),
            later: RefCell::default(),
            last: None,
            game: None,
            #[cfg(test)]
            breaks: false,
            #[cfg(test)]
            slow: (Duration::ZERO, 0),
            // No test may let anybody into the person's own.
            folder: if cfg!(test) {
                None
            } else {
                tmds_rpc::join::folder()
            },
        }
    }

    #[cfg(test)]
    pub fn entrance(&self) -> Entrance {
        self.entrance.clone()
    }

    /// Whether programs can join.
    pub fn is_open(&self) -> bool {
        self.server.is_some()
    }

    /// The person lets programs join, until they stop it or the app ends.
    ///
    /// # Errors
    /// Why that cannot be, in words.
    pub fn let_in(&mut self) -> Result<(), String> {
        if self.is_open() {
            return Ok(());
        }
        if tmds_rpc::join::has_too_many_rights() {
            return Err("The toolkit runs as administrator. A program that joins would get more rights than it has, so nobody can: start the toolkit as usual.".into());
        }
        let folder = self.folder.as_deref();
        let folder = folder.ok_or("There is no place on this computer for the toolkit's data.")?;
        self.last = None;
        self.videos.get_mut().begin_anew();
        self.entrance.round += 1;
        let entrance = self.entrance.clone();
        let server = Server::new(folder, move |process| entrance.welcome(process));
        self.server = Some(server.map_err(|e| {
            log::warn!("nobody can join: {:?}", e.kind());
            "The system does not let programs join just now. Try it again.".to_owned()
        })?);
        Ok(())
    }

    /// **Stop.** Everybody is gone, what they have asked for and has not begun does not begin, and whoever of them was at the wheel has let go. Nobody
    /// comes back before the person lets them.
    pub fn stop(&mut self, shell: &Shell) {
        self.server = None;
        self.entrance.round += 1;
        while self.messages.try_recv().is_ok() {}
        for gone in std::mem::take(&mut self.all) {
            shell.session().caller_left(Caller::Connection(gone.who));
        }
    }

    pub fn guests(&self, session: &Session) -> Vec<Shown> {
        let driver = session.state().drive.who();
        let one = |g: &Joined| Shown {
            name: g.seat.name().unwrap_or("A program").to_owned(),
            process: g.process,
            did: g.did.clone(),
            drives: driver == Some(g.seat.who()),
            films: session.films_of(g.seat.who()).first().map(|job| {
                let (done, of) = session.film_progress(*job).unwrap_or((0, 1));
                100 * done / of.max(1)
            }),
        };
        self.all.iter().map(one).collect()
    }

    /// The person wants none of the videos that are being made for programs.
    pub fn cancel_films(&self, session: &mut Session) {
        for g in &self.all {
            for job in session.films_of(g.seat.who()) {
                session.call_off_film(job, OffBy::Person);
            }
        }
    }

    /// What they may write.
    pub fn videos(&mut self) -> &mut Videos {
        self.videos.get_mut()
    }

    /// Who was here last, and what they did. Not whoever never said a name: that may have been anybody who has knocked.
    pub fn last(&self) -> Option<&(String, Vec<String>)> {
        self.last.as_ref()
    }

    /// Somebody has gone.
    fn part(&mut self, shell: &Shell, who: u32) {
        let Some(at) = self.all.iter().position(|g| g.who == who) else {
            return;
        };
        let gone = self.all.remove(at);
        shell.session().caller_left(Caller::Connection(who));
        let Some(name) = gone.seat.name() else { return };
        // `tmds call` is somebody new with each call.
        let mut did = match self.last.take() {
            Some((n, did)) if n == name => did,
            _ => Vec::new(),
        };
        gone.did.into_iter().for_each(|d| note(&mut did, d));
        self.last = Some((name.to_owned(), did));
    }

    /// Runs what programs have asked for, between two frames, and tells them what has changed. Whether a program has opened another track.
    ///
    /// # Errors
    /// We have made a mistake, outside of any one call: everybody was sent away. The person's work goes on.
    pub fn serve(
        &mut self,
        shell: &Shell,
        around: Around<'_>,
        hidden: bool,
    ) -> Result<bool, String> {
        let done = catch_unwind(AssertUnwindSafe(|| self.turn(shell, around, hidden)));
        done.map_err(|_| {
            // It may be somebody of them that breaks it again.
            if catch_unwind(AssertUnwindSafe(|| self.stop(shell))).is_err() {
                self.all.clear();
            }
            "The toolkit has made a mistake while programs were working here, and has sent them away. Your own work goes on.".to_owned()
        })
    }

    fn turn(&mut self, shell: &Shell, around: Around<'_>, hidden: bool) -> bool {
        #[cfg(test)]
        assert!(!std::mem::take(&mut self.breaks), "as if by a mistake");
        let start = Instant::now();
        let is_same = |g: &Game| around.game.is_some_and(|rom| Rc::ptr_eq(rom, &g.rom));
        if !self.game.as_ref().is_some_and(is_same) {
            // Of a game that is closed nothing stays in memory.
            self.game = around.game.map(|rom| Game {
                rom: Rc::clone(rom),
                read: OnceCell::new(),
            });
        }
        end_openings(&self.opening, shell);
        {
            let videos = self.videos.get_mut();
            videos.count(&shell.session());
            videos.choose(around.videos, &mut shell.session());
            if let Some(rights) = videos.take_news() {
                for g in &mut self.all {
                    g.seat.rights_changed(&rights);
                }
            }
        }
        let here = Here {
            shell,
            ctx: &self.entrance.ctx,
            films: around.films,
            game: self.game.as_ref(),
            views: RefCell::new(around.views),
            opening: &self.opening,
            opened: Cell::new(false),
            videos: &self.videos,
            later: &self.later,
        };
        // Whoever waits for one is told by its job.
        let _ = here.begin_films(false);
        // What was done since the last turn is answered first.
        for g in &mut self.all {
            g.answer_waiting(&here);
        }
        let is_driven = shell.session().state().drive.who() == Some(Caller::Person);
        let budget = budget(hidden, is_driven);
        let mut left_now = Vec::new();
        let mut any = false;
        while let Some(left) = budget.checked_sub(start.elapsed()) {
            // Nobody waits before the first call.
            let patience = match (any, hidden) {
                (false, _) => Duration::ZERO,
                // Nor is anything of a picture given away while they drive.
                (true, false) if is_driven => Duration::ZERO,
                (true, true) => left,
                (true, false) => left.min(NEXT),
            };
            let Ok(message) = self.messages.recv_timeout(patience) else {
                break;
            };
            match message {
                Message::Came {
                    who,
                    process,
                    events,
                    round,
                } if round == self.entrance.round => {
                    let seat = Seat::new(&shell.session(), Caller::Connection(who));
                    self.all.push(Joined {
                        who,
                        process,
                        seat,
                        events,
                        waiting: Vec::new(),
                        did: Vec::new(),
                    });
                }
                Message::Came { .. } => {}
                Message::Left(who) => left_now.push(who),
                Message::Call(call) => {
                    any = true;
                    #[cfg(test)]
                    {
                        std::thread::sleep(self.slow.0);
                        self.slow.1 += 1;
                    }
                    // Of somebody who was sent away nothing is run: the answer is dropped, and that is one, too.
                    if let Some(g) = self.all.iter_mut().find(|g| g.who == call.who) {
                        g.run(&here, call);
                    }
                }
            }
        }
        // What others have done, and the person.
        for g in &mut self.all {
            g.seat.notice(&shell.session());
            g.seat
                .take_events()
                .into_iter()
                .for_each(|e| g.events.put(e));
        }
        if self.all.iter().any(|g| !g.waiting.is_empty()) {
            // What they wait for may end without anything to be seen.
            self.entrance
                .ctx
                .request_repaint_after(Duration::from_millis(50));
        }
        let has_opened = here.opened.get();
        left_now.into_iter().for_each(|who| self.part(shell, who));
        has_opened
    }
}

/// A track is open when its ghosts have been read, also those that are switched off: whoever has opened it asks for their times next. That another one was opened meanwhile has ended the job already.
fn end_openings(opening: &RefCell<Vec<(JobId, TrackSource)>>, shell: &Shell) {
    let mut session = shell.session();
    opening.borrow_mut().retain(|(job, track)| {
        if !matches!(session.job(*job), Some(JobState::Running)) {
            return false;
        }
        let race = session.state().race.as_ref();
        let is_it = race.is_some_and(|r| r.source == *track);
        let s = session.state();
        if is_it && (!s.is_ready() || s.unread().next().is_some()) {
            return true;
        }
        let gone = || Error::new(Kind::Cancelled, "another track was opened meanwhile");
        session.end_job(*job, if is_it { Ok(()) } else { Err(gone()) });
        false
    });
}

impl Joined {
    fn answer_waiting(&mut self, here: &Here<'_>) {
        for (waits, answer) in std::mem::take(&mut self.waiting) {
            match self.seat.poll(here, &waits) {
                Some(result) => self.reply(here, &answer, result),
                None => self.waiting.push((waits, answer)),
            }
        }
    }

    fn reply(&mut self, here: &Here<'_>, to: &Sender<Reply>, result: Result<Json, Error>) {
        self.seat.notice(&here.shell.session());
        let events = self.seat.take_events();
        // Whoever asked may not want to know any more.
        let _ = to.send(Reply { result, events });
    }

    fn run(&mut self, here: &Here<'_>, call: Call) {
        {
            let mut stage = lock(&call.stage);
            if matches!(*stage, Stage::Off) {
                return;
            }
            *stage = Stage::Running;
        }
        // A mistake of ours in here is the end of this program's visit, and not of the person's work.
        let begun = catch_unwind(AssertUnwindSafe(|| {
            self.seat
                .begin(here, &call.method, call.params, &call.options)
        }));
        let begun = begun.unwrap_or_else(|_| {
            let text =
                "the toolkit has made a mistake; the app goes on, and you have to join again";
            Begun::Done(Err(Error::new(Kind::Internal, text)))
        });
        // Whoever only asks what would happen has done nothing.
        let is_done = !matches!(begun, Begun::Done(Err(_))) && !call.options.dry_run;
        if is_done && let Some(d) = spec(&call.method).and_then(deed) {
            let opened = here.opening.borrow().last().map(|(_, track)| *track);
            let opened = opened.filter(|_| call.method == "tracks.open");
            let words = match opened {
                Some(track) => format!("{OPENED}{}", track_title(&track)),
                None => d.to_owned(),
            };
            note(&mut self.did, words);
        }
        match begun {
            Begun::Done(result) => self.reply(here, &call.answer, result),
            Begun::Waits(w) => {
                *lock(&call.stage) = Stage::ForJob(w.called_off());
                match self.seat.poll(here, &w) {
                    Some(result) => self.reply(here, &call.answer, result),
                    None => self.waiting.push((w, call.answer)),
                }
            }
        }
    }
}

/// For tests, as a program would call.
#[cfg(test)]
impl Remote {
    pub fn ask(&mut self, method: &str, params: Json) -> Result<Json, Error> {
        self.call(method, params, &Options::default(), &tmds_rpc::never)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever a program can change is said in words of its own, and never by the name of a command.
    #[test]
    fn every_change_has_words() {
        for s in tmds_session::specs() {
            let said = deed(s);
            // A video is none in the project, and the person wants to know of it all the same.
            let is_nothing = s.changes() == "nothing" && s.name != "video.export";
            let changes = s.kind != CommandKind::Query && !is_nothing;
            assert_eq!(said.is_some(), changes, "{}", s.name);
            assert!(said.is_none_or(|w| !w.contains('.')), "{}", s.name);
        }
    }

    #[test]
    fn the_last_things_are_remembered() {
        let mut did = Vec::new();
        for d in [
            "opened Stadium A1",
            "played",
            "opened Stadium B1",
            "drove",
            "played",
        ] {
            note(&mut did, d.into());
        }
        assert_eq!(did, ["opened Stadium B1", "drove", "played"]);
        for d in ["changed ghosts", "changed runs"] {
            note(&mut did, d.into());
        }
        assert_eq!(did, ["drove", "played", "changed ghosts", "changed runs"]);
    }
}
