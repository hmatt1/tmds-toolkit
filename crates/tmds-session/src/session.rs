//! The state, and the one place where it changes.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, MedalGhost};
use tmds_core::tracks::fx;

use crate::clock::{Sight, Transport};
use crate::commands::{
    Around, Command, Edit, EditUndo, JobCx, Start, Undone, View, ViewCx, call_command, call_query,
};
use crate::document::{Document, EditCx, Part, Value};
use crate::error::{Error, Kind};
use crate::history::{By, History};
use crate::jobs::{Ask, Decoded, Import, JobId, JobState, Jobs, Over, Slice, Target, What, gone};
use crate::names::GhostKey;
use crate::own::{GhostFile, MAX_SHOWN};
use crate::race::{Driver, Race, Recording};
use crate::sounds::Loudness;
use crate::studio::Report;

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
    /// The person's own, whatever is open.
    pub sound: Loudness,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            transport: Transport::default(),
            followed: GhostKey::Medal(Medal::Gold),
            behind: Behind::default(),
            sound: Loudness::default(),
        }
    }
}

/// Everything a view can read.
#[derive(Default)]
pub struct State {
    pub doc: Document,
    /// The ghosts of the open track, if it has any.
    pub race: Option<Race>,
    pub stage: Stage,
    /// The numbers of ghosts that are being imported, each with its job. They are in no list yet.
    pub coming: BTreeMap<u32, JobId>,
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
            coming: &self.coming,
        }
    }

    /// The ghost that is followed: the chosen one, or the best one shown.
    pub fn focus(&self) -> Option<(GhostKey, &Arc<Driver>)> {
        self.race.as_ref()?.focus(&self.doc, self.stage.followed)
    }

    pub fn is_ready(&self) -> bool {
        self.sight().is_ready()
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

    /// Whether the picture shows a moment after the start.
    pub fn has_started(&self) -> bool {
        self.stage.transport.moment() > 0.0
    }

    /// Where the followed car is, in u.
    pub fn focus_position(&self) -> Option<[f32; 3]> {
        let t = &self.stage.transport;
        let (key, d) = self.focus()?;
        let pose = d.ghost.pose_at(self.own_ticks(key), t.interpolation())?;
        Some(pose.matrix.m[3].map(|v| fx::to_f64(v) as f32))
    }

    /// What a picture of it depends on: equal means the same picture.
    pub fn picture_key(&self) -> (u64, u64) {
        (self.revision, self.stage.transport.moment().to_bits())
    }
}

/// What an import is called in the list of steps.
fn import_words(number: u32) -> String {
    format!("Import {}", GhostKey::Number(number))
}

pub struct Session {
    state: State,
    history: History,
    jobs: Jobs,
    /// Races opened so far.
    races: u64,
    /// The number of the project's last ghost. It only grows: undoing an import does not free it.
    ghosts: u32,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            state: State::default(),
            history: History::new(HISTORY_LIMIT),
            jobs: Jobs::default(),
            races: 0,
            ghosts: 0,
        }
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
        command.run(self, by.into())
    }

    /// Runs a command or answers a query from outside, by its name and with JSON.
    ///
    /// # Errors
    /// No such command, wrong parameters, or the command's own error.
    pub fn call(&mut self, by: impl Into<By>, name: &str, params: Json) -> Result<Json, Error> {
        // Which of the two it is, the parameters are for one of them only.
        if crate::commands::specs().all(|s| s.name != name) {
            return Err(Error::new(Kind::NoSuchCommand, "there is no such command"));
        }
        if let Some(r) = call_query(self, name, params.clone()) {
            return r;
        }
        call_command(self, by.into(), name, params)
            .unwrap_or_else(|| Err(Error::new(Kind::Internal, "the command is not connected")))
    }

    /// Something has changed: the list of ghosts follows the document, and the clock stays within what is left of the race.
    fn settle(&mut self) {
        let State {
            doc,
            race,
            stage,
            coming,
            ..
        } = &mut self.state;
        if let Some(race) = race {
            race.sync(doc);
        }
        let sight = Sight {
            race: race.as_ref(),
            doc,
            followed: stage.followed,
            coming,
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
            ..
        } = &mut self.state;
        let was = doc.clone();
        let around = Around(Sight {
            race: race.as_ref(),
            doc: &was,
            followed: stage.followed,
            coming,
        });
        let words = e.words();
        let run = |cx: &mut EditCx| e.run(cx, &around);
        let (out, changed) = self.history.edit(doc, by, &words, run)?;
        if changed {
            self.settle();
        }
        Ok(out)
    }

    pub(crate) fn run_view<V: View>(&mut self, v: V, by: By) -> Result<V::Out, Error> {
        let State {
            doc,
            race,
            stage,
            coming,
            ..
        } = &mut self.state;
        let was = stage.clone();
        let mut cx = ViewCx {
            sight: Sight {
                race: race.as_ref(),
                doc,
                followed: stage.followed,
                coming,
            },
            stage,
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

    pub(crate) fn run_undo(&mut self, _: EditUndo, by: By) -> Result<Undone, Error> {
        // An import that is still going on is what the caller did last: it is called off, and never becomes a step.
        if let Some((job, number, begun)) = self.jobs.last_import(by.who)
            && self.history.last_of(by.who).is_none_or(|step| step < begun)
        {
            let why = "This import was called off before it was done.";
            self.jobs.cancel(job, Error::new(Kind::Cancelled, why));
            self.state.coming = self.jobs.coming();
            let undone = Some(import_words(number));
            return Ok(Undone { undone });
        }
        let undone = self.history.undo(&mut self.state.doc, by.who)?;
        if undone.is_some() {
            self.settle();
        }
        Ok(Undone { undone })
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

    /// Another track is open, with these ghosts or without any. They wait at the start.
    pub fn open_race(&mut self, race: Option<Race>) {
        self.races += 1;
        self.jobs.give_up(Over::Track);
        self.state.race = race.map(|r| Race {
            serial: self.races,
            ..r
        });
        if let Some(race) = &mut self.state.race {
            race.sync(&self.state.doc);
        }
        let start = self.state.start();
        self.state.stage.transport.rewind(start);
        self.state.revision += 1;
    }

    /// The game is closed, or another one takes its place, be it the same file again: nothing of the old one stays, and everything is
    /// as at the start. Its undo steps were about ghosts that are gone.
    pub fn close_game(&mut self) {
        self.jobs.give_up(Over::Game);
        self.state.coming.clear();
        self.open_race(None);
        // A view tells a new wish by this number, so it never goes back.
        let went_behind = self.state.stage.transport.went_behind;
        let sound = self.state.stage.sound;
        self.state.stage = Stage {
            sound,
            ..Stage::default()
        };
        self.state.stage.transport.went_behind = went_behind;
        self.state.doc = Document::default();
        self.history.clear();
    }

    /// Lets real time go by. Whether the picture has changed.
    pub fn advance(&mut self, seconds: f64, seen: Report) -> bool {
        self.state.seen = seen;
        let State {
            doc,
            race,
            stage,
            coming,
            ..
        } = &mut self.state;
        let sight = Sight {
            race: race.as_ref(),
            doc,
            followed: stage.followed,
            coming,
        };
        stage.transport.advance(sight, seen, seconds)
    }

    /// Whether the clock runs, if the next turn finds things as `seen`.
    pub fn is_running(&self, seen: Report) -> bool {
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
                GhostKey::Number(n) => {
                    let Some(file) = self.state.doc.file(n) else {
                        continue;
                    };
                    self.jobs.read_own(target, file, race.track.clone())
                }
            };
            if let Some(e) = race.entry_mut(key) {
                e.recording = Recording::Reading(id);
            }
        }
    }

    pub fn job(&self, id: JobId) -> Option<&JobState> {
        self.jobs.state(id)
    }

    /// The ghost a finished job has made.
    pub fn made(&self, id: JobId) -> Option<GhostKey> {
        self.jobs.made(id)
    }

    /// Whether anything is still being worked on, or waits for that.
    pub fn is_busy(&self) -> bool {
        self.jobs.is_busy() || self.has_waiting()
    }

    /// Whether the host should come again soon to go on with the jobs. Not while a thread works on them, which tells when it is done.
    pub fn has_work(&self) -> bool {
        self.jobs.wants_host() || self.has_waiting()
    }

    fn has_waiting(&self) -> bool {
        let race = self.state.race.as_ref();
        race.is_some_and(|r| !r.waiting(&self.state.doc).is_empty())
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
        self.jobs.next_slice()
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
            let (state, made) = match what {
                What::Read(target) => (self.take_recording(target, result), None),
                What::Import(import) => match result.and_then(|d| self.take_import(import, d)) {
                    Ok(key) => (JobState::Done, Some(key)),
                    Err(e) => (JobState::Failed(e), None),
                },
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

    fn take_recording(&mut self, target: Target, result: Decoded) -> JobState {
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

    /// An import has been read: it becomes a ghost of the project, as one edit of whoever asked for it.
    fn take_import(&mut self, i: Import, driver: Driver) -> Result<GhostKey, Error> {
        let key = GhostKey::Number(i.number);
        let file = GhostFile::new(i.track, &i.file.0, &driver.ghost);
        let name = i.name.unwrap_or_else(|| key.to_string().into());
        // By its number: a name can be somebody else's text, and these words end up in sentences of ours.
        let words = import_words(i.number);
        let is_full = self.state.doc.shown_on(i.track) >= MAX_SHOWN;
        // Whether there is room is checked with the edit: others may have come in since it began.
        let add = |cx: &mut EditCx| {
            cx.set(Part::Name(i.number), Some(Value::Text(name)));
            cx.set(Part::File(i.number), Some(Value::Ghost(file.into())));
            if is_full {
                cx.set(Part::Shown(i.number), Some(Value::Flag(false)));
            }
            Ok(())
        };
        let by = i.by.who;
        self.history.edit(&mut self.state.doc, by, &words, add)?;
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

    /// For tests that make up what a file would hold.
    #[cfg(any(test, feature = "made-up"))]
    pub fn race_mut(&mut self) -> Option<&mut Race> {
        self.state.revision += 1;
        self.state.race.as_mut()
    }
}
