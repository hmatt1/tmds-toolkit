//! The state, and the one place where it changes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, MedalGhost};
use tmds_core::tracks::{Track, TrackSource, fx};

use crate::build::{BlockKit, Building, BuiltTrack, DrivenOn, Finished};
use crate::cameras::{CameraChoice, Following};
use crate::clock::{Sight, Transport};
use crate::commands::{
    Also, Around, Command, Edit, JobCx, Redone, Start, Undone, View, ViewCx, call_command,
    call_query,
};
use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{Check, Driving, Ended, Preparing, UpTo, Wheel};
use crate::error::{Error, Kind};
use crate::film::{FilmMade, OffBy};
use crate::history::{By, Caller, Hands, History};
use crate::jobs::{Ask, Import, JobId, JobState, Jobs, Outcome, Over, Slice, Target, What, gone};
use crate::kept::{Drives, LastDrive, Stored};
use crate::keys::Keys;
use crate::names::GhostKey;
use crate::own::{GhostFile, MAX_SHOWN};
use crate::physics::{KeptDrive, KeptNear, Lab};
use crate::race::{Driver, Ground, Origin, Race, Recording};
use crate::registry::CommandKind;
use crate::runs::{Driven, Run};
use crate::shape::{Options, Visit};
use crate::sounds::{Loudness, Motions, Working};
use crate::studio::{Build, Report};

/// What the undo steps may take, in bytes; less on the web, where all memory is that of one page.
const HISTORY_LIMIT: usize = if cfg!(target_arch = "wasm32") {
    32 << 20
} else {
    128 << 20
};

/// How the view behind the followed car has been turned by hand, on top of the game's camera. `camera.set` has the limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behind {
    /// Radians.
    pub yaw: f32,
    pub pitch: f32,
    /// Times the game's distance.
    pub distance: f32,
}

impl Behind {
    /// The nearest and the farthest.
    pub const DISTANCES: (f32, f32) = (0.5, 8.0);
}

impl Default for Behind {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            distance: 1.0,
        }
    }
}

/// What view commands change. It is not undone.
#[derive(Clone, Debug)]
pub struct Stage {
    pub transport: Transport,
    /// The ghost the clock, the details and the camera are about; see [`State::focus`].
    pub followed: GhostKey,
    pub behind: Behind,
    /// The ghosts that `ghosts.select` has chosen, for whatever is to be done with all of them.
    pub selected: BTreeSet<GhostKey>,
    /// Which camera goes with the car, and what it does by itself. The person's own, whatever is open.
    pub cameras: CameraChoice,
    /// The ghost whose timeline is open, with its buttons or its steering.
    pub timeline: Option<GhostKey>,
    /// The person's own, whatever is open.
    pub sound: Loudness,
    /// The physics lab. The person's own, too.
    pub lab: Lab,
    /// How trainings are shown at first. The person's own, too.
    pub crowds: crate::CrowdTaste,
    /// How often the horn's button has been pressed: whoever listens sounds it when this has grown.
    pub(crate) horns: u64,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            transport: Transport::default(),
            followed: GhostKey::Medal(Medal::Gold),
            behind: Behind::default(),
            selected: BTreeSet::new(),
            cameras: CameraChoice::default(),
            timeline: None,
            sound: Loudness::default(),
            lab: Lab::default(),
            crowds: crate::CrowdTaste::default(),
            horns: 0,
        }
    }
}

/// Everything a view can read.
#[derive(Default)]
pub struct State {
    pub doc: Document,
    /// The ghosts of the open track, if it has any.
    pub race: Option<Race>,
    /// The tries of trainings on it ([`crate::crowd`]).
    pub(crate) crowds: Vec<crate::Crowd>,
    pub stage: Stage,
    /// The numbers of ghosts that are being imported, each with its job. They are in no list yet.
    pub coming: BTreeMap<u32, JobId>,
    /// What is known of the buttons of the project's ghosts, by their numbers. A ghost's file never changes, so neither does this.
    pub checks: BTreeMap<u32, Check>,
    /// Whether the person has undone something that can be done again.
    pub can_redo: bool,
    /// Runs as they were when the person saved them as a file.
    pub(crate) saved_runs: BTreeMap<u32, Arc<Run>>,
    /// What the runs of the document come to, by their numbers.
    pub(crate) runs: BTreeMap<u32, Driven>,
    /// What can be heard of the ghosts.
    pub(crate) motions: Motions,
    /// The ghost whose steps are looked at in the physics lab.
    pub(crate) kept_drive: KeptDrive,
    /// The same of one without buttons.
    pub(crate) kept_near: KeptNear,
    /// Who drives, if somebody does.
    pub drive: Driving,
    /// What the last drive has come to, until the next one or until somebody has seen it.
    pub ended: Option<Ended>,
    /// The keys for driving. They are the person's, whatever game is open.
    pub keys: Keys,
    /// The person's last finished drive that they have not kept.
    pub last: Option<LastDrive>,
    /// Those before it that are held, too ([`State::held`]).
    pub(crate) earlier: Vec<LastDrive>,
    /// How many have been held in this window ([`LastDrive::id`]).
    pub(crate) held_so_far: u64,
    /// Those that the host stores by itself.
    pub(crate) finished: crate::finished::Finished,
    /// Whom the person races, and their best.
    pub(crate) rivals: crate::rival::Rivals,
    /// How often they have begun, and how.
    pub(crate) tries: crate::tries::Tries,
    /// The kept drives that undo has taken away, the last one at the end. They are nowhere else.
    pub undone: Vec<LastDrive>,
    /// The numbers of kept drives, and which of them are nowhere but here.
    pub(crate) drives: BTreeSet<u32>,
    /// See [`State::kept_last`].
    pub(crate) kept_last: Option<(u64, u32)>,
    pub(crate) unsaved: BTreeSet<u32>,
    /// Those that the person has as a file.
    pub(crate) saved: BTreeSet<u32>,
    /// See [`State::stored`].
    pub(crate) stored: BTreeMap<u32, Stored>,
    /// See [`State::is_binned`].
    pub(crate) binned: BTreeSet<u32>,
    /// See [`State::is_still_kept`].
    pub(crate) still_kept: BTreeSet<u32>,
    /// The numbers of ghosts that the host has brought out of its storage ([`Session::bring_ghost`]).
    pub(crate) brought: BTreeSet<u32>,
    /// The numbers of copies of ghosts, and whether anybody outside this session has the file ([`Session::set_copy_known`]).
    pub(crate) copies: BTreeMap<u32, bool>,
    /// The numbers of kept drives and runs that a program has driven or put together, whoever has kept them.
    pub(crate) by_program: BTreeSet<u32>,
    /// Runs that were kept as they were copied: the bytes of the ghost whose drive they still are.
    pub(crate) same_drive: BTreeMap<u32, std::sync::Arc<[u8]>>,
    /// The ghost that the followed one is compared with, if the view has said so.
    pub(crate) compared: Option<GhostKey>,
    /// See [`Session::drives_are_named`].
    pub(crate) named: u32,
    /// Ghosts of the open track that are only in the host's storage: there are too many to show them all.
    pub older: usize,
    /// Chosen keys are there the next time, too.
    pub keys_last: bool,
    /// See [`Session::set_today`].
    pub(crate) today: Option<u32>,
    /// What programs have done to what is the person's.
    pub(crate) guests: crate::guests::Guests,
    /// The tracks that are built here, beside what undo knows of them.
    pub building: Building,
    /// Grows with every change but the running clock.
    pub revision: u64,
    /// What could be seen in the last turn.
    pub(crate) seen: Report,
}

impl State {
    pub(crate) fn sight(&self) -> Sight<'_> {
        Sight {
            race: self.race.as_ref(),
            doc: &self.doc,
            followed: self.stage.followed,
            selected: &self.stage.selected,
            coming: &self.coming,
            crowds_end: crate::crowd::crowds_end(&self.crowds),
        }
    }

    /// The ghost that is followed: the chosen one, or the best one shown.
    pub fn focus(&self) -> Option<(GhostKey, &Arc<Driver>)> {
        self.race.as_ref()?.focus(&self.doc, self.stage.followed)
    }

    pub fn is_ready(&self) -> bool {
        self.sight().is_ready()
    }

    /// The ghosts of the open track that are still being read, or are about to be, also those that are switched off: [`Self::is_ready`] is only about what can be
    /// seen. Not a run that is still being driven: it has no file yet.
    pub fn unread(&self) -> impl Iterator<Item = GhostKey> + '_ {
        let ghosts = self.race.iter().flat_map(|r| &r.ghosts);
        let unread = ghosts.filter(|e| match (&e.recording, e.key) {
            (Recording::Reading(_), _) | (Recording::Waiting, GhostKey::Medal(_)) => true,
            (Recording::Waiting, GhostKey::Number(n)) => {
                self.doc.file(n).is_some() || self.doc.copy_of(n).is_some()
            }
            (Recording::Ready(_) | Recording::Failed(_), _) => false,
        });
        unread.map(|e| e.key)
    }

    /// Why the clock stands although it is playing: `loading`, `held`, `hidden`, `no_picture`. Right after a command, too, not only
    /// after the next turn.
    pub fn waiting(&self) -> Option<&'static str> {
        let t = &self.stage.transport;
        t.playing
            .then(|| t.hindrance(self.sight(), self.seen))
            .flatten()
    }

    /// Where the timeline begins: at 0, or before it with a ghost that starts earlier.
    pub fn start(&self) -> f64 {
        self.sight().start()
    }

    /// The step a ghost is at itself, with its offset.
    pub fn own_ticks(&self, key: GhostKey) -> f64 {
        let ticks = self.stage.transport.ticks();
        let entry = self.race.as_ref().and_then(|r| r.entry(key));
        entry.map_or(ticks, |e| e.own_ticks(ticks))
    }

    /// Where the last recording shown ends.
    pub fn end(&self) -> f64 {
        self.sight().end()
    }

    /// Where the followed car is, in u, or the one that is driven.
    pub fn focus_position(&self) -> Option<[f32; 3]> {
        if let Some(w) = self.drive.wheel() {
            return Some(w.position());
        }
        let t = &self.stage.transport;
        let (key, d) = self.focus()?;
        let pose = d.ghost.pose_at(self.own_ticks(key), t.interpolation())?;
        Some(pose.matrix.m[3].map(|v| fx::to_f64(v) as f32))
    }

    /// What a picture of it depends on: equal means the same picture.
    pub fn picture_key(&self) -> (u64, u64, u8) {
        let moment = self.stage.transport.moment().to_bits();
        // Whoever stops the race sees what blinks and what is white otherwise.
        let stands = u8::from(self.stands()) << 7;
        (self.revision, moment, self.white_for_a_person() | stands)
    }
}

/// What an import is called in the list of steps.
fn import_words(number: u32) -> String {
    format!("Import {}", GhostKey::Number(number))
}

/// What comes of a call from outside.
pub enum Answer {
    Now(Result<Json, Error>),
    /// When its job is done.
    Later(Waiting),
}

/// A call that waits for its job: [`Session::answer_of`].
pub struct Waiting {
    pub job: JobId,
    answer: Json,
}

fn not_connected<T>() -> Result<T, Error> {
    Err(Error::new(Kind::Internal, "the command is not connected"))
}

pub struct Session {
    state: State,
    history: History,
    jobs: Jobs,
    /// Races opened so far.
    races: u64,
    /// Crowds opened so far.
    crowds: u32,
    /// The number of the project's last ghost. It only grows: undoing an import does not free it.
    ghosts: u32,
    /// Drives that were kept and that the host has not been told of.
    fresh: Vec<u32>,
    /// What went wrong with a job of the person's, for the app to say.
    troubles: Vec<Error>,
    /// The ghost or run that each caller has made last.
    made_last: BTreeMap<Caller, u32>,
    /// Nobody looks and no real time goes by ([`Session::without_window`]).
    has_no_window: bool,
    /// Who is asking just now.
    asker: Caller,
    pub(crate) drives: Drives,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            state: State::default(),
            history: History::new(HISTORY_LIMIT),
            jobs: Jobs::default(),
            races: 0,
            crowds: 0,
            ghosts: 0,
            fresh: Vec::new(),
            troubles: Vec::new(),
            made_last: BTreeMap::new(),
            has_no_window: false,
            asker: Caller::Person,
            drives: Drives::default(),
        }
    }
}

/// The document, the records of its tracks, what time it is, the layouts with a drive, and the number of the last version.
type WithDrives<'a> = (
    &'a Document,
    &'a mut BTreeMap<u32, crate::build::Record>,
    u64,
    DrivenOn<'a>,
    &'a mut u64,
);

impl State {
    /// `was`: the document before the edit. A drive that is taken away in the same moment still counts.
    fn with_drives(&mut self, was: &Document) -> WithDrives<'_> {
        let ghosts =
            |d: &Document| -> Vec<TrackSource> { d.own_ghosts().map(|(_, f)| f.track).collect() };
        let held = self.last.iter().chain(&self.earlier).chain(&self.undone);
        let here = held.map(|d| d.track).chain(ghosts(was));
        let here: Vec<TrackSource> = here.chain(ghosts(&self.doc)).collect();
        let b = &mut self.building;
        let drives = DrivenOn::new(b.kit.as_deref(), &b.driven, here.into_iter());
        (&self.doc, &mut b.records, b.now, drives, &mut b.versions)
    }
}

impl Session {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// Runs a command that a view has sent.
    ///
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    pub fn run(&mut self, by: impl Into<By>, command: Command) -> Result<(), Error> {
        let by = by.into();
        let presets = match &command {
            Command::EffectsSet(c) if by.who == Caller::Person => {
                Some((c.preset.is_some(), c.seen.is_some()))
            }
            _ => None,
        };
        self.noting(by.who, |s| command.run(s, by))?;
        if let Some((heard, seen)) = presets.filter(|p| p.0 || p.1) {
            self.effects_are_mine(|e| if e.is_sound() { heard } else { seen });
        }
        Ok(())
    }

    /// Runs a command or answers a query from outside, by its name and with JSON.
    ///
    /// # Errors
    /// No such command, wrong parameters, or the command's own error.
    pub fn call(&mut self, by: impl Into<By>, name: &str, params: Json) -> Result<Json, Error> {
        self.call_with(by.into(), name, params, &Options::default())
    }

    /// The same with what any call can have besides. Whether it waits, and whether names are told, is for whoever passes the answer on.
    fn call_with(
        &mut self,
        by: By,
        name: &str,
        mut params: Json,
        options: &Options,
    ) -> Result<Json, Error> {
        let spec = crate::commands::spec(name);
        let spec =
            spec.ok_or_else(|| Error::new(Kind::NoSuchCommand, "there is no such command"))?;
        if spec.of_the_host {
            let text = "this command does not work here";
            return Err(Error::unavailable("not_here", text));
        }
        let last = self.made_last.get(&by.who);
        let mut seen = Visit {
            last: last.map(|n| GhostKey::Number(*n).to_string()),
            ..Visit::default()
        };
        spec.visit(&mut params, &mut seen);
        if seen.no_last {
            let text = "you have not made a ghost or a run yet, so there is no last one";
            return Err(Error::needs("ghost", text).with("why", "no_last"));
        }
        if seen.needs.reads_file.is_some()
            || seen.needs.reads_stored.is_some()
            || seen.needs.writes_file.is_some()
        {
            let text = "there are no files here: send the bytes, or take them out of the answer";
            return Err(Error::unavailable("no_files", text));
        }
        let now = self.revision();
        if options.if_revision.is_some_and(|r| r != now) {
            let text = "the project has been changed since then";
            let e = Error::new(Kind::Conflict, text).with("why", "revision");
            return Err(e.with("revision", now));
        }
        if self.has_no_window && matches!(name, "playback.play" | "drive.resume") {
            let instead = match name {
                "drive.resume" => "drive.step",
                _ => "playback.advance",
            };
            let text = format!(
                "no time goes by without a window: {instead} lets as much go by as you say"
            );
            let e = Error::unavailable("no_window", text);
            return Err(e.with("instead", instead));
        }
        self.may_take_long(by.who, name)?;
        if spec.kind == CommandKind::Query {
            self.asker = by.who;
            let answer = call_query(self, name, params);
            return answer.unwrap_or_else(not_connected);
        }
        if !options.dry_run {
            self.may_change(by.who, spec)?;
        }
        if options.dry_run {
            if spec.kind != CommandKind::Edit {
                let text = "only edits and what writes a file can say what they would do";
                return Err(Error::unavailable("no_dry_run", text));
            }
            self.history.only_tried = Some(false);
            let answer = call_command(self, by, name, params);
            let would = self.history.only_tried.take().unwrap_or(false);
            let mut answer = answer.unwrap_or_else(not_connected)?;
            answer["dry_run"] = true.into();
            answer["would_change"] = would.into();
            return Ok(answer);
        }
        let before = self.ghosts;
        let answer = self.noting(by.who, |s| call_command(s, by, name, params));
        let answer = answer.unwrap_or_else(not_connected)?;
        if let Some(n) = self.has_made(name, before, &answer) {
            self.made_last.insert(by.who, n);
        }
        Ok(answer)
    }

    /// The ghost or run that a call has made, the last one of several.
    fn has_made(&self, name: &str, before: u32, answer: &Json) -> Option<u32> {
        // A track has a number like a ghost, and a `last` of its own.
        if name.starts_with("build.") {
            return None;
        }
        if self.ghosts > before {
            return Some(self.ghosts);
        }
        // Without a new number: a drive that was kept in the run it came from, and one that is back.
        let keeps = matches!(
            name,
            "drive.stop" | "drive.restart" | "drive.bring_back" | "runs.keep"
        );
        let ghost = keeps.then(|| answer.get("ghost")?.as_str()).flatten()?;
        ghost.strip_prefix('g')?.parse().ok()
    }

    /// A call from another program. A command that starts a job is answered when that is done, unless the options say otherwise: until then whoever asked
    /// waits, and nobody else. Its answer has `job` and `state` then, `done` or `running`, whatever the command.
    pub fn call_from_outside(
        &mut self,
        who: Caller,
        name: &str,
        params: Json,
        options: &Options,
    ) -> Answer {
        let before = self.revision();
        let mut answer = match self.call_with(who.into(), name, params, options) {
            Ok(a) => a,
            Err(e) => return Answer::Now(Err(e)),
        };
        let is_query = crate::commands::spec(name).is_some_and(|s| s.kind == CommandKind::Query);
        if is_query {
            return Answer::Now(Ok(answer));
        }
        let now = self.revision();
        if now != before {
            answer["revision"] = now.into();
        }
        let job = answer.get("job").and_then(Json::as_str);
        let Some(job) = job.and_then(|j| j.strip_prefix('j')?.parse().ok()) else {
            return Answer::Now(Ok(answer));
        };
        let waiting = Waiting {
            job: JobId(job),
            answer,
        };
        if !options.waits() {
            let running = matches!(self.job(waiting.job), Some(JobState::Running));
            let mut answer = waiting.answer;
            answer["state"] = if running { "running" } else { "done" }.into();
            return Answer::Now(Ok(answer));
        }
        match self.answer_of(&waiting) {
            Some(answer) => Answer::Now(answer),
            None => Answer::Later(waiting),
        }
    }

    /// The answer to a call that waits for its job, once that is done.
    pub fn answer_of(&self, w: &Waiting) -> Option<Result<Json, Error>> {
        Some(match self.job(w.job) {
            Some(JobState::Running) => return None,
            Some(JobState::Failed(e)) => Err(e.clone().with("job", w.job.to_string())),
            // Whoever waits asks every turn, and more jobs than are remembered never end in one.
            Some(JobState::Done) | None => {
                let mut answer = w.answer.clone();
                answer["state"] = "done".into();
                answer["revision"] = self.revision().into();
                Ok(answer)
            }
        })
    }

    /// Nobody looks, and time goes by only when somebody says so. What would wait for time is refused.
    pub fn without_window(&mut self) {
        self.has_no_window = true;
    }

    pub fn has_window(&self) -> bool {
        !self.has_no_window
    }

    pub(crate) fn is_without_window(&self) -> bool {
        self.has_no_window
    }

    /// About what the project's ghosts, its runs and the undo steps take in memory, in bytes.
    pub fn memory(&self) -> usize {
        let doc = &self.state.doc;
        let ghosts: usize = doc.own_ghosts().map(|(_, f)| f.memory()).sum();
        let runs: usize = doc.runs().map(|(_, r)| r.memory()).sum();
        ghosts + runs + self.history.size()
    }

    /// Grows with every change of the project, whoever makes it, undo as well. What is only looked at does not count.
    pub fn revision(&self) -> u64 {
        self.history.revision
    }

    /// How many of these changes were anybody's but this caller's.
    pub fn changes_by_others(&self, who: Caller) -> u64 {
        self.history.changes_by_others(who)
    }

    /// Who has changed the project last.
    pub fn changed_by(&self) -> Option<Caller> {
        self.history.changed_by
    }

    /// A job of the host's own, for whatever it opens. It ends with [`Session::end_job`].
    pub fn begin_job(&mut self) -> JobId {
        self.jobs.drive()
    }

    pub(crate) fn film_job(&mut self, who: Caller) -> JobId {
        self.jobs.film(who)
    }

    /// How many of its pictures a film has, and of how many.
    pub fn film_goes_on(&mut self, job: JobId, done: u64, of: u64) {
        if let Some(f) = self.jobs.film_job_mut(job) {
            f.progress = Some((done, of));
        }
    }

    pub fn film_progress(&self, job: JobId) -> Option<(u64, u64)> {
        self.jobs.film_job(job)?.progress
    }

    /// Which try this is, from 1 on. An encoder can stand still: then whoever makes the film begins again by themselves, and it is the same job.
    pub fn film_is_made_again(&mut self, job: JobId, attempt: u8) {
        if let Some(f) = self.jobs.film_job_mut(job) {
            f.attempt = attempt;
        }
    }

    /// `None`: it is no film.
    pub fn film_attempt(&self, job: JobId) -> Option<u8> {
        self.jobs.whose_film(job)?;
        Some(self.jobs.film_job(job)?.attempt.max(1))
    }

    pub fn film_made(&self, job: JobId) -> Option<&FilmMade> {
        self.jobs.film_job(job)?.made.as_ref()
    }

    /// The films that are being made for this caller.
    pub fn films_of(&self, who: Caller) -> Vec<JobId> {
        let theirs = self.jobs.films().filter(|(_, w)| *w == who);
        theirs.map(|(id, _)| id).collect()
    }

    /// Nobody wants this film any more. It is being made until whoever makes it has ended it ([`Session::end_job`]).
    pub fn call_off_film(&mut self, job: JobId, by: OffBy) {
        if let Some(f) = self.jobs.film_job_mut(job)
            && f.off != Some(OffBy::Person)
        {
            f.off = Some(by);
        }
    }

    pub fn is_called_off(&self, job: JobId) -> bool {
        self.called_off_by(job).is_some()
    }

    /// Who does not want it any more. If the person is one of them, it is they: whoever has asked for it is not to begin again.
    pub fn called_off_by(&self, job: JobId) -> Option<OffBy> {
        let runs = matches!(self.job(job), Some(JobState::Running));
        self.jobs.film_job(job).filter(|_| runs)?.off
    }

    /// Whether this is a film of somebody else: they are not told that there is one. The person is.
    pub fn is_anothers_film(&self, job: JobId, who: Caller) -> bool {
        let whose = self.jobs.whose_film(job);
        whose.is_some_and(|w| w != who) && who != Caller::Person
    }

    /// What holds a film back: `drive`, `video`, `track`. `None`: it goes on.
    pub fn film_waits(&mut self, job: JobId, what_for: Option<&'static str>) {
        if let Some(f) = self.jobs.film_job_mut(job) {
            f.waits_for = what_for;
        }
    }

    pub fn film_waits_for(&self, job: JobId) -> Option<&'static str> {
        let runs = matches!(self.job(job), Some(JobState::Running));
        self.jobs.film_job(job).filter(|_| runs)?.waits_for
    }

    pub fn end_job(&mut self, job: JobId, result: Result<(), Error>) {
        self.jobs.end(
            job,
            result.map_or_else(JobState::Failed, |()| JobState::Done),
        );
    }

    /// The film of this job is there.
    pub fn end_film(&mut self, job: JobId, made: FilmMade) {
        self.jobs.film_is_there(job, made);
    }

    /// Something has changed: the list of ghosts follows the document, and the clock stays within what is left of the race.
    pub(crate) fn settle(&mut self) {
        self.tell_history();
        let along = self.state.along();
        if let Some(race) = &mut self.state.race {
            race.along = along;
            let (doc, clock) = (&self.state.doc, &mut self.state.stage.transport);
            race.sync(doc);
            let was = race.start(doc);
            race.countdown = clock.countdown;
            clock.begins_at(was, race.start(doc));
        }
        if !self.state.stage.selected.is_empty() {
            // Whoever is gone, or of another track, is not selected.
            let race = self.state.race.as_ref();
            let there: BTreeSet<GhostKey> =
                race.map_or_else(BTreeSet::new, |r| r.ghosts.iter().map(|e| e.key).collect());
            self.state.stage.selected.retain(|k| there.contains(k));
        }
        self.state.sync_runs();
        self.state.sync_timeline();
        let State {
            doc,
            race,
            stage,
            coming,
            drive,
            crowds,
            ..
        } = &mut self.state;
        if let Driving::At(w) = drive {
            w.following.habits = stage.cameras.driving;
            stage.transport.follow(w.step_shown(), w.to_go());
            self.state.revision += 1;
            return;
        }
        let sight = Sight {
            race: race.as_ref(),
            doc,
            followed: stage.followed,
            selected: &stage.selected,
            coming,
            crowds_end: crate::crowd::crowds_end(crowds),
        };
        stage.transport.settle(sight);
        self.state.revision += 1;
    }

    pub(crate) fn run_edit<E: Edit>(&mut self, e: E, by: By) -> Result<E::Out, Error> {
        let State {
            doc,
            race,
            stage,
            coming,
            building,
            crowds,
            ..
        } = &mut self.state;
        let was = doc.clone();
        let sight = Sight {
            race: race.as_ref(),
            doc: &was,
            followed: stage.followed,
            selected: &stage.selected,
            coming,
            crowds_end: crate::crowd::crowds_end(crowds),
        };
        let around = Around(sight, building, by.who);
        let words = e.words();
        let goes_back = e.goes_back();
        let run = |cx: &mut EditCx| e.run(cx, &around);
        let (out, changed) = self.history.edit(doc, by, &words, run)?;
        if changed {
            if goes_back {
                self.keep_what_was(&was);
            }
            self.tracks_changed(&was);
            self.settle();
        }
        if self.history.only_tried.is_some() {
            return Ok(out);
        }
        Ok(E::after(out, self))
    }

    pub(crate) fn run_view<V: View>(&mut self, v: V, by: By) -> Result<V::Out, Error> {
        let in_the_lab = self.state.is_in_the_lab();
        let State {
            doc,
            race,
            stage,
            coming,
            drive,
            seen,
            building,
            crowds,
            ..
        } = &mut self.state;
        let was = stage.clone();
        let mut cx = ViewCx {
            sight: Sight {
                race: race.as_ref(),
                doc,
                followed: stage.followed,
                selected: &was.selected,
                coming,
                crowds_end: crate::crowd::crowds_end(crowds),
            },
            stage,
            drive,
            building,
            by: by.who,
            seen: *seen,
            in_the_lab,
            then: None,
        };
        let out = v.run(&mut cx)?;
        let then = cx.then.take();
        self.settle();
        if let Some(e) = then
            && let Err(e) = self.run_edit(e, by)
        {
            // Both or neither.
            self.state.stage = was;
            self.settle();
            return Err(e);
        }
        Ok(out)
    }

    /// Does again what the caller has undone last.
    pub(crate) fn run_redo(&mut self, by: By) -> Result<Redone, Error> {
        let was = self.state.doc.clone();
        let redone = self.history.redo(&mut self.state.doc, by.who)?;
        if redone.is_some() {
            self.tracks_changed(&was);
            self.are_back();
            self.settle();
        }
        Ok(Redone { redone })
    }

    /// Takes back the making of a thing for good, if that is the last thing its maker did. Whatever else they do, such as an import that is going
    /// on, stays.
    pub(crate) fn take_back_making(&mut self, by: By, number: u32) -> bool {
        let just_made = self.history.has_just_made(by.who, number);
        let undone = just_made && {
            let undone = self.history.undo_for_good(&mut self.state.doc, by.who);
            undone.is_ok()
        };
        if undone {
            self.settle();
        }
        undone
    }

    /// See [`crate::guests::check_driver`].
    pub(crate) fn guard_drive(&mut self, with: Option<Vec<GhostKey>>) {
        self.history.driven_with = with;
    }

    pub(crate) fn history_mut(&mut self) -> &mut History {
        &mut self.history
    }

    /// The numbers of the ghosts and runs that are not there and can still come back: by undo, by doing again, or by **Put back**.
    pub fn in_reach(&self) -> BTreeSet<u32> {
        self.history.in_reach()
    }

    /// See [`Session::put_back`].
    pub(crate) fn take_programs_back(&mut self, which: impl Fn(Part) -> bool) -> Result<(), Error> {
        if self.history.put_back(&mut self.state.doc, which)? {
            self.are_back();
            self.settle();
        }
        self.tell_history();
        Ok(())
    }

    pub(crate) fn adopt_parts(&mut self, which: impl Fn(Part) -> bool) {
        self.history.adopt(&self.state.doc, which);
        self.tell_history();
    }

    pub(crate) fn is_kept(&mut self, number: u32) {
        self.history.before.is_kept(number);
    }

    /// It never calls again: its number is not given to another.
    pub(crate) fn forget_caller(&mut self, who: Caller) {
        self.made_last.remove(&who);
        self.history.forget_caller(who);
    }

    /// Imports of whoever is gone never become ghosts.
    pub(crate) fn call_off_imports(&mut self, who: Caller) {
        while let Some((job, ..)) = self.jobs.last_import(who) {
            let why = "Whoever wanted this import is gone.";
            self.jobs.cancel(job, Error::new(Kind::Cancelled, why));
        }
        self.state.coming = self.jobs.coming();
    }

    /// Takes a ghost away that nobody has any use for, as if it had never been there.
    pub(crate) fn take_away_for_good(&mut self, number: u32) {
        let away = |cx: &mut EditCx| {
            cx.remove(number);
            Ok(())
        };
        if self
            .past_locks(|s| s.edit_at_start("A visit is over", away))
            .is_ok()
        {
            self.forget_steps_of(number);
            self.is_kept(number);
        }
    }

    /// Everything is forgotten, also who has made what.
    pub(crate) fn forget_programs(&mut self) {
        self.history.before = crate::before::Before::default();
    }

    /// Something is there again that was set aside, and this of it is a program's.
    pub(crate) fn hold_before(&mut self, part: Part, had: Option<Value>) {
        self.history.before.hold(&self.state.doc, part, had);
    }

    /// Who has given a run the buttons that it has, if that is a step still.
    fn has_buttons_of(&self, run: u32) -> Option<Caller> {
        self.history
            .who_did(self.state.doc.slot(Part::Run(run))?.by)
    }

    /// Whether something is still being worked on that this caller has begun.
    pub fn works_for(&self, who: Caller) -> bool {
        let is_theirs = |n: &u32| self.hands(*n).moved == Some(who);
        let checking = self.state.checks.iter();
        let checking = checking.filter(|(_, c)| matches!(c, Check::Checking(_)));
        // They wait until nobody drives, and that can be long.
        let mut checking = checking.filter(|_| !self.state.drive.is_on());
        // A ghost that comes back is read again. And before the buttons of one are tried nobody can make a run of it, also of a drive that was just kept.
        let mut unread = self.state.unread().filter_map(|key| match key {
            GhostKey::Number(n) => Some(n),
            GhostKey::Medal(_) => None,
        });
        self.jobs.last_import(who).is_some()
            || !self.films_of(who).is_empty()
            || unread.any(|n| is_theirs(&n))
            || self.unchecked().iter().any(is_theirs)
            || matches!(self.state.drive, Driving::Preparing(p) if p.who == who)
            || self
                .state
                .undriven()
                .any(|n| self.has_buttons_of(n) == Some(who))
            || checking.any(|(n, _)| is_theirs(n))
    }

    /// What a view may know of the steps.
    fn tell_history(&mut self) {
        self.state.can_redo = self.history.can_redo(Caller::Person);
        let about = |part| {
            let me = Caller::Person;
            let h = &self.history;
            (h.is_last_about(me, part), h.is_redo_about(me, part))
        };
        let open = self.state.building.open.map(Part::Track);
        let building = &mut self.state.building;
        (building.can_undo, building.can_redo) = open.map_or((false, false), about);
        let blocks = &mut building.blocks;
        let open = blocks.open.map(Part::Block);
        (blocks.can_undo, blocks.can_redo) = open.map_or((false, false), about);
    }

    /// Who has begun this import, if it is one.
    pub(crate) fn imports_for(&self, job: JobId) -> Option<Caller> {
        self.jobs.importer(job)
    }

    pub(crate) fn call_off_import(&mut self, job: JobId) {
        let why = "This import was called off before it was done.";
        self.jobs.cancel(job, Error::new(Kind::Cancelled, why));
        self.state.coming = self.jobs.coming();
    }

    pub(crate) fn run_undo(&mut self, by: By) -> Result<Undone, Error> {
        // An import that is still going on is what the caller did last: it is called off, and never becomes a step.
        if let Some((job, number, begun)) = self.jobs.last_import(by.who)
            && self.history.last_of(by.who).is_none_or(|step| step < begun)
        {
            self.call_off_import(job);
            let undone = Some(import_words(number));
            return Ok(Undone {
                undone,
                why: None,
                also: None,
            });
        }
        let was = self.state.doc.clone();
        let undone = self.history.undo(&mut self.state.doc, by.who)?;
        if undone.is_some() {
            self.look_for_undone(&was);
            self.tracks_changed(&was);
            // Or something has come back that was taken away.
            self.are_back();
            self.settle();
        }
        let nothing = "you have changed nothing, or taken it back already: only your own changes are taken back, and each program that joins the app is somebody new";
        let why = undone.is_none().then_some(nothing);
        let (undone, also) = undone.map_or((None, None), |t| (Some(t.words), t.also));
        let also = also.map(|(blocks, whose)| Also {
            blocks,
            by: whose.iter().map(Caller::to_string).collect(),
        });
        if by.who == Caller::Person && also.is_some() {
            self.state.building.also_undone.clone_from(&also);
        }
        Ok(Undone { undone, why, also })
    }

    /// A track was put back to an earlier state: how it was until now is kept, unless it is there already.
    fn keep_what_was(&mut self, was: &Document) {
        let (doc, records, now, drives, _) = self.state.with_drives(was);
        for (n, record) in records {
            if let (Some(old), Some(new)) = (was.built(*n), doc.built(*n))
                && !Arc::ptr_eq(old, new)
                && !record.has_state(old)
            {
                record.keep_state(old, now, &drives);
            }
        }
    }

    /// Tracks may have changed. The state before the first change of a visit is kept with the track, whoever makes that change; and any other that a drive was made on, so that it can
    /// be watched again.
    fn tracks_changed(&mut self, was: &Document) {
        let (doc, records, now, drives, versions) = self.state.with_drives(was);
        for (n, record) in records {
            let (Some(old), Some(new)) = (was.built(*n), doc.built(*n)) else {
                continue;
            };
            if Arc::ptr_eq(old, new) || old == new {
                continue;
            }
            *versions += 1;
            (record.changed, record.version) = (now, *versions);
            if (&old.layout, old.laps) == (&new.layout, new.laps) {
                continue;
            }
            let has_drive = || !record.has_state(old) && drives.are_on(&old.layout, old.laps);
            if !record.is_state_kept || has_drive() {
                record.keep_state(old, now, &drives);
            }
        }
    }

    /// Who asks the query that is being answered.
    pub(crate) fn asker(&self) -> Caller {
        self.asker
    }

    pub(crate) fn run_start<S: Start>(&mut self, c: S, by: By) -> Result<S::Out, Error> {
        let out = c.run(&mut JobCx {
            sight: self.state.sight(),
            jobs: &mut self.jobs,
            ghosts: &mut self.ghosts,
            by,
            begun: self.history.number(),
        });
        self.state.coming = self.jobs.coming();
        out
    }

    // --- the host's part ------------------------------------------------------------------------------------

    /// The blocks of the open game, for building. Without a game nothing can be built.
    pub fn set_blocks(&mut self, kit: Option<Arc<BlockKit>>) {
        self.state.building.kit = kit;
        self.state.revision += 1;
    }

    /// The track that is looked at, to build on a copy of it.
    pub fn set_shown(&mut self, track: Option<Arc<Track>>) {
        self.state.building.shown = track;
    }

    /// What time it is, in seconds since 1970: for the states of a track that one can go back to.
    pub fn set_now(&mut self, seconds: u64) {
        self.state.building.now = seconds;
    }

    /// Any number, another one in every window: the ids of new tracks are made with it.
    pub fn set_chance(&mut self, chance: u64) {
        self.state.building.chance = chance;
    }

    /// Puts a track into the project that the host has in its storage, or that somebody has brought as a file. That is no step. Its number.
    ///
    /// # Errors
    /// `refused_file` if it is none, or not for this game; `too_large` if there are too many.
    pub fn bring_track(&mut self, file: &[u8]) -> Result<u32, Error> {
        let (track, record) = self.read_track(file)?;
        if let Some(kit) = &self.state.building.kit {
            kit.check(&track.layout)?;
        }
        self.add_track(track, record)
    }

    /// A track's file as this session takes it: what says it is a solution of a puzzle and is none is a track of one's own.
    fn read_track(&self, file: &[u8]) -> Result<(BuiltTrack, crate::build::Record), Error> {
        let (mut track, mut record) = crate::build::read(file)?;
        if let Some(kit) = &self.state.building.kit {
            kit.settle(&mut track, &mut record);
        }
        Ok((track, record))
    }

    /// Another window has stored this track as it is in this file. It takes the place of the one here, which has nothing new in it; no step is about it any
    /// longer.
    ///
    /// # Errors
    /// As [`Session::bring_track`]. The track stays as it is then.
    pub fn renew_track(&mut self, number: u32, file: &[u8]) -> Result<(), Error> {
        let (track, mut record) = self.read_track(file)?;
        if let Some(kit) = &self.state.building.kit {
            kit.check(&track.layout)?;
        }
        self.history.forget_part(Part::Track(number));
        let value = Value::Track(Arc::new(track));
        self.edit_at_start("A track", |cx| {
            cx.set(Part::Track(number), Some(value));
            Ok(())
        })?;
        let building = &mut self.state.building;
        record.version = building.next_version();
        // It is the same visit still.
        record.is_state_kept = building.record(number).is_some_and(|r| r.is_state_kept);
        building.records.insert(number, record);
        self.state.revision += 1;
        Ok(())
    }

    /// The tracks that are built here, each with its version: another one after every change that belongs into its file.
    pub fn track_versions(&self) -> BTreeMap<u32, u64> {
        let all = self.state.building.records.iter();
        all.map(|(n, r)| (*n, r.version)).collect()
    }

    pub fn track_version(&self, number: u32) -> Option<u64> {
        self.state.building.record(number).map(|r| r.version)
    }

    /// Whether a track is stored, as the host knows it.
    pub fn set_track_kept(&mut self, number: u32, kept: crate::build::TrackKept) {
        if let Some(r) = self.state.building.records.get_mut(&number) {
            r.kept_version = r.version;
            if r.kept != kept {
                r.kept = kept;
                self.state.revision += 1;
            }
        }
    }

    /// The layouts of all drives that the host has in its storage. A state of a track that one was made on is kept with the track when that changes, and goes last.
    pub fn set_driven(&mut self, layouts: BTreeSet<[u8; 20]>) {
        self.state.building.driven = layouts;
    }

    /// Whether the host stores tracks by itself.
    pub fn set_tracks_are_stored(&mut self, yes: bool) {
        let building = &mut self.state.building;
        if building.are_stored != yes {
            building.are_stored = yes;
            self.state.revision += 1;
        }
    }

    /// The tracks that are not in the host's storage as they are now, by all that is known at this moment.
    pub fn tracks_not_stored(&self) -> Vec<u32> {
        let is_kept = |r: &crate::build::Record| {
            r.kept == crate::build::TrackKept::Kept && r.kept_version == r.version
        };
        let all = self.state.building.records.iter();
        all.filter(|(_, r)| !is_kept(r)).map(|(n, _)| *n).collect()
    }

    /// The file of a track to be put aside until it can be stored: as it is to be stored, so that it can be read again. Only if that can't be, it is whole:
    /// better one that somebody has to look at than none.
    pub fn track_to_put_aside(&self, number: u32) -> Option<Vec<u8>> {
        let bytes = self.track_to_store(number).ok();
        bytes.or_else(|| self.track_file(number))
    }

    /// The file of a track as it is now.
    pub fn track_file(&self, number: u32) -> Option<Vec<u8>> {
        let track = self.state.doc.built(number)?;
        Some(crate::build::write(
            track,
            self.state.building.record(number)?,
        ))
    }

    /// The file of a track to be stored. It has been read again: nothing takes the place of a good file that could not be opened.
    ///
    /// # Errors
    /// `not_found`; `too_large`; `refused_file` if this version would refuse it.
    pub fn track_to_store(&self, number: u32) -> Result<Vec<u8>, Error> {
        self.track_with_left_out(number).map(|(bytes, _)| bytes)
    }

    /// The same, and what of the track had no room in it.
    ///
    /// # Errors
    /// Those of [`Session::track_to_store`].
    pub fn track_with_left_out(
        &self,
        number: u32,
    ) -> Result<(Vec<u8>, crate::build::LeftOut), Error> {
        let not_there = || Error::new(Kind::NotFound, "there is no such track");
        let track = self.state.doc.built(number).ok_or_else(not_there)?;
        let record = self.state.building.record(number).ok_or_else(not_there)?;
        let kit = self.state.building.kit.as_ref();
        let spared = kit.map_or_else(Vec::new, |k| k.at_hand(track, record));
        let (bytes, left_out) = crate::build::write_to_store(track, record, &spared)?;
        let (again, _) = crate::build::read(&bytes)?;
        if let Some(kit) = &self.state.building.kit {
            kit.check(&again.layout)?;
        }
        if again.laps != track.laps || !again.layout.has_same_blocks(&track.layout) {
            return Err(Error::new(
                Kind::Internal,
                "the track is not whole in its file",
            ));
        }
        Ok((bytes, left_out))
    }

    /// Whether this file has the track exactly as it is here, however the file is written.
    pub fn is_as_in(&self, number: u32, file: &[u8]) -> bool {
        let again = self.read_track(file);
        let again = again.map(|(t, r)| crate::build::write(&t, &r));
        again.is_ok_and(|bytes| self.track_file(number) == Some(bytes))
    }

    /// The layouts that the track in this file is known to have had, for the drives that were made on it. `None` without a game, or if it is no track.
    pub fn layouts_in(&self, file: &[u8]) -> Option<Vec<[u8; 20]>> {
        let kit = self.state.building.kit.as_ref()?;
        let (track, record) = crate::build::read(file).ok()?;
        Some(kit.had(&track, &record))
    }

    /// The track of the project that this file is of, however it has changed since.
    pub fn track_of_file(&self, file: &[u8]) -> Option<u32> {
        let (_, record) = crate::build::read(file).ok()?;
        let id = record.id?;
        let mut all = self.state.building.records.iter();
        all.find(|(_, r)| r.id == Some(id)).map(|(n, _)| *n)
    }

    /// Puts a copy of a track beside it that is no step of anybody, with its times and earlier states: for whoever finds that another window has
    /// stored the same track meanwhile. The copy is the track that this window goes on with.
    ///
    /// # Errors
    /// `not_found`, or `too_large` if there are too many.
    pub fn split_track(&mut self, number: u32, name: &str) -> Result<u32, Error> {
        let not_there = || Error::new(Kind::NotFound, "there is no such track");
        let old = self.state.doc.built(number).ok_or_else(not_there)?;
        let copy = BuiltTrack {
            name: crate::own::clean_name(name)?,
            ..(**old).clone()
        };
        let record = self.state.building.record(number).ok_or_else(not_there)?;
        let mut record = record.clone();
        record.id = Some(self.state.building.new_id());
        let new = self.add_track(copy, record)?;
        if self.state.building.open == Some(number) {
            self.state.building.open = Some(new);
        }
        Ok(new)
    }

    /// A track is not in the project any more: it was moved to the recycle bin, or another window has done so. No step is about it any longer.
    pub fn drop_track(&mut self, number: u32) {
        self.history.forget_part(Part::Track(number));
        self.state.doc.put(Part::Track(number), None);
        self.state.building.records.remove(&number);
        if self.state.building.open == Some(number) {
            self.state.building.open = None;
        }
        self.settle();
    }

    /// No step is about this block any longer, and it is not in the document.
    pub(crate) fn forget_block(&mut self, number: u32) {
        self.history.forget_part(Part::Block(number));
        self.state.doc.put(Part::Block(number), None);
    }

    /// The block stays as it is, and no step is about it any longer.
    pub(crate) fn settle_steps_of(&mut self, number: u32) {
        self.history.forget_part(Part::Block(number));
    }

    /// The person has let a program into a track of theirs. The state it has now can be gone back to.
    pub fn let_into_track(&mut self, number: u32, who: Caller) {
        let was = self.state.doc.clone();
        let (doc, records, now, drives, versions) = self.state.with_drives(&was);
        if let (Some(track), Some(record)) = (doc.built(number), records.get_mut(&number)) {
            *versions += 1;
            record.version = *versions;
            record.keep_state(track, now, &drives);
            record.let_in.insert(who);
        }
    }

    /// Keeps the state that a track has now, as at the beginning of another visit.
    #[cfg(test)]
    pub(crate) fn keep_track_state(&mut self, number: u32, when: u64) {
        let was = self.state.doc.clone();
        let (doc, records, _, drives, _) = self.state.with_drives(&was);
        if let (Some(t), Some(r)) = (doc.built(number), records.get_mut(&number)) {
            r.keep_state(t, when, &drives);
        }
    }

    /// A drive on a track that is built here has reached the finish. Whether it is the best one on this layout.
    pub fn add_track_time(&mut self, number: u32, time_raw: u32, retries: u32) -> bool {
        let State { doc, building, .. } = &self.state;
        let layout = match (&building.kit, doc.built(number)) {
            (Some(kit), Some(track)) => kit.fingerprint(track),
            _ => return false,
        };
        let new = Finished {
            time_raw,
            retries,
            not_in_one_go: 0,
            drive: None,
        };
        self.add_time_on(number, layout, &new)
    }

    /// The same for a layout that the track may not have any more.
    pub(crate) fn add_time_on(
        &mut self,
        number: u32,
        layout: [u8; 20],
        new: &Finished<'_>,
    ) -> bool {
        let State { doc, building, .. } = &mut self.state;
        let track = doc.built(number).zip(building.records.get(&number));
        let kit = building.kit.as_ref().zip(track);
        let spared = kit.map_or_else(Vec::new, |(k, (t, r))| k.at_hand(t, r));
        let record = building.records.get_mut(&number);
        building.versions += 1;
        let version = building.versions;
        let is_best = record.is_some_and(|r| {
            let is_best = r.add_time(layout, new, &spared);
            if is_best {
                r.version = version;
            }
            is_best
        });
        if is_best {
            self.state.revision += 1;
        }
        is_best
    }

    /// The track that the person's last step was in, if it was in one.
    pub fn track_of_last_step(&self) -> Option<u32> {
        let mut all = self.state.building.records.keys().copied();
        all.find(|n| self.history.is_last_about(Caller::Person, Part::Track(*n)))
    }

    /// The same for a block that is changed here.
    pub fn block_of_last_step(&self) -> Option<u32> {
        // One that was removed can't be shown, only brought back.
        let mut all = self.state.doc.own_blocks().map(|(n, _)| n);
        all.find(|n| self.history.is_last_about(Caller::Person, Part::Block(*n)))
    }

    /// What the person's last undo has taken back of others, for the app to say. Once.
    pub fn take_also_undone(&mut self) -> Option<Also> {
        self.state.building.also_undone.take()
    }

    /// Another track is open, with these ghosts or without any. They wait at the start.
    pub fn open_race(&mut self, race: Option<Race>) {
        self.races += 1;
        self.jobs.give_up(Over::Track);
        self.leave_the_wheel(false);
        // Those jobs are gone. Another day.
        let checks = &mut self.state.checks;
        checks.retain(|_, c| !matches!(c, Check::Checking(_)));
        self.state.race = race.map(|r| Race {
            serial: self.races,
            ..r
        });
        self.state.crowds.clear();
        self.state.motions.clear();
        self.state.kept_drive = KeptDrive::default();
        self.state.kept_near = KeptNear::default();
        if let Some(race) = &mut self.state.race {
            race.sync(&self.state.doc);
            race.countdown = self.state.stage.transport.countdown;
        }
        self.state.stage.timeline = None;
        self.state.stage.selected.clear();
        self.state.sync_runs();
        let start = self.state.start();
        self.state.stage.transport.rewind(start);
        self.state.revision += 1;
    }

    /// The game is closed, or another one takes its place, be it the same file again: nothing of the old one stays, and everything is
    /// as at the start, but for the drives that the person has kept ([`Session::bring_drives_back`]). Its undo steps were about ghosts that are
    /// gone.
    pub fn close_game(&mut self) {
        // The race is still there for a drive that is going on.
        self.leave_the_wheel(false);
        self.park();
        self.jobs.give_up(Over::Game);
        self.state.coming.clear();
        self.state.checks.clear();
        self.state.guests.taken.clear();
        self.state.guests.runs.clear();
        self.state.stored.clear();
        self.state.brought.clear();
        self.state.older = 0;
        self.fresh.clear();
        self.open_race(None);
        // A view tells a new wish by this number, so it never goes back.
        let old = std::mem::take(&mut self.state.stage);
        self.state.stage.sound = old.sound;
        self.state.stage.lab = old.lab;
        self.state.stage.crowds = old.crowds;
        self.state.stage.cameras = old.cameras;
        let (behind, old) = (old.behind, old.transport);
        self.state.stage.behind = behind;
        self.state.stage.transport.speed = old.speed;
        self.state.stage.transport.went_behind = old.went_behind;
        // How somebody likes to look at things is not the game's.
        self.state.stage.transport.smooth = old.smooth;
        self.state.runs.clear();
        self.state.building.close();
        self.state.stage.transport.countdown = old.countdown;
        self.state.doc = self.state.doc.choices_only();
        self.history.clear();
    }

    /// Lets real time go by. Whether the picture has changed.
    pub fn advance(&mut self, seconds: f64, seen: Report) -> bool {
        self.state.seen = seen;
        self.see_visits_out();
        if let Driving::Preparing(p) = &mut self.state.drive {
            // One pass has shown that something is being prepared: the work can begin.
            p.turns = p.turns.saturating_add(1);
        }
        if let Driving::At(w) = &mut self.state.drive {
            let moved = w.advance(seconds, seen);
            w.smooth = self.state.stage.transport.smooth;
            let (step, to_go) = (w.step_shown(), w.to_go());
            let goes_on = moved || w.smooth && w.is_running();
            let is_done = w.finish_raw().is_some() && !w.is_running();
            self.state.stage.transport.follow(step, to_go);
            self.note_test_drive();
            self.note_best_before();
            self.count_tries();
            if is_done {
                // It has rolled out, or stands behind the line: paused, or nobody looks. What is still to come of it is no loss.
                self.hand_over();
            }
            return goes_on;
        }
        let State {
            doc,
            race,
            stage,
            coming,
            crowds,
            ..
        } = &mut self.state;
        let sight = Sight {
            race: race.as_ref(),
            doc,
            followed: stage.followed,
            selected: &stage.selected,
            coming,
            crowds_end: crate::crowd::crowds_end(crowds),
        };
        stage.transport.advance(sight, seen, seconds)
    }

    /// While the race runs: so much time has to go by until a picture can show something else. `None`: there is something with every picture.
    pub fn rests(&self) -> Option<Duration> {
        match self.state.drive.wheel() {
            Some(w) => w.rests(),
            None => self.state.stage.transport.rests(),
        }
    }

    /// Whether the clock runs, if the next turn finds things as `seen`.
    pub fn is_running(&self, seen: Report) -> bool {
        if let Some(w) = self.state.drive.wheel() {
            return w.is_running() || w.fades();
        }
        let t = &self.state.stage.transport;
        t.playing && t.hindrance(self.state.sight(), seen).is_none()
    }

    /// Starts what has to be read, in the order it is wanted.
    pub fn start_jobs(&mut self) {
        let Some(race) = &mut self.state.race else {
            return;
        };
        for key in race.waiting(&self.state.doc) {
            let target = Target {
                race: race.serial,
                ghost: key,
            };
            let id = match key {
                GhostKey::Medal(medal) => {
                    let source = race.source;
                    self.jobs.read_medal(target, MedalGhost { source, medal })
                }
                GhostKey::Number(n) => match (self.state.doc.file(n), self.state.doc.copy_of(n)) {
                    (Some(file), _) => self.jobs.read_own(target, file, race.track.clone()),
                    (None, Some((source, medal))) => {
                        self.jobs.read_medal(target, MedalGhost { source, medal })
                    }
                    (None, None) => continue,
                },
            };
            if let Some(e) = race.entry_mut(key) {
                e.recording = Recording::Reading(id);
            }
        }
        self.get_to_the_wheel();
        self.start_checks();
        self.drive_runs();
        if self.lab_wants_ground() {
            let balloon = self.state.race.as_ref().map_or(0, |r| r.balloon);
            let _ = self.ground(balloon);
        }
    }

    /// What a car drives on with these balloons, if it is known. Else it is asked for.
    pub(crate) fn ground(&mut self, balloon: u8) -> Option<Result<tmds_sim::World, String>> {
        let race = self.state.race.as_mut()?;
        let ground = race.grounds.get_mut(usize::from(balloon))?;
        match ground {
            Ground::Ready(w) => return Some(Ok(w.clone())),
            Ground::Failed(e) => return Some(Err(e.clone())),
            Ground::Unknown => *ground = Ground::Wanted,
            Ground::Wanted | Ground::Asked => {}
        }
        None
    }

    /// The balloons for which the host has to make a world.
    pub fn next_ground(&mut self) -> Option<u8> {
        let race = self.state.race.as_mut()?;
        let wanted = |g: &Ground| matches!(g, Ground::Wanted);
        let at = race.grounds.iter().position(wanted)?;
        race.grounds[at] = Ground::Asked;
        u8::try_from(at).ok()
    }

    /// The files are read: a job makes the world of them, and [`Session::answer_ground`] gets it.
    pub fn build_ground(&mut self, balloon: u8, build: Build) {
        if self.state.race.is_some() {
            self.jobs.ground(balloon, build);
        }
    }

    pub fn answer_ground(&mut self, balloon: u8, world: Result<tmds_sim::World, String>) {
        if let Some(race) = &mut self.state.race
            && let Some(ground) = race.grounds.get_mut(usize::from(balloon))
        {
            *ground = match world {
                Ok(w) => Ground::Ready(w),
                Err(e) => Ground::Failed(e),
            };
            if self.state.doc.runs().next().is_some() {
                self.settle();
            }
        }
        self.get_to_the_wheel();
    }

    /// Somebody wants to drive: as soon as there is something to drive on, they do.
    fn get_to_the_wheel(&mut self) {
        let Driving::Preparing(p) = self.state.drive else {
            return;
        };
        // The person is told first: making the ground can take longer than a frame.
        if p.begun || p.who == Caller::Person && p.turns < 2 {
            return;
        }
        let file = p.over.and_then(|(n, _)| self.state.doc.file(n).cloned());
        let shown = self.state.race.as_ref().map_or(0, |r| r.balloon);
        let block = file.as_ref().and_then(|f| f.block());
        let run = p.over.and_then(|(n, _)| self.state.doc.run(n));
        let balloon = run.map(|r| r.balloon).or(block.map(|b| b.balloon));
        let balloon = balloon.unwrap_or(shown);
        let Some(ground) = self.ground(balloon) else {
            return;
        };
        let Some(cameras) = self.state.race.as_ref().map(|r| r.cameras) else {
            return;
        };
        let following = Following {
            cameras,
            habits: self.state.stage.cameras.driving,
        };
        let start = ground
            .map_err(|e| Error::new(Kind::Failed, format!("This track cannot be driven: {e}.")));
        let driven = p.over.and_then(|(n, _)| self.state.driven(n));
        let start = start.and_then(|world| match (p.over, block) {
            (None, _) => match p.run_up {
                None => Ok(Ok(world)),
                Some(steps) => {
                    let mut drive = tmds_sim::Drive::new(world, tmds_sim::RunStart::default());
                    let gas = vec![tmds_sim::Buttons::ACCELERATE; steps];
                    let driven = drive.extend(&gas);
                    driven.map_err(|e| Error::new(Kind::Failed, format!("{e}.")))?;
                    Ok(Err(UpTo::of(drive, steps, following)))
                }
            },
            (Some((_, until)), _) if driven.is_some() => {
                let drive = driven.map(Driven::again);
                let drive = drive.ok_or_else(|| gone("the run has been removed"))?;
                Ok(Err(UpTo::of(drive, until, following)))
            }
            (Some((_, until)), Some(b)) => UpTo::new(b, world, until, following).map(Err),
            (Some(_), None) => Err(crate::jobs::gone("the ghost has been removed")),
        });
        match start {
            Ok(Ok(world)) => {
                self.jobs.end(p.job, JobState::Done);
                let world = match p.from {
                    Some(place) => world.from_here(place),
                    None => world,
                };
                let wheel = Wheel::new(&p, tmds_sim::Driver::new(world), following);
                self.sit_down(wheel);
            }
            Ok(Err(up_to)) => {
                self.jobs.up_to(p.job, up_to);
                self.state.drive = Driving::Preparing(Preparing { begun: true, ..p });
            }
            Err(e) => self.did_not_get_there(&p, e),
        }
    }

    fn sit_down(&mut self, mut wheel: Wheel) {
        let run = match self.state.drive {
            Driving::Preparing(p) => p.over.map(|(n, _)| n),
            _ => None,
        };
        let run = run.filter(|n| self.state.doc.run(*n).is_some());
        wheel.run = run;
        if let Driving::Preparing(Preparing {
            over: Some((n, _)), ..
        }) = self.state.drive
        {
            // What it goes on from may have been put together already.
            let block = self.state.doc.file(n).and_then(|f| f.block());
            let bits = block.and_then(tmds_sim::ghost::Block::not_in_one_go);
            wheel.not_in_one_go |= bits.unwrap_or(0);
        }
        self.state.ended = None;
        self.state.drive = Driving::At(Box::new(wheel));
        self.settle();
    }

    fn did_not_get_there(&mut self, p: &Preparing, e: Error) {
        self.jobs.end(p.job, JobState::Failed(e.clone()));
        self.state.drive = Driving::No;
        if p.who == Caller::Person {
            self.troubles.push(e);
        }
        self.settle();
    }

    /// Nobody drives any more, and nothing is kept; but a finished drive is held. `declined`: its driver did not want it.
    pub(crate) fn leave_the_wheel(&mut self, declined: bool) {
        self.hold_finished(declined);
        if let Driving::Preparing(p) = self.state.drive {
            let why = "This drive was called off before it began.";
            self.jobs.cancel(p.job, Error::new(Kind::Cancelled, why));
        }
        self.state.drive = Driving::No;
        self.state.ended = None;
    }

    /// The project's ghosts of this track whose buttons nobody has tried yet.
    fn unchecked(&self) -> Vec<u32> {
        // Not while somebody drives: that needs the computer.
        let race = self.state.race.as_ref();
        let race = race.filter(|_| !self.state.drive.is_on());
        let ghosts = race.into_iter().flat_map(|r| &r.ghosts);
        let numbers = ghosts.filter_map(|e| match (e.key, &e.recording) {
            (GhostKey::Number(n), Recording::Ready(_)) => Some(n),
            _ => None,
        });
        let has_buttons = |n: &u32| {
            let file = self.state.doc.file(*n);
            !self.state.checks.contains_key(n) && file.is_some_and(|f| f.block().is_some())
        };
        numbers.filter(has_buttons).collect()
    }

    /// Drives the buttons of every ghost that has some again, once.
    fn start_checks(&mut self) {
        for n in self.unchecked() {
            let Some(file) = self.state.doc.file(n).cloned() else {
                continue;
            };
            let Some(block) = file.block() else { continue };
            let Some(ground) = self.ground(block.balloon) else {
                continue;
            };
            let race = self.state.race.as_ref();
            let Some(ghost) = race.and_then(|r| r.driver(GhostKey::Number(n))) else {
                continue;
            };
            let check = match ground.map(|w| (block.fits(&w), w)) {
                Err(e) => Check::NotChecked(format!("this track cannot be driven: {e}")),
                Ok((Err(misfit), _)) => Check::NotChecked(crate::drive::misfit(misfit).into()),
                Ok((Ok(()), world)) => match self.jobs.check(n, &file, ghost, world) {
                    Some(job) => Check::Checking(job),
                    None => Check::NotChecked("its start is not on this track".into()),
                },
            };
            self.state.checks.insert(n, check);
        }
    }

    /// The person's keys and pad: these went down. Only for a drive of theirs.
    pub fn press(&mut self, buttons: tmds_sim::Buttons) {
        if let Some(w) = self.persons_wheel() {
            w.press(buttons);
        }
    }

    pub fn release(&mut self, buttons: tmds_sim::Buttons) {
        if let Some(w) = self.persons_wheel() {
            w.release(buttons);
        }
    }

    /// The keyboard goes elsewhere: nothing is held any more. `wait`: nobody can drive, so the race waits.
    pub fn let_go(&mut self, wait: bool) {
        if let Some(w) = self.persons_wheel() {
            w.let_go();
            if wait {
                w.pause();
            }
        }
    }

    fn persons_wheel(&mut self) -> Option<&mut Wheel> {
        match &mut self.state.drive {
            Driving::At(w) if w.who == Caller::Person => Some(w),
            _ => None,
        }
    }

    pub(crate) fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }

    /// Something about the wheel has changed.
    pub(crate) fn turned(&mut self) {
        self.count_tries();
        self.settle();
    }

    pub(crate) fn wants_to_drive(
        &mut self,
        by: By,
        over: Option<(u32, usize)>,
        skin: u8,
        (against, is_fixed): (Option<GhostKey>, bool),
        (from, run_up): (Option<tmds_sim::Place>, Option<usize>),
        is_short: bool,
    ) -> JobId {
        self.leave_the_wheel(false);
        let tests = self.state.tested_by(by.who).filter(|_| over.is_none());
        let job = self.jobs.drive();
        self.state.drive = Driving::Preparing(Preparing {
            job,
            who: by.who,
            skin,
            against,
            is_fixed,
            is_short,
            over,
            begun: false,
            turns: 0,
            tests,
            from,
            run_up,
        });
        self.settle();
        self.get_to_the_wheel();
        job
    }

    pub(crate) fn next_crowd(&mut self) -> u32 {
        self.crowds += 1;
        self.crowds
    }

    /// See [`Session::want_sounds`].
    pub(crate) fn start_sounds(&mut self, key: GhostKey, of: Arc<Driver>, work: Working) -> JobId {
        self.jobs.sounds(key, of, work)
    }

    /// The run is another one by now.
    pub(crate) fn drop_sounds(&mut self, job: JobId) {
        if self.jobs.state(job) == Some(&JobState::Running) {
            self.jobs.cancel(job, gone("the run has other buttons now"));
        }
    }

    pub(crate) fn is_at_sounds_of(&self, key: GhostKey) -> bool {
        self.jobs.is_at_sounds_of(key)
    }

    /// The number of the next ghost. It is only taken when there is one: see [`Session::has_ghost`].
    pub(crate) fn next_ghost(&self) -> u32 {
        self.ghosts + 1
    }

    /// Something else than a ghost has this number now.
    pub(crate) fn took_number(&mut self, number: u32) {
        self.ghosts = self.ghosts.max(number);
    }

    /// A drive has become the ghost with this number.
    pub(crate) fn has_ghost(&mut self, number: u32) {
        self.took_number(number);
        self.fresh.push(number);
    }

    /// An edit that needed more than the document to be made.
    pub(crate) fn edit_as(
        &mut self,
        by: By,
        words: &str,
        run: impl FnOnce(&mut EditCx) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.history.edit(&mut self.state.doc, by, words, run)?;
        self.settle();
        Ok(())
    }

    /// An edit that belongs to how things begin.
    pub(crate) fn edit_at_start(
        &mut self,
        words: &str,
        run: impl FnOnce(&mut EditCx) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.history
            .edit(&mut self.state.doc, Caller::Start, words, run)?;
        self.settle();
        Ok(())
    }

    /// Drives that were kept since the last call, for a host that can store them for longer than the project lives. [`State::unsaved`] names
    /// them until it has done so ([`Session::set_stored`]).
    pub fn take_kept(&mut self) -> Vec<(GhostKey, Arc<GhostFile>)> {
        let all = std::mem::take(&mut self.fresh);
        let there = all
            .into_iter()
            .filter_map(|n| Some((GhostKey::Number(n), self.state.doc.file(n)?.clone())));
        there.collect()
    }

    /// Puts a ghost on the open track that the host has in its storage, or that somebody has brought as a file. That is how things are, and no
    /// step of anybody: Ctrl+Z does not take it away. Its number.
    ///
    /// # Errors
    /// No race is open, it is no ghost, it does not belong to this track, or there are too many.
    pub fn bring_ghost(&mut self, name: &str, file: &[u8]) -> Result<u32, Error> {
        let race = self.state.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let ghost = crate::own::decode(file)?;
        let driver = match &race.track {
            Some(t) => Driver::on_track(ghost, t, Origin::Brought).map_err(|_| {
                let text =
                    "This ghost was not driven on this track: its laps or checkpoints are others.";
                Error::new(Kind::RefusedFile, text).with("why", "another_track")
            })?,
            None => Driver::from(ghost, None, Origin::Brought),
        };
        let track = race.source;
        let number = self.next_ghost();
        let name = crate::own::clean_name(name)?;
        let by = Caller::Start.into();
        self.add_ghost(by, "Ghosts", number, name, file, track, driver, None, &[])?;
        self.ghosts = number;
        self.state.brought.insert(number);
        self.came_back(file);
        Ok(number)
    }

    /// Runs something whoever has locked a ghost: a lock is against mistakes on the track, and not against what is done in the host's storage. It stays as it
    /// is, also in what undo brings back.
    pub fn past_locks<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        self.history.past_locks = true;
        let out = run(self);
        self.history.past_locks = false;
        out
    }

    /// A ghost of the project that `who` has removed is wanted back, whatever they have done since: it is the same one, with its number and its looks. That is no
    /// step; the one that has removed it has no part in it any more. Whether it was one of theirs, and has come.
    pub fn bring_removed_back(&mut self, who: Caller, number: u32) -> bool {
        let back = self.history.bring_back(&mut self.state.doc, who, number);
        let is_back = back.is_ok_and(|b| b);
        if is_back {
            self.are_back();
            self.settle();
        }
        is_back
    }

    /// Who has done something with a ghost of the project last. A host follows the person in its storage, and nobody else.
    pub fn hands(&self, number: u32) -> Hands {
        self.history.hands(number)
    }

    pub(crate) fn forget_steps_of(&mut self, number: u32) {
        self.history.forget_thing(number);
        self.tell_history();
    }

    /// Undone drives that are there again need not be brought back.
    fn are_back(&mut self) {
        let doc = &self.state.doc;
        let is_back = |u: &LastDrive| u.was.as_ref().is_some_and(|(n, _)| doc.has(*n));
        self.state.undone.retain(|u| !is_back(u));
    }

    /// Whether keys that are chosen now are there the next time ([`Session::choices`]).
    pub fn keys_last(&mut self, yes: bool) {
        self.state.keys_last = yes;
    }

    /// Something has gone wrong that the person has asked for.
    pub(crate) fn trouble(&mut self, e: Error) {
        self.troubles.push(e);
    }

    pub(crate) fn take_troubles(&mut self) -> Vec<Error> {
        std::mem::take(&mut self.troubles)
    }

    /// For what the view knows of the open track.
    pub(crate) fn race_to_change(&mut self) -> Option<&mut Race> {
        self.state.race.as_mut()
    }

    pub fn job(&self, id: JobId) -> Option<&JobState> {
        self.jobs.state(id)
    }

    /// The ghost a finished job has made.
    pub fn made(&self, id: JobId) -> Option<GhostKey> {
        self.jobs.made(id)
    }

    /// The file or folder that a job has made, for the host. The folders in it can have the person's name: other programs are told only the last part, as they know the
    /// folder themselves.
    pub fn made_file(&self, id: JobId) -> Option<&Path> {
        Some(&self.film_made(id)?.film.path)
    }

    /// Whether anything is still being worked on, or waits for that.
    pub fn is_busy(&self) -> bool {
        self.jobs.is_busy() || self.has_waiting()
    }

    /// Whether the host should come again soon to go on with the jobs. Not while a thread works on them, which tells when it is done.
    pub fn has_work(&self) -> bool {
        self.jobs.wants_host(self.state.drive.is_on()) || self.has_waiting()
    }

    fn has_waiting(&self) -> bool {
        let race = self.state.race.as_ref();
        let to_drive = matches!(self.state.drive, Driving::Preparing(p) if !p.begun);
        race.is_some_and(|r| !r.waiting(&self.state.doc).is_empty())
            || to_drive
            || self.state.undriven().next().is_some()
            || !self.unchecked().is_empty()
            || self.lab_wants_ground()
            || self.crowds_wait()
    }

    /// The physics lab feels what is under a ghost without buttons, and nobody has asked for the track's shapes yet.
    fn lab_wants_ground(&self) -> bool {
        let race = self.state.race.as_ref();
        let race = race.filter(|_| self.state.stage.lab.is_open);
        let ground = race.and_then(|r| r.grounds.get(usize::from(r.balloon)));
        matches!(ground, Some(Ground::Unknown))
    }

    pub fn next_ask(&mut self) -> Option<Ask> {
        self.jobs.next_ask()
    }

    pub fn answer(&mut self, ask: Ask, file: Result<Vec<u8>, String>) {
        let track = self.state.race.as_ref().and_then(|r| r.track.clone());
        self.jobs.answer(ask, track, file);
        self.take_results();
    }

    pub fn next_slice(&mut self) -> Option<Slice> {
        self.jobs.next_slice(self.state.drive.is_on())
    }

    pub fn give_back(&mut self, slice: Slice) {
        self.jobs.give_back(slice);
        self.take_results();
    }

    /// Whoever worked on this job has failed, by a mistake of ours, and nothing will come of it any more.
    pub fn job_broke(&mut self, id: JobId) {
        let e = Error::new(
            Kind::Internal,
            "The toolkit has made a mistake while it read this.",
        );
        self.jobs.finish(id, Err(e));
        self.take_results();
    }

    fn take_results(&mut self) {
        let mut any = false;
        while let Some((id, what, result)) = self.jobs.next_result() {
            let (state, made) = match (what, result) {
                (What::Read(target), Ok(Outcome::Ghost(d))) => {
                    (self.take_recording(target, Ok(d)), None)
                }
                (What::Read(target), Err(e)) => (self.take_recording(target, Err(e)), None),
                (What::Import(import), Ok(Outcome::Ghost(d))) => {
                    match self.take_import(import, d) {
                        Ok(key) => (JobState::Done, Some(key)),
                        Err(e) => (JobState::Failed(e), None),
                    }
                }
                (What::Check(n), Ok(Outcome::Check(check))) => {
                    self.state.checks.insert(n, check);
                    (JobState::Done, None)
                }
                (What::Check(n), Err(e)) => {
                    let why = Check::NotChecked(e.message.clone());
                    self.state.checks.insert(n, why);
                    (JobState::Failed(e), None)
                }
                (What::Sounds(key, of), Ok(Outcome::Sounds(m))) => {
                    self.state.motions.take(key, &of, m);
                    (JobState::Done, None)
                }
                (What::Ground(balloon), Ok(Outcome::Ground(world))) => {
                    let failed = world
                        .as_ref()
                        .err()
                        .map(|e| Error::new(Kind::Failed, e.clone()));
                    self.answer_ground(balloon, world);
                    (failed.map_or(JobState::Done, JobState::Failed), None)
                }
                (What::Ground(balloon), Err(e)) => {
                    self.answer_ground(balloon, Err(e.message.clone()));
                    (JobState::Failed(e), None)
                }
                (What::Drive, Ok(Outcome::Wheel(rest))) => {
                    if let Driving::Preparing(p) = self.state.drive {
                        self.sit_down(rest.wheel(&p));
                    }
                    (JobState::Done, None)
                }
                (What::Drive, Err(e)) => {
                    if let Driving::Preparing(p) = self.state.drive {
                        self.did_not_get_there(&p, e.clone());
                    }
                    (JobState::Failed(e), None)
                }
                (_, Err(e)) => (JobState::Failed(e), None),
                (_, Ok(_)) => {
                    let e = Error::new(Kind::Internal, "a job has made something else");
                    (JobState::Failed(e), None)
                }
            };
            self.jobs.set_state(id, state, made);
            any = true;
        }
        if any {
            self.state.coming = self.jobs.coming();
            // A moment that was asked for before may be past the end.
            self.settle();
        }
    }

    fn take_recording(&mut self, target: Target, result: Result<Driver, Error>) -> JobState {
        let race = self.state.race.as_mut();
        let race = race.filter(|r| r.serial == target.race);
        match race.and_then(|r| r.entry_mut(target.ghost)) {
            None => JobState::Failed(gone("the ghost has been removed")),
            Some(entry) => match result {
                Ok(d) => {
                    entry.recording = Recording::Ready(Arc::new(d));
                    JobState::Done
                }
                Err(e) => {
                    entry.recording = Recording::Failed(e.message.clone());
                    JobState::Failed(e)
                }
            },
        }
    }

    /// An import has been read: it becomes a ghost of the project, as one edit of whoever asked for it. It wears the paint that its file names.
    fn take_import(&mut self, i: Import, driver: Driver) -> Result<GhostKey, Error> {
        let name = i
            .name
            .unwrap_or_else(|| GhostKey::Number(i.number).to_string().into());
        let words = import_words(i.number);
        let who = i.by.who;
        let key = self.add_ghost(
            i.by,
            &words,
            i.number,
            name,
            &i.file.0,
            i.track,
            driver,
            None,
            &[],
        )?;
        if matches!(who, Caller::Connection(_)) && self.has_window() {
            // The host is told, so that the person can keep it.
            self.has_ghost(i.number);
            if i.visits && !crate::guests::IN_A_BROWSER {
                self.state.guests.visiting.insert(i.number, who);
            }
        }
        Ok(key)
    }

    /// A ghost of the project, as one edit. `words` name it by its number: a name can be somebody else's text, and words of steps end up in
    /// sentences of ours. `hide`: others that are switched off with it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_ghost(
        &mut self,
        by: By,
        words: &str,
        number: u32,
        name: Arc<str>,
        file: &[u8],
        track: tmds_core::tracks::TrackSource,
        driver: Driver,
        skin: Option<u8>,
        hide: &[u32],
    ) -> Result<GhostKey, Error> {
        let key = GhostKey::Number(number);
        let file = GhostFile::new(track, file, &driver.ghost);
        let skin = skin.or(file.block().and_then(|b| b.about.skin));
        let is_full = self.state.doc.shown_on(track) >= MAX_SHOWN + hide.len();
        // Whether there is room is checked with the edit: others may have come in since it began.
        let add = |cx: &mut EditCx| {
            cx.set(Part::Name(number), Some(Value::Text(name)));
            cx.set(Part::File(number), Some(Value::Ghost(file.into())));
            if let Some(s) = skin.filter(|s| *s != 0) {
                cx.set(
                    Part::Skin(Whose::Own(number)),
                    Some(Value::Number(s.into())),
                );
            }
            for n in is_full.then_some(&number).into_iter().chain(hide) {
                cx.set(Part::Shown(*n), Some(Value::Flag(false)));
            }
            Ok(())
        };
        self.history.edit(&mut self.state.doc, by.who, words, add)?;
        self.settle();
        // It need not be read again.
        let race = self.state.race.as_mut();
        if let Some(e) = race.and_then(|r| r.entry_mut(key)) {
            e.recording = Recording::Ready(Arc::new(driver));
        }
        Ok(key)
    }

    /// For tests: puts ghosts into the project as if they had been imported long ago, and shows as many as can be.
    #[cfg(any(test, feature = "made-up"))]
    pub fn put_ghosts(&mut self, files: Vec<GhostFile>) {
        let mut number = self.ghosts;
        let put = |cx: &mut EditCx| {
            for f in files {
                number += 1;
                if cx.doc().shown_on(f.track) >= MAX_SHOWN {
                    cx.set(Part::Shown(number), Some(Value::Flag(false)));
                }
                let name = GhostKey::Number(number).to_string();
                cx.set(Part::Name(number), Some(Value::Text(name.into())));
                cx.set(Part::File(number), Some(Value::Ghost(f.into())));
            }
            Ok(())
        };
        let by = crate::history::Caller::Start;
        let done = self.history.edit(&mut self.state.doc, by, "ghosts", put);
        debug_assert!(done.is_ok(), "they are sound");
        self.ghosts = number;
        self.settle();
    }

    /// For tests: whether the host has been asked for files that nobody has brought.
    #[cfg(any(test, feature = "made-up"))]
    pub fn is_waiting_for_files(&self) -> bool {
        self.jobs.has_asks()
    }

    /// For tests that make up what a file would hold.
    #[cfg(any(test, feature = "made-up"))]
    pub fn race_mut(&mut self) -> Option<&mut Race> {
        self.state.revision += 1;
        self.state.race.as_mut()
    }
}
