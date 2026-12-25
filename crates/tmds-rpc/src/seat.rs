//! One caller's place in a studio: what they are told of, and the commands that need more than a session. It has no files, whoever sits here: those are
//! in [`crate::Desk`], in the program that the person has started with rights.
//!
//! Nothing here waits. A call is begun, and if it starts something that takes time, whoever holds the session looks again later ([`Seat::poll`]): the
//! app does so once in a turn, a studio without a window works until it is done.

use std::cell::RefMut;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tmds_core::tracks::{TrackKind, TrackSource};
use tmds_models::Light;
use tmds_models::wanted::{self, Refused, Wishes};
use tmds_session::{
    Answer, AppHello, Caller, CommandKind, CommandsGet, CommandsList, Error, EventName,
    EventsSubscribe, JobId, JobState, JobsCancel, JobsWait, Kind, ModelLight, ModelsExport, Moment,
    Options, Session, Spec, TracksGet, TracksList, TracksLook, TracksOpen, Waiting, can_drive,
    clean_text, read, spec, specs, to_base64, track_title,
};

use crate::desk::{API, Rights};
use crate::folders;
use crate::headless::{Tracks, environment, failed, kind};
use crate::help::{help, leave_out_names};
use crate::picture::Look;

/// Who holds a session, and has the game.
pub trait Host {
    fn session(&self) -> RefMut<'_, Session>;

    /// # Errors
    /// `not_now`: no game is open.
    fn tracks(&self) -> Result<&dyn Tracks, Error>;

    /// Opens a track, and gives the job that is done when its ghosts have been read. `balloon`: `None` if nobody has said.
    ///
    /// # Errors
    /// The track's, or no game is open.
    fn open(&self, track: TrackSource, balloon: Option<u8>) -> Result<JobId, Error>;

    /// Whether [`Host::open`] opens such a track.
    fn can_open(&self, track: &TrackSource) -> bool {
        can_drive(track)
    }

    /// What cars drive on where the open track lies, with these balloons.
    ///
    /// # Errors
    /// No track is open, or it cannot be driven on.
    fn world(&self, balloon: u8) -> Result<tmds_sim::World, Error>;

    /// What a video would come to, by the parameters of `video.get_plan`. `not_ready`: it is asked again.
    ///
    /// # Errors
    /// The command's. Only the app can draw one.
    fn video_plan(&self, _params: &Json) -> Result<Json, Error> {
        Err(needs_app())
    }
}

/// Something that has changed, for whoever wants to know.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub method: String,
    pub params: Json,
}

/// What is compared to notice that something has changed.
#[derive(Clone, PartialEq)]
struct Seen {
    revision: u64,
    track: Option<String>,
    playback: (bool, u64),
}

impl Seen {
    fn of(session: &Session) -> Self {
        let s = session.state();
        Self {
            revision: session.revision(),
            track: s.race.as_ref().map(|r| r.source.name()),
            playback: (
                s.stage.transport.playing,
                s.stage.transport.ticks().to_bits(),
            ),
        }
    }
}

/// While the clock runs, it is told of so often and no more.
const RUNNING: Duration = Duration::from_millis(250);

/// How a call has begun.
pub enum Begun {
    Done(Result<Json, Error>),
    Waits(Waits),
}

/// A call that is answered when something is done.
pub struct Waits {
    method: &'static str,
    names: bool,
    on: On,
}

enum On {
    Call(Waiting),
    Track(JobId, TrackSource),
    Job(JobId),
    /// Everything of this caller's that is being worked on.
    All,
    /// What a video would come to, until that is known. With the parameters.
    Plan(Json),
}

impl Waits {
    pub fn job(&self) -> Option<JobId> {
        match &self.on {
            On::Call(w) => Some(w.job),
            On::Track(id, _) | On::Job(id) => Some(*id),
            On::All | On::Plan(_) => None,
        }
    }

    /// What is said to whoever does not want to wait any more. The job goes on.
    pub fn called_off(&self) -> Error {
        let e = called_off();
        match self.job() {
            Some(job) => e.with("job", job.to_string()),
            None => e,
        }
    }
}

/// The longest name of a caller, in letters.
pub(crate) const MAX_CALLER: usize = 40;

pub struct Seat {
    who: Caller,
    /// Tells this studio from every other one.
    id: String,
    /// What the caller has said they are called.
    name: Option<String>,
    wanted: BTreeSet<EventName>,
    seen: Seen,
    /// When the clock was told of last.
    told: Option<Instant>,
    /// Jobs of this caller that nobody has waited for.
    jobs: Vec<JobId>,
    events: Vec<Event>,
}

impl Seat {
    pub fn new(session: &Session, who: Caller) -> Self {
        Self {
            who,
            id: folders::random()[..12].to_owned(),
            name: None,
            wanted: BTreeSet::new(),
            seen: Seen::of(session),
            told: None,
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn who(&self) -> Caller {
        self.who
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Begins a call.
    pub fn begin(
        &mut self,
        host: &dyn Host,
        method: &str,
        params: Json,
        options: &Options,
    ) -> Begun {
        match self.begun(host, method, params, options) {
            Ok(b) => b,
            Err(e) => Begun::Done(Err(e)),
        }
    }

    fn begun(
        &mut self,
        host: &dyn Host,
        method: &str,
        mut params: Json,
        options: &Options,
    ) -> Result<Begun, Error> {
        let spec = known(method)?;
        if params.is_null() {
            params = json!({});
        }
        not_for_programs(spec.name, &params, host.session().has_window())?;
        Rights::default().check(&spec.needs(&mut params))?;
        if spec.of_the_host {
            return self.of_the_host(host, spec, params, options);
        }
        let began = host
            .session()
            .call_from_outside(self.who, spec.name, params, options);
        let mut answer = match began {
            Answer::Now(a) => a?,
            Answer::Later(w) => {
                return Ok(Begun::Waits(Waits {
                    method: spec.name,
                    names: options.names,
                    on: On::Call(w),
                }));
            }
        };
        if !options.waits() {
            self.remember(&answer);
        }
        if !options.names {
            leave_out_names(spec.name, &mut answer);
        }
        Ok(Begun::Done(Ok(answer)))
    }

    /// Nobody waits for the job of this answer, so its end is told, if somebody wants to know.
    fn remember(&mut self, answer: &Json) {
        let job = serde_json::from_value(answer["job"].clone());
        if let Ok(job) = job
            && answer["state"] == "running"
        {
            self.jobs.push(job);
        }
    }

    /// Whether something goes on that this caller has begun. The session does not know who has opened a track.
    fn has_work(&self, session: &Session) -> bool {
        let runs = |id: &JobId| matches!(session.job(*id), Some(JobState::Running));
        session.works_for(self.who) || self.jobs.iter().any(runs)
    }

    /// The answer to a call that waits, once there is one.
    pub fn poll(&self, host: &dyn Host, w: &Waits) -> Option<Result<Json, Error>> {
        if let On::Plan(params) = &w.on {
            let plan = host.video_plan(params);
            return Some(plan).filter(|p| !is_not_ready(p));
        }
        let session = host.session();
        let mut answer = match &w.on {
            On::Call(waiting) => session.answer_of(waiting)?,
            // In the app others have work going on, too, and that is not waited for.
            On::All if session.has_window() && self.has_work(&session) => return None,
            On::All if !session.has_window() && session.is_busy() => return None,
            On::All | On::Plan(_) => Ok(json!({ "state": "done" })),
            On::Job(id) | On::Track(id, _) => match session.job(*id) {
                Some(JobState::Running) => return None,
                Some(JobState::Failed(e)) => Err(e.clone().with("job", id.to_string())),
                Some(JobState::Done) | None => Ok(match &w.on {
                    On::Track(_, track) => opened(&session, *id, *track),
                    _ => {
                        let made = session.made(*id).map(|g| g.to_string());
                        let file = session.made_file(*id).and_then(tmds_session::last_part);
                        json!({ "job": id.to_string(), "state": "done", "ghost": made, "file": file })
                    }
                }),
            },
        };
        if let Ok(a) = &mut answer
            && !w.names
        {
            leave_out_names(w.method, a);
        }
        Some(answer)
    }

    /// What has changed since the last call, for whoever has asked to be told.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Looks for what has changed, whoever has changed it.
    pub fn notice(&mut self, session: &Session) {
        let mut now = Seen::of(session);
        let was = &self.seen;
        let mut tell = |e: EventName, params: Json| {
            if self.wanted.contains(&e) {
                self.events.push(Event {
                    method: e.name().into(),
                    params,
                });
            }
        };
        if now.track != was.track {
            tell(EventName::Track, json!({ "track": now.track }));
        }
        if now.revision != was.revision {
            let by = session.changed_by().map(|c| c.to_string());
            tell(
                EventName::Document,
                json!({ "revision": now.revision, "by": by }),
            );
        }
        if now.playback != was.playback {
            // It runs on, as it did before: that is told now and then.
            let is_same = now.playback.0 && was.playback.0;
            if is_same && self.told.is_some_and(|t| t.elapsed() < RUNNING) {
                now.playback = was.playback;
            } else {
                self.told = Some(Instant::now());
                let (playing, step) = (now.playback.0, f64::from_bits(now.playback.1));
                tell(
                    EventName::Playback,
                    json!({ "step": step, "playing": playing }),
                );
            }
        }
        self.jobs.retain(|id| {
            let state = session.job(*id);
            if matches!(state, Some(JobState::Running)) {
                return true;
            }
            let state = state.map_or("done", word);
            let made = session.made(*id).map(|g| g.to_string());
            tell(
                EventName::Jobs,
                json!({ "job": id.to_string(), "state": state, "ghost": made }),
            );
            false
        });
        self.seen = now;
    }

    // --- what needs more than a session ---------------------------------------------------------------------

    fn of_the_host(
        &mut self,
        host: &dyn Host,
        spec: &'static Spec,
        params: Json,
        options: &Options,
    ) -> Result<Begun, Error> {
        if options.dry_run && spec.kind != CommandKind::Query {
            let text = "only edits and what writes a file can say what they would do";
            return Err(Error::unavailable("no_dry_run", text));
        }
        let now = host.session().revision();
        if options.if_revision.is_some_and(|r| r != now) {
            let e = Error::new(Kind::Conflict, "the project has been changed since then");
            return Err(e.with("why", "revision").with("revision", now));
        }
        host.session().may_take_long(self.who, spec.name)?;
        let waits = |on: On| {
            Ok(Begun::Waits(Waits {
                method: spec.name,
                names: options.names,
                on,
            }))
        };
        let answer = match spec.name {
            "app.hello" => self.hello(host, read(params)?),
            "commands.list" => Ok(list(&read(params)?, host.session().has_window())),
            "commands.get" => get(&read(params)?, host.session().has_window()),
            "jobs.wait" => {
                let JobsWait { job } = read(params)?;
                let Some(job) = job else {
                    return waits(On::All);
                };
                if host.session().job(job).is_none() {
                    return Err(Error::new(Kind::NotFound, "there is no such job"));
                }
                return waits(On::Job(job));
            }
            "events.subscribe" => {
                let EventsSubscribe { events } = read(params)?;
                self.wanted = events.into_iter().collect();
                let names: Vec<&str> = self.wanted.iter().map(|e| e.name()).collect();
                Ok(json!({ "events": names }))
            }
            "jobs.cancel" => {
                let JobsCancel { job } = read(params)?;
                let mut session = host.session();
                session.cancel_job(self.who, job)?;
                let state = session.job(job).map_or("done", word);
                Ok(json!({ "job": job.to_string(), "state": state }))
            }
            "video.get_plan" => {
                let plan = host.video_plan(&params);
                if options.waits() && is_not_ready(&plan) {
                    return waits(On::Plan(params));
                }
                plan
            }
            // One that comes in a batch, or alone in a script: whatever it could mean is done already.
            "calls.cancel" => {
                read::<tmds_session::CallsCancel>(params)?;
                Ok(json!({ "asked_to_stop": 0 }))
            }
            "tracks.list" => tracks_list(host, &read(params)?),
            "tracks.get" => tracks_get(host, &read(params)?),
            "tracks.look" => tracks_look(host, read(params)?),
            "tracks.open" => {
                let TracksOpen { track, balloon } = read(params)?;
                let balloon = balloon.map(|b| {
                    let balloon = u8::try_from(b).ok().filter(|b| *b <= 2);
                    balloon.ok_or_else(|| Error::out_of_range("balloon", 0.0, 2.0))
                });
                let balloon = balloon.transpose()?;
                host.session().may_change(self.who, spec)?;
                let job = host.open(track.0, balloon)?;
                if options.waits() {
                    return waits(On::Track(job, track.0));
                }
                let answer = opened(&host.session(), job, track.0);
                self.remember(&answer);
                Ok(answer)
            }
            "models.export" => models_export(host, self.who, params),
            "library.list" => {
                let text = "the library is read by the program that the person has started";
                Err(Error::unavailable("no_library", text))
            }
            _ => Err(Error::new(Kind::Internal, "the command is not connected")),
        };
        Ok(Begun::Done(answer))
    }

    fn hello(&mut self, host: &dyn Host, p: AppHello) -> Result<Json, Error> {
        if p.api.as_ref().is_some_and(|theirs| !fits(theirs)) {
            let text = format!("this toolkit speaks version {API} of the interface");
            return Err(Error::unavailable("other_version", text).with("api", API));
        }
        if let Some(name) = p.name {
            let name = clean_text(&name);
            if !(1..=MAX_CALLER).contains(&name.chars().count()) {
                return Err(Error::invalid("a name has 1 to 40 letters").with("field", "name"));
            }
            self.name = Some(name);
        }
        let session = host.session();
        let window = session.has_window();
        let driver = session.state().drive.who().map(|w| w.to_string());
        Ok(json!({
            "api": API,
            "version": env!("CARGO_PKG_VERSION"),
            "studio": if window { "joined" } else { "own" },
            "session": self.id,
            "you": self.who.to_string(),
            "window": window,
            "game": host.tracks().is_ok(),
            "track": session.state().race.as_ref().map(|r| r.source.name()),
            "revision": session.revision(),
            "changes_by_others": session.changes_by_others(self.who),
            "driver": driver,
            "rights": { "read": [], "write": [], "overwrite": false, "library": false },
        }))
    }
}

/// What counts of a version of the interface. Below 1.0 the second number counts like the first one does later.
fn counts(api: &str) -> Option<(u32, u32)> {
    let mut n = api.split('.').map(|n| n.parse::<u32>().ok());
    let (first, second) = (n.next().flatten()?, n.next().unwrap_or(Some(0))?);
    Some(if first == 0 { (0, second) } else { (first, 0) })
}

/// Whether somebody with this version of the interface understands us.
pub(crate) fn fits(api: &str) -> bool {
    counts(api).is_some() && counts(api) == counts(API)
}

/// Says which of the two is the old one, and what to do. `api`, `version`: the app's.
pub(crate) fn which_is_older(api: &str, version: &str) -> String {
    let numbers = |v: &str| -> Vec<u32> { v.split('.').map(|n| n.parse().unwrap_or(0)).collect() };
    let ours = env!("CARGO_PKG_VERSION");
    let (theirs, own) = (
        (counts(api), numbers(version)),
        (counts(API), numbers(ours)),
    );
    let both = format!(
        "the app is version {}, this tmds {ours}",
        clean_text(version)
    );
    match theirs.cmp(&own) {
        std::cmp::Ordering::Greater => {
            format!("this tmds is the older one ({both}). Get the tmds that belongs to the app")
        }
        std::cmp::Ordering::Less => format!("the app is the older one ({both}). Update the app"),
        std::cmp::Ordering::Equal => {
            format!("they were built differently ({both}). Take both from the same release")
        }
    }
}

fn is_not_ready(answer: &Result<Json, Error>) -> bool {
    matches!(answer, Err(e) if e.kind == Kind::NotReady)
}

fn needs_app() -> Error {
    let text =
        "a video is drawn by the app, and this studio has no window: use Save as video there";
    Error::unavailable("needs_app", text)
}

/// What a program cannot do yet where it has joined the app, each with a sentence that says what can be done instead. **Whatever nobody has thought through for a
/// project that a person works in belongs here,** and not into the app untried (`docs/studio/scripting.md` 8.6). And what needs the app, without it.
///
/// # Errors
/// `unavailable`, for these commands.
pub(crate) fn not_for_programs(method: &str, params: &Json, joined: bool) -> Result<(), Error> {
    if !joined {
        return match method {
            "video.get_plan" | "video.export" => Err(needs_app()),
            _ => Ok(()),
        };
    }
    let text = match method {
        "video.export" => {
            "programs cannot save videos yet: ask the person to press Save as video in the app, which saves what is on the screen"
        }
        "models.export" => {
            "programs cannot save 3D models out of the app yet: do it in a studio of your own, without joining, or ask the person to press Save as 3D model"
        }
        m if m.starts_with("build.") => {
            "tracks and puzzles that are built in the app are the person's for now: build in a studio of your own, without joining"
        }
        m if m.starts_with("own.") => {
            "blocks that are changed in the app are the person's for now: change them in a studio of your own, without joining"
        }
        "drive.start" if !params["run_up_steps"].is_null() => {
            "beginning at full speed belongs to the block editor, which is the person's for now: leave run_up_steps out"
        }
        "drive.start" if !params["place"].is_null() => {
            "trying a track from any place belongs to the builder, which is the person's for now: leave place out"
        }
        _ => return Ok(()),
    };
    Err(Error::unavailable("the_persons", text))
}

/// Whether a program that has joined cannot use this command at all.
pub(crate) fn is_refused(method: &str) -> Option<String> {
    let e = not_for_programs(method, &Json::Null, true).err()?;
    Some(e.message)
}

/// A 3D model, as the bytes of its file.
fn models_export(host: &dyn Host, who: Caller, params: Json) -> Result<Json, Error> {
    let p: ModelsExport = read(params)?;
    let own = host.session().own_track(&p.what, who);
    let own = own.transpose().map_err(|e| e.with("field", "what"))?;
    let what = crate::what(&p.what);
    if own.is_none() && what.is_none() {
        let text = format!("what: name {}", wanted::EXAMPLES);
        return Err(Error::invalid(text).with("field", "what"));
    }
    let wishes = Wishes {
        raised: p.raised,
        distance: p.distance,
        collision: p.collision,
        landscape: p.landscape,
        time_of_day: p.time_of_day.map(Into::into),
    };
    let game = host.tracks()?;
    let made = match (&own, &what) {
        (Some(track), _) => game.model_of_own(track, &wishes),
        (None, Some(what)) => game.model(what, &wishes),
        (None, None) => Err(Refused::NotFound("there is no such thing".into())),
    };
    let made = made.map_err(|e| match e {
        Refused::NotFound(why) => Error::new(Kind::NotFound, why),
        Refused::Wish(why) => Error::invalid(why),
        Refused::Unreadable(why) => failed(why),
    })?;
    // Never a file with something missing that nobody was told of.
    if let Some(problem) = made.problems.first() {
        return Err(failed(problem.clone()));
    }
    let light = match p.light {
        ModelLight::Game => Light::Game,
        ModelLight::Program => Light::Program,
    };
    let file = made.write(light, made.first_look());
    let file = file.map_err(|e| failed(e.to_string()))?;
    Ok(
        json!({ "name": made.name, "triangles": file.triangles, "lost": file.lost, "bytes": to_base64(&file.bytes) }),
    )
}

/// The command, or that there is none.
pub(crate) fn known(method: &str) -> Result<&'static Spec, Error> {
    spec(method).ok_or_else(|| {
        Error::new(
            Kind::NoSuchCommand,
            "there is no such command; commands.list has them all",
        )
    })
}

pub(crate) fn called_off() -> Error {
    Error::new(Kind::Cancelled, "this call was called off")
}

fn opened(session: &Session, job: JobId, track: TrackSource) -> Json {
    let ghosts = session.state().race.iter().flat_map(|r| &r.ghosts);
    let ghosts: Vec<String> = ghosts.map(|g| g.key.to_string()).collect();
    let state = session.job(job).map_or("done", word);
    json!({ "job": job.to_string(), "state": state, "track": track.name(), "name": track_title(&track), "ghosts": ghosts })
}

fn tracks_list(host: &dyn Host, p: &TracksList) -> Result<Json, Error> {
    let all = host.tracks()?.list().into_iter().filter_map(|t| {
        // Of platform and puzzle tracks only the file says it: tracks.get.
        let env = t.folder_environment;
        let has_ghosts = t.kind == TrackKind::Race;
        let there = p.environment.is_none_or(|w| env.is_some_and(|e| w.is(e)));
        let fits = there && (has_ghosts || !p.with_ghosts);
        let env = env.map(environment);
        fits.then(|| json!({ "track": t.name(), "name": track_title(&t), "environment": env, "kind": kind(t.kind), "has_ghosts": has_ghosts, "can_drive": host.can_open(&t) }))
    });
    Ok(json!({ "tracks": all.collect::<Vec<_>>() }))
}

fn tracks_get(host: &dyn Host, p: &TracksGet) -> Result<Json, Error> {
    let open = host.session().state().race.as_ref().map(|r| r.source);
    let track = p.track.map(|t| t.0).or(open);
    let track = track.ok_or_else(|| Error::needs("track", "no track is open: say which one"))?;
    let mut about = host.tracks()?.about(track)?;
    about["open"] = (open == Some(track)).into();
    Ok(about)
}

/// The open track from above, as a PNG, and in numbers what is where on it.
fn tracks_look(host: &dyn Host, p: TracksLook) -> Result<Json, Error> {
    let at: Option<Moment> = p.at;
    let look = Look {
        at,
        centre_m: p.centre_m,
        radius_m: p.radius_m,
        size_px: p.size_px,
    };
    let session = host.session();
    let race = session.state().race.as_ref();
    let race = race.ok_or_else(|| Error::needs("track", "no track is open"))?;
    let world = match race.world() {
        Some(w) => w.clone(),
        None => host.world(race.balloon)?,
    };
    let (png, mut told) = crate::picture::draw(session.state(), &world, &look)?;
    told["png"] = to_base64(&png).into();
    Ok(told)
}

fn word(s: &JobState) -> &'static str {
    match s {
        JobState::Running => "running",
        JobState::Done => "done",
        JobState::Failed(_) => "failed",
    }
}

/// The commands that fit, with a sentence each.
fn list(p: &CommandsList, joined: bool) -> Json {
    let words: Vec<String> = p
        .find
        .iter()
        .flat_map(|f| f.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    let fits = |s: &&Spec| {
        let in_group = p
            .group
            .as_ref()
            .is_none_or(|g| s.name.split('.').next() == Some(g));
        let text = format!("{} {}", s.name, s.words()).to_lowercase();
        let is_there = !joined || is_refused(s.name).is_none();
        is_there && in_group && words.iter().all(|w| text.contains(w.as_str()))
    };
    let one = |s: &Spec| json!({ "method": s.name, "changes": s.changes(), "undo": s.can_be_undone(), "words": first_sentence(&s.words()) });
    let all: Vec<Json> = specs().filter(fits).map(one).collect();
    json!({ "commands": all })
}

/// Up to the first full stop that ends a sentence.
pub fn first_sentence(text: &str) -> &str {
    text.find(". ").map_or(text, |at| &text[..=at])
}

/// Everything about a command.
fn get(p: &CommandsGet, joined: bool) -> Result<Json, Error> {
    let found = spec(&p.method).and_then(|s| Some((s, help(s.name)?)));
    let (s, h) = found.ok_or_else(|| {
        Error::new(
            Kind::NotFound,
            "there is no such command; commands.list has them all",
        )
    })?;
    let example: Json = serde_json::from_str(h.example).unwrap_or_default();
    let refused = joined.then(|| is_refused(s.name)).flatten();
    let needs = refused.or_else(|| h.place.words().map(str::to_owned));
    Ok(json!({
        "method": s.name,
        "changes": s.changes(),
        "undo": s.can_be_undone(),
        "words": s.words(),
        "params": s.schema(),
        "options": Options::schema(),
        "returns": h.returns,
        "example": { "method": s.name, "params": example },
        "dry_run": s.has_dry_run(),
        "needs": needs,
        "strangers": h.strangers,
    }))
}
