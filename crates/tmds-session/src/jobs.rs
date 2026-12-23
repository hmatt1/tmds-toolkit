//! Long work: so far, reading and decoding the ghosts of the open track.
//!
//! A job gets its number when it starts. The session asks the host for the file, then hands out a [`Slice`] that knows everything it
//! needs. The host runs it on a thread or between frames and gives it back. Results take effect in the order the jobs were started
//! in, whichever is done first.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer};
use tmds_core::ghosts::{Ghost, GhostError, MedalGhost};
use tmds_core::tracks::Track;

use crate::error::{Error, Kind};
use crate::names::GhostKey;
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

struct Job {
    id: JobId,
    target: Target,
    state: JobState,
}

/// A file the host has to read, on the thread that has the game.
#[derive(Clone, Copy, Debug)]
pub struct Ask {
    pub job: JobId,
    pub ghost: MedalGhost,
}

pub(crate) type Decoded = Result<Driver, Error>;

enum Stage {
    Bytes(Vec<u8>),
    Ghost(Box<Ghost>),
    Done(Box<Decoded>),
}

/// Work to be done, with all it needs.
pub struct Slice {
    pub job: JobId,
    ghost: MedalGhost,
    track: Option<Arc<Track>>,
    stage: Stage,
}

impl Slice {
    /// Goes on for as long as `more` says yes, at least one piece of it. Whether it is done.
    pub fn go(&mut self, mut more: impl FnMut() -> bool) -> bool {
        loop {
            let stage = std::mem::replace(&mut self.stage, Stage::Bytes(Vec::new()));
            self.stage = match stage {
                Stage::Bytes(bytes) => match Ghost::decode(&bytes) {
                    Ok(g) => Stage::Ghost(Box::new(g)),
                    Err(e) => {
                        let e = GhostError::File {
                            path: self.ghost.path().unwrap_or_default(),
                            source: Box::new(e),
                        };
                        Stage::Done(Box::new(Err(Error::new(Kind::Failed, e.to_string()))))
                    }
                },
                Stage::Ghost(g) => Stage::Done(Box::new(match &self.track {
                    Some(t) => Driver::on_track(*g, t).map_err(|e| Error::new(Kind::Failed, e)),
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
    pub fn start(&mut self, target: Target, ghost: MedalGhost) -> JobId {
        self.next += 1;
        let id = JobId(self.next);
        self.list.push_back(Job {
            id,
            target,
            state: JobState::Running,
        });
        while self.list.len() > KEPT && self.list[0].state != JobState::Running {
            self.list.pop_front();
        }
        self.open.insert(id);
        self.asks.push_back(Ask { job: id, ghost });
        id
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
                ghost: a.ghost,
                track,
                stage: Stage::Bytes(bytes),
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
    pub fn next_result(&mut self) -> Option<(JobId, Target, Decoded)> {
        let id = *self.open.first()?;
        let r = self.results.remove(&id)?;
        self.open.remove(&id);
        let target = self.list.iter().find(|j| j.id == id)?.target;
        Some((id, target, r))
    }

    pub fn set_state(&mut self, id: JobId, state: JobState) {
        if let Some(j) = self.list.iter_mut().find(|j| j.id == id) {
            j.state = state;
        }
    }

    /// What they were for is gone: nothing waits for them any more, and what still comes of them is dropped.
    pub fn give_up(&mut self) {
        for id in std::mem::take(&mut self.open) {
            self.set_state(id, JobState::Failed(gone()));
        }
        self.asks.clear();
        self.slices.clear();
        self.results.clear();
    }
}

pub(crate) fn gone() -> Error {
    Error::new(
        Kind::Conflict,
        "What this was for is no longer there: another track has been opened.",
    )
}
