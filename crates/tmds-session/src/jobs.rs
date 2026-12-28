//! Long work: so far, reading and decoding the ghosts of the open track, and importing ghosts.
//!
//! A job gets its number when it starts. The session asks the host for the file, then hands out a [`Slice`] that knows everything it
//! needs. The host runs it on a thread or between frames and gives it back. Results take effect in the order the jobs were started
//! in, whichever is done first.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer};
use tmds_core::ghosts::{Ghost, GhostError, MedalGhost};
use tmds_core::tracks::{Track, TrackSource};
use tmds_sim::ghost::{Extra, Verdict, read_extra};
use tmds_sim::{Drive, World};

use crate::document::StepId;
use crate::drive::{Check, Rest, UpTo};
use crate::error::{Error, Kind};
use crate::film::{FilmMade, OffBy};
use crate::heard::Motion;
use crate::history::{By, Caller};
use crate::names::GhostKey;
use crate::own::{self, FileFrom, GhostFile, MAX_GHOSTS};
use crate::race::{Driver, Origin};
use crate::sounds::Working;
use crate::studio::Build;

/// Written `j7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobId(pub u32);

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "j{}", self.0)
    }
}

impl<'de> Deserialize<'de> for JobId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let number = text.strip_prefix('j').and_then(|n| n.parse().ok());
        number
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("a job is named like j7"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Running,
    Done,
    Failed(Error),
}

/// Finished jobs that are remembered, of each kind: opening a track with many ghosts must not push out what became of an import, and
/// whoever brings a whole project's ghosts at once can still ask about each.
const KEPT_READS: usize = 200;
const KEPT_IMPORTS: usize = MAX_GHOSTS;

/// What a job is for: a ghost of the race with this serial number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub race: u64,
    pub ghost: GhostKey,
}

/// A file that somebody brings, and what is to become of it.
#[derive(Clone, Debug)]
pub(crate) struct Import {
    pub by: By,
    /// Its place among the steps of everybody, for undo.
    pub begun: StepId,
    pub track: TrackSource,
    /// The ghost's, given at the start.
    pub number: u32,
    pub name: Option<Arc<str>>,
    pub file: FileFrom,
    /// It goes when whoever has brought it goes ([`crate::guests::Guests::visiting`]).
    pub visits: bool,
}

#[derive(Clone)]
pub(crate) enum What {
    /// Reads a ghost of the open race. Another race, and nobody wants it any more.
    Read(Target),
    Import(Import),
    /// Drives the buttons of one of the project's ghosts again, and compares.
    Check(u32),
    /// Gets somebody to the wheel.
    Drive,
    /// Works out what can be heard of a ghost.
    Sounds(GhostKey, Arc<Driver>),
    /// Makes what cars drive on, with these balloons.
    Ground(u8),
    /// The host makes a film. It has all it needs, whatever is opened meanwhile.
    /// For whom.
    Film(Caller),
}

impl What {
    /// Results take effect in the order the jobs were started in, but only within what has to do with each other: a long check holds up
    /// nobody who wants to drive.
    fn lane(&self) -> u8 {
        match self {
            Self::Read(_) | Self::Import(_) => 0,
            Self::Check(_) => 1,
            Self::Drive => 2,
            Self::Sounds(..) => 3,
            Self::Ground(_) => 4,
            Self::Film(_) => 5,
        }
    }
}

/// Why nothing will come of jobs that are given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    /// Another track is open. Imports go on.
    Track,
    /// The game is closed.
    Game,
}

/// What is known of a film.
#[derive(Clone, Debug, Default)]
pub(crate) struct FilmJob {
    /// How many of its pictures are in it, and of how many.
    pub progress: Option<(u64, u64)>,
    /// Which try it is: 0 and 1 are the first one.
    pub attempt: u8,
    /// Nobody wants it any more. Whoever makes it ends it: a film that has just been finished is there all the same.
    pub off: Option<OffBy>,
    /// What it is held back by: `drive`, `video`, `track`.
    pub waits_for: Option<&'static str>,
    pub made: Option<FilmMade>,
}

struct Job {
    what: What,
    state: JobState,
    /// What it has made.
    made: Option<GhostKey>,
    film: FilmJob,
}

impl Job {
    fn import(&self) -> Option<&Import> {
        match &self.what {
            What::Import(i) => Some(i),
            _ => None,
        }
    }
}

/// A file the host has to read, on the thread that has the game.
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    pub job: JobId,
    pub ghost: MedalGhost,
}

/// What has come of a slice.
pub(crate) enum Outcome {
    Ghost(Driver),
    Check(Check),
    Wheel(Rest),
    Sounds(Motion),
    Ground(Result<World, String>),
}

pub(crate) type Decoded = Result<Outcome, Error>;

enum Stage {
    Bytes(Arc<[u8]>),
    Ghost(Box<Ghost>),
    /// A ghost's buttons, on the way to the end of its drive.
    Check(Box<Drive>, Arc<GhostFile>, Arc<Driver>),
    UpTo(Box<UpTo>),
    Sounds(Box<Working>),
    Ground(Build),
    Done(Box<Decoded>),
}

/// Updates that are driven before anybody asks whether there is more time: about a millisecond.
const UPDATES: usize = 256;

/// Work to be done, with all it needs.
pub struct Slice {
    pub job: JobId,
    /// `None`: a file that somebody has brought.
    medal: Option<MedalGhost>,
    track: Option<Arc<Track>>,
    /// Somebody has just brought it: nobody knows yet whether it belongs to this track.
    is_new: bool,
    stage: Stage,
}

/// Which work comes first: what somebody waits for at the wheel, and last what only confirms something.
fn rank(s: &Slice) -> u8 {
    match s.stage {
        Stage::UpTo(_) | Stage::Ground(_) => 0,
        Stage::Check(..) => 2,
        _ => 1,
    }
}

/// Why a ghost somebody has brought does not go onto the open track, with the fingerprint `here`, as far as our own part of its file tells.
fn not_of_this_track(extra: Extra, here: impl Fn() -> [u8; 20]) -> Option<Error> {
    let block = match extra {
        Extra::Good(block) => block,
        // It was driven in the toolkit, and which track that was, or on which blocks of somebody's own, cannot be read any more. Laps and checkpoints would
        // often fit the game's track, too.
        Extra::Damaged(why) => {
            let text = format!(
                "This ghost is damaged ({why}), so nobody can tell which track it was driven on. Try to get the file again."
            );
            let e = Error::new(Kind::RefusedFile, text);
            return Some(e.with("why", "damaged"));
        }
        Extra::Newer { .. } => {
            let text = "This ghost is from a newer version of this app, which this one can't read. So it can't tell which track it was driven on.";
            let e = Error::new(Kind::RefusedFile, text);
            return Some(e.with("why", "newer"));
        }
        Extra::None => return None,
    };
    if block.track.fingerprint == here() {
        return None;
    }
    // Only a name that is one of the game's: any other text is somebody else's.
    let name = block.track.name.as_deref().and_then(TrackSource::parse);
    let name = name.map(|t| t.name());
    let text = "This ghost was driven on another track.";
    let e = Error::new(Kind::RefusedFile, text).with("why", "another_track");
    Some(match name {
        Some(name) => e.with("track", name),
        None => e,
    })
}

impl Slice {
    /// Whether it has to stand back while somebody drives, or wants to: a check. Whoever works on it stops then and gives it back.
    pub fn can_wait(&self) -> bool {
        rank(self) == 2
    }

    /// Our block names the track by its layout, which is more exact than laps, checkpoints and lines.
    fn other_track(&self, bytes: &[u8], ghost: &Ghost) -> Option<Error> {
        let track = self.track.as_ref().filter(|_| self.is_new)?;
        let here = || tmds_core::ghosts::TrackLayout::of(track).fingerprint();
        not_of_this_track(read_extra(bytes, ghost), here)
    }

    fn decode(&self, bytes: &[u8]) -> Result<Ghost, Error> {
        let Some(medal) = &self.medal else {
            return own::decode(bytes);
        };
        Ghost::decode(bytes).map_err(|e| {
            let e = GhostError::File {
                path: medal.path().unwrap_or_default(),
                source: Box::new(e),
            };
            Error::new(Kind::Failed, e.to_string())
        })
    }

    fn origin(&self) -> Origin {
        match self.medal {
            Some(_) => Origin::Game,
            None => Origin::Brought,
        }
    }

    /// The ghost does not belong to the track.
    fn misfit(&self, why: String) -> Error {
        if self.medal.is_some() {
            return Error::new(Kind::Failed, why);
        }
        let text = "This ghost was not driven on this track: its laps or checkpoints are others.";
        Error::new(Kind::RefusedFile, text).with("why", "another_track")
    }

    /// Goes on for as long as `more` says yes, at least one piece of it. Whether it is done.
    pub fn go(&mut self, mut more: impl FnMut() -> bool) -> bool {
        loop {
            let stage = std::mem::replace(&mut self.stage, Stage::Bytes(Arc::new([])));
            self.stage = match stage {
                Stage::Bytes(bytes) => match self.decode(&bytes) {
                    Ok(g) => match self.other_track(&bytes, &g) {
                        None => Stage::Ghost(Box::new(g)),
                        Some(e) => Stage::Done(Box::new(Err(e))),
                    },
                    Err(e) => Stage::Done(Box::new(Err(e))),
                },
                Stage::Ghost(g) => {
                    let driver = match &self.track {
                        Some(t) => {
                            Driver::on_track(*g, t, self.origin()).map_err(|e| self.misfit(e))
                        }
                        None => Ok(Driver::from(*g, None, self.origin())),
                    };
                    Stage::Done(Box::new(driver.map(Outcome::Ghost)))
                }
                Stage::Check(mut drive, file, ghost) => {
                    let before = drive.progress().driven;
                    if drive.advance(UPDATES).driven > before {
                        Stage::Check(drive, file, ghost)
                    } else {
                        let same = file
                            .block()
                            .map(|b| b.compare(&drive, &ghost.ghost, &file.bytes));
                        Stage::Done(Box::new(Ok(Outcome::Check(match same {
                            Some(Verdict::Same) => Check::Same,
                            Some(Verdict::Differs(d)) => {
                                Check::differs(&d, file.block().map_or(0, |b| b.sim_version))
                            }
                            None => Check::NotChecked("it has no buttons".into()),
                        }))))
                    }
                }
                Stage::UpTo(up_to) => match up_to.go(&mut more) {
                    Err(rest) => {
                        self.stage = Stage::UpTo(rest);
                        return false;
                    }
                    Ok(rest) => Stage::Done(Box::new(rest.map(Outcome::Wheel))),
                },
                Stage::Sounds(mut work) => match work.go() {
                    None => Stage::Sounds(work),
                    Some(m) => Stage::Done(Box::new(Ok(Outcome::Sounds(m)))),
                },
                Stage::Ground(build) => Stage::Done(Box::new(Ok(Outcome::Ground(build())))),
                done @ Stage::Done(_) => done,
            };
            if matches!(self.stage, Stage::Done(_)) {
                return true;
            }
            if !more() {
                return false;
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Jobs {
    next: u32,
    list: BTreeMap<JobId, Job>,
    asks: VecDeque<Ask>,
    slices: VecDeque<Slice>,
    /// Those that have not taken effect yet.
    open: BTreeSet<JobId>,
    results: BTreeMap<JobId, Decoded>,
}

impl Jobs {
    fn add(&mut self, what: What) -> JobId {
        self.next += 1;
        let id = JobId(self.next);
        let job = Job {
            what,
            state: JobState::Running,
            made: None,
            film: FilmJob::default(),
        };
        let is_import = job.import().is_some();
        let kept = if is_import { KEPT_IMPORTS } else { KEPT_READS };
        let alike = self
            .list
            .iter()
            .filter(|(_, j)| j.import().is_some() == is_import && j.state != JobState::Running);
        let over: Vec<JobId> = alike.map(|(id, _)| *id).collect();
        for old in &over[..over.len().saturating_sub(kept)] {
            self.list.remove(old);
        }
        self.list.insert(id, job);
        self.open.insert(id);
        id
    }

    /// Reads a medal ghost, whose file the host has.
    pub fn read_medal(&mut self, target: Target, ghost: MedalGhost) -> JobId {
        let id = self.add(What::Read(target));
        self.asks.push_back(Ask { job: id, ghost });
        id
    }

    /// Reads one of the project's own ghosts, whose file the document has.
    pub fn read_own(
        &mut self,
        target: Target,
        file: &GhostFile,
        track: Option<Arc<Track>>,
    ) -> JobId {
        let id = self.add(What::Read(target));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track,
            is_new: false,
            stage: Stage::Bytes(Arc::clone(&file.bytes)),
        });
        id
    }

    /// Drives a ghost's buttons again, in a world that is its own.
    pub fn check(
        &mut self,
        number: u32,
        file: &Arc<GhostFile>,
        ghost: &Arc<Driver>,
        world: World,
    ) -> Option<JobId> {
        let drive = file.block()?.drive(world).ok()?;
        let id = self.add(What::Check(number));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track: None,
            is_new: false,
            stage: Stage::Check(Box::new(drive), Arc::clone(file), Arc::clone(ghost)),
        });
        Some(id)
    }

    /// Whether somebody is still at that.
    pub fn is_at_sounds_of(&self, key: GhostKey) -> bool {
        let is = |j: &Job| {
            j.state == JobState::Running && matches!(&j.what, What::Sounds(k, _) if *k == key)
        };
        self.list.values().any(is)
    }

    /// Works out what can be heard of a ghost.
    pub fn sounds(&mut self, key: GhostKey, of: Arc<Driver>, work: Working) -> JobId {
        let id = self.add(What::Sounds(key, of));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track: None,
            is_new: false,
            stage: Stage::Sounds(Box::new(work)),
        });
        id
    }

    /// Makes what cars drive on, of files that have been read.
    pub fn ground(&mut self, balloon: u8, build: Build) {
        let id = self.add(What::Ground(balloon));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track: None,
            is_new: false,
            stage: Stage::Ground(build),
        });
    }

    /// Somebody wants to the wheel. What it needs is not known yet.
    pub fn drive(&mut self) -> JobId {
        self.add(What::Drive)
    }

    /// The host makes a film, and says when it is done.
    pub fn film(&mut self, who: Caller) -> JobId {
        self.add(What::Film(who))
    }

    /// The films that are being made, and for whom.
    pub fn films(&self) -> impl Iterator<Item = (JobId, Caller)> {
        self.open
            .iter()
            .filter_map(|id| match self.list.get(id)?.what {
                What::Film(who) => Some((*id, who)),
                _ => None,
            })
    }

    /// For whom a film is or was, if it is one.
    pub fn whose_film(&self, id: JobId) -> Option<Caller> {
        match self.list.get(&id)?.what {
            What::Film(who) => Some(who),
            _ => None,
        }
    }

    pub fn film_job(&self, id: JobId) -> Option<&FilmJob> {
        Some(&self.list.get(&id)?.film)
    }

    pub fn film_job_mut(&mut self, id: JobId) -> Option<&mut FilmJob> {
        Some(&mut self.list.get_mut(&id)?.film)
    }

    /// The work for [`Jobs::drive`] that takes over a ghost. Before all others: somebody waits for it.
    pub fn up_to(&mut self, job: JobId, up_to: UpTo) {
        self.slices.push_front(Slice {
            job,
            medal: None,
            track: None,
            is_new: false,
            stage: Stage::UpTo(Box::new(up_to)),
        });
    }

    /// A job that needed nobody's work, or got nowhere.
    pub fn end(&mut self, id: JobId, state: JobState) {
        self.open.remove(&id);
        self.set_state(id, state, None);
    }

    pub fn import(&mut self, import: Import, track: Option<Arc<Track>>) -> JobId {
        let bytes = Arc::clone(&import.file.0);
        let id = self.add(What::Import(import));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track,
            is_new: true,
            stage: Stage::Bytes(bytes),
        });
        id
    }

    /// The imports that are still going on.
    fn imports(&self) -> impl DoubleEndedIterator<Item = (JobId, &Import)> {
        let open = self.open.iter();
        open.filter_map(|id| Some((*id, self.list.get(id)?.import()?)))
    }

    /// How many ghosts are on their way, and the bytes of their files.
    pub fn load(&self) -> (usize, usize) {
        let all = self.imports().map(|(_, i)| i.file.0.len());
        all.fold((0, 0), |(n, sum), bytes| (n + 1, sum + bytes))
    }

    /// The numbers of the ghosts that are on their way.
    pub fn coming(&self) -> BTreeMap<u32, JobId> {
        self.imports().map(|(id, i)| (i.number, id)).collect()
    }

    /// The import that this caller has begun last, if it is still going on: its job, its ghost's number and its place among the steps.
    pub fn last_import(&self, who: Caller) -> Option<(JobId, u32, StepId)> {
        let mut theirs = self.imports().filter(|(_, i)| i.by.who == who);
        theirs.next_back().map(|(id, i)| (id, i.number, i.begun))
    }

    /// Who has begun this import, if it is one.
    pub fn importer(&self, id: JobId) -> Option<Caller> {
        Some(self.list.get(&id)?.import()?.by.who)
    }

    /// Calls a job off. What still comes of it is dropped.
    pub fn cancel(&mut self, id: JobId, why: Error) {
        self.open.remove(&id);
        self.results.remove(&id);
        self.asks.retain(|a| a.job != id);
        self.slices.retain(|s| s.job != id);
        self.set_state(id, JobState::Failed(why), None);
    }

    /// What a finished job has made.
    pub fn made(&self, id: JobId) -> Option<GhostKey> {
        self.list.get(&id)?.made
    }

    /// A film is there.
    pub fn film_is_there(&mut self, id: JobId, made: FilmMade) {
        self.end(id, JobState::Done);
        if let Some(j) = self.film_job_mut(id) {
            j.made = Some(made);
        }
    }

    pub fn state(&self, id: JobId) -> Option<&JobState> {
        self.list.get(&id).map(|j| &j.state)
    }

    pub fn is_busy(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether the host has something to do for them now. Not while it only waits for a thread, nor for what waits until nobody drives.
    pub fn wants_host(&self, driving: bool) -> bool {
        let now = |s: &Slice| !(driving && s.can_wait());
        !self.asks.is_empty() || self.slices.iter().any(now)
    }

    #[cfg(any(test, feature = "made-up"))]
    pub fn has_asks(&self) -> bool {
        !self.asks.is_empty()
    }

    pub fn next_ask(&mut self) -> Option<Ask> {
        self.asks.pop_front()
    }

    pub fn answer(&mut self, a: Ask, track: Option<Arc<Track>>, file: Result<Vec<u8>, String>) {
        match file {
            Ok(bytes) => self.slices.push_back(Slice {
                job: a.job,
                medal: Some(a.ghost),
                track,
                is_new: false,
                stage: Stage::Bytes(bytes.into()),
            }),
            Err(e) => self.finish(a.job, Err(Error::new(Kind::Failed, e))),
        }
    }

    /// `driving`: somebody is at the wheel, or on the way to it.
    pub fn next_slice(&mut self, driving: bool) -> Option<Slice> {
        let all = self.slices.iter().enumerate();
        let now = all.filter(|(_, s)| !(driving && s.can_wait()));
        let (at, _) = now.min_by_key(|(at, s)| (rank(s), *at))?;
        self.slices.remove(at)
    }

    pub fn give_back(&mut self, s: Slice) {
        match s.stage {
            Stage::Done(r) => self.finish(s.job, *r),
            // Not done: it goes on before the others, unless it was given up meanwhile.
            _ if self.open.contains(&s.job) => self.slices.push_front(s),
            _ => {}
        }
    }

    pub fn finish(&mut self, id: JobId, r: Decoded) {
        // One that was given up is not wanted any more.
        if self.open.contains(&id) {
            self.results.insert(id, r);
        }
    }

    /// The next result that may take effect: that of the oldest open job of a lane.
    pub fn next_result(&mut self) -> Option<(JobId, What, Decoded)> {
        let mut lanes = BTreeSet::new();
        let first = |id: &&JobId| {
            let lane = self.list.get(id).map(|j| j.what.lane());
            lanes.insert(lane) && self.results.contains_key(id)
        };
        let id = *self.open.iter().find(first)?;
        let r = self.results.remove(&id)?;
        self.open.remove(&id);
        let what = self.list.get(&id)?.what.clone();
        Some((id, what, r))
    }

    pub fn set_state(&mut self, id: JobId, state: JobState, made: Option<GhostKey>) {
        if let Some(j) = self.list.get_mut(&id) {
            j.state = state;
            j.made = made;
            // The file of an import is in the document now, or not wanted.
            if let What::Import(i) = &mut j.what {
                i.file = FileFrom(Arc::new([]));
            }
        }
    }

    /// What they were for is gone: nothing waits for them any more, and what still comes of them is dropped.
    pub fn give_up(&mut self, over: Over) {
        let ends = |id: &&JobId| {
            let job = self.list.get(id);
            let is_film = job.is_some_and(|j| matches!(j.what, What::Film(_)));
            let import = job.and_then(Job::import);
            !is_film && (over == Over::Game || import.is_none())
        };
        let all: Vec<JobId> = self.open.iter().filter(ends).copied().collect();
        let why = match over {
            Over::Track => gone("another track has been opened"),
            Over::Game => gone("the game has been closed"),
        };
        for id in all {
            self.cancel(id, why.clone());
        }
    }
}

/// What a job was for is no longer there.
pub(crate) fn gone(why: &str) -> Error {
    let text = format!("What this was for is no longer there: {why}.");
    Error::new(Kind::Conflict, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It may have been driven on one of the game's tracks with other blocks on it, and laps and checkpoints would name the game's.
    #[test]
    fn a_ghost_whose_own_part_cannot_be_read_goes_onto_no_track() {
        let why = |extra| {
            let e = not_of_this_track(extra, || [7; 20])?;
            let (_, why) = e.data.iter().find(|(k, _)| *k == "why")?;
            Some(why.clone())
        };
        assert_eq!(why(Extra::None), None);
        assert_eq!(why(Extra::Damaged("its length")), Some("damaged".into()));
        for (version, part) in [(2, None), (1, Some(9))] {
            assert_eq!(why(Extra::Newer { version, part }), Some("newer".into()));
        }
    }
}
