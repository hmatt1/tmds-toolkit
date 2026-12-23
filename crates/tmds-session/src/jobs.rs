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

use crate::error::{Error, Kind};
use crate::history::By;
use crate::names::GhostKey;
use crate::own::{self, FileFrom, GhostFile};
use crate::race::Driver;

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

/// Finished jobs that are remembered.
const KEPT: usize = 200;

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
    pub track: TrackSource,
    /// The ghost's, given at the start.
    pub number: u32,
    pub name: Option<Arc<str>>,
    pub file: FileFrom,
}

#[derive(Clone, Debug)]
pub(crate) enum What {
    /// Reads a ghost of the open race. Another race, and nobody wants it any more.
    Read(Target),
    Import(Import),
}

struct Job {
    id: JobId,
    what: What,
    state: JobState,
    /// What it has made.
    made: Option<GhostKey>,
}

/// A file the host has to read, on the thread that has the game.
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    pub job: JobId,
    pub ghost: MedalGhost,
}

pub(crate) type Decoded = Result<Driver, Error>;

enum Stage {
    Bytes(Arc<[u8]>),
    Ghost(Box<Ghost>),
    Done(Box<Decoded>),
}

/// Work to be done, with all it needs.
pub struct Slice {
    pub job: JobId,
    /// `None`: a file that somebody has brought.
    medal: Option<MedalGhost>,
    track: Option<Arc<Track>>,
    stage: Stage,
}

impl Slice {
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
                    Ok(g) => Stage::Ghost(Box::new(g)),
                    Err(e) => Stage::Done(Box::new(Err(e))),
                },
                Stage::Ghost(g) => Stage::Done(Box::new(match &self.track {
                    Some(t) => Driver::on_track(*g, t).map_err(|e| self.misfit(e)),
                    None => Ok(Driver::new(*g, None)),
                })),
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
    list: VecDeque<Job>,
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
        self.list.push_back(Job {
            id,
            what,
            state: JobState::Running,
            made: None,
        });
        while self.list.len() > KEPT && self.list[0].state != JobState::Running {
            self.list.pop_front();
        }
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
            stage: Stage::Bytes(Arc::clone(&file.bytes)),
        });
        id
    }

    pub fn import(&mut self, import: Import, track: Option<Arc<Track>>) -> JobId {
        let bytes = Arc::clone(&import.file.0);
        let id = self.add(What::Import(import));
        self.slices.push_back(Slice {
            job: id,
            medal: None,
            track,
            stage: Stage::Bytes(bytes),
        });
        id
    }

    /// The imports that are still going on.
    pub fn imports(&self) -> usize {
        let open = self.list.iter().filter(|j| j.state == JobState::Running);
        open.filter(|j| matches!(j.what, What::Import(_))).count()
    }

    /// What a finished job has made.
    pub fn made(&self, id: JobId) -> Option<GhostKey> {
        self.list.iter().find(|j| j.id == id)?.made
    }

    pub fn state(&self, id: JobId) -> Option<&JobState> {
        self.list.iter().find(|j| j.id == id).map(|j| &j.state)
    }

    pub fn is_busy(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether the host has something to do for them now. Not while it only waits for a thread.
    pub fn wants_host(&self) -> bool {
        !self.asks.is_empty() || !self.slices.is_empty()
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
                stage: Stage::Bytes(bytes.into()),
            }),
            Err(e) => self.finish(a.job, Err(Error::new(Kind::Failed, e))),
        }
    }

    pub fn next_slice(&mut self) -> Option<Slice> {
        self.slices.pop_front()
    }

    pub fn give_back(&mut self, s: Slice) {
        match s.stage {
            Stage::Done(r) => self.finish(s.job, *r),
            // Not done: it goes on before the others.
            _ => self.slices.push_front(s),
        }
    }

    pub fn finish(&mut self, id: JobId, r: Decoded) {
        // One that was given up is not wanted any more.
        if self.open.contains(&id) {
            self.results.insert(id, r);
        }
    }

    /// The next result that may take effect: that of the oldest open job.
    pub fn next_result(&mut self) -> Option<(JobId, What, Decoded)> {
        let id = *self.open.first()?;
        let r = self.results.remove(&id)?;
        self.open.remove(&id);
        let what = self.list.iter().find(|j| j.id == id)?.what.clone();
        Some((id, what, r))
    }

    pub fn set_state(&mut self, id: JobId, state: JobState, made: Option<GhostKey>) {
        if let Some(j) = self.list.iter_mut().find(|j| j.id == id) {
            j.state = state;
            j.made = made;
            // The file of an import is in the document now, or not wanted.
            if let What::Import(i) = &mut j.what {
                i.file = FileFrom(Arc::new([]));
            }
        }
    }

    /// What they were for is gone: nothing waits for them any more, and what still comes of them is dropped. `all`: the imports, too, which
    /// go on when another track is opened.
    pub fn give_up(&mut self, all: bool) {
        let is_over = |j: &&Job| all || matches!(j.what, What::Read(_));
        let over = self.list.iter().filter(|j| self.open.contains(&j.id));
        let over: BTreeSet<JobId> = over.filter(is_over).map(|j| j.id).collect();
        for id in &over {
            self.open.remove(id);
            self.results.remove(id);
            self.set_state(*id, JobState::Failed(gone()), None);
        }
        self.asks.retain(|a| !over.contains(&a.job));
        self.slices.retain(|s| !over.contains(&s.job));
    }
}

pub(crate) fn gone() -> Error {
    Error::new(
        Kind::Conflict,
        "What this was for is no longer there: another track has been opened.",
    )
}
