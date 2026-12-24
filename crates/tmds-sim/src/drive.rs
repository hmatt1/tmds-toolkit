//! A drive: a start, a list of buttons, and everything that came of it. It can be driven live, changed in the middle, and driven in
//! small portions. A ghost file is made of one ([`crate::ghost`]).

use tmds_core::ghosts::{CarSample, RecordWriter, RecordingHeader};
use tmds_core::tracks::TriggerKind;

use crate::trace::Trace;
use crate::{Buttons, Events, PutBack, Rules, RunStart, State, Stop, World, step};

/// The most updates of a drive, countdown included: 30 minutes and 5 seconds.
pub const MAX_UPDATES: usize = 108_000;
/// A state is kept every so many updates, so a change never needs more than these again before it.
pub const SAVE_EVERY: usize = 60;

/// Why buttons were not taken. The drive is as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveError {
    /// More than [`MAX_UPDATES`].
    TooLong,
    /// The buttons of this update cannot be held together: see [`Buttons::is_possible`].
    Impossible { update: usize },
    /// The drive has fewer updates than that.
    NoSuchUpdate,
    /// The start names a piece ahead that the track does not have.
    NoSuchPiece,
}

impl std::fmt::Display for DriveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DriveError::TooLong => write!(f, "a drive has at most {MAX_UPDATES} updates"),
            DriveError::Impossible { update } => {
                write!(f, "update {update}: these buttons cannot be held together")
            }
            DriveError::NoSuchUpdate => f.write_str("the drive is not that long"),
            DriveError::NoSuchPiece => {
                f.write_str("the start names a piece the track does not have")
            }
        }
    }
}

impl std::error::Error for DriveError {}

/// Something that happened, for a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub update: usize,
    pub events: Events,
}

/// From a reset to the next one, or to the end. Y begins a new attempt; so does X before the first checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// Its first update: the one in which the button was pressed.
    pub first: usize,
    /// What it takes to drive it alone, without what came before.
    pub start: RunStart,
    records_from: usize,
    bytes_from: usize,
}

/// Everything at one moment, so that the drive can go back to it.
#[derive(Debug, Clone)]
struct Save {
    /// The state **before** this update.
    update: usize,
    state: State,
    writer: RecordWriter,
    records: usize,
    bytes: usize,
    attempts: usize,
    marks: usize,
}

/// How far a drive is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Updates driven, of [`Drive::buttons`].
    pub driven: usize,
    /// Updates that wait. The ones after the end of the race never come.
    pub left: usize,
    pub stop: Option<Stop>,
}

/// See the module's text.
#[derive(Debug, Clone)]
pub struct Drive {
    world: World,
    buttons: Vec<Buttons>,
    driven: usize,
    state: State,
    stop: Option<Stop>,
    saves: Vec<Save>,
    attempts: Vec<Attempt>,
    marks: Vec<Mark>,
    writer: RecordWriter,
    records: usize,
    /// The records' bytes of all attempts.
    bytes: Vec<u8>,
}

/// Keeps the one record of an update.
#[derive(Default)]
struct Sample(Option<CarSample>);

impl Trace for Sample {
    fn record(&mut self, sample: &CarSample) {
        self.0 = Some(*sample);
    }
}

impl Drive {
    /// A drive before its first update.
    pub fn new(world: World, start: RunStart) -> Self {
        let state = world.start_run(&start);
        let attempt = Attempt {
            first: 0,
            start,
            records_from: 0,
            bytes_from: 0,
        };
        Self {
            world,
            buttons: Vec::new(),
            driven: 0,
            state,
            stop: None,
            saves: Vec::new(),
            attempts: vec![attempt],
            marks: Vec::new(),
            writer: RecordWriter::default(),
            records: 0,
            bytes: Vec::new(),
        }
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// The buttons of every update, driven or not.
    pub fn buttons(&self) -> &[Buttons] {
        &self.buttons
    }

    /// The state after the last driven update.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Every update in which one of these happened: put back, go, checkpoint, lap, finish.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// All attempts, the present one last.
    pub fn attempts(&self) -> &[Attempt] {
        &self.attempts
    }

    pub fn attempt(&self) -> &Attempt {
        // There is always the first.
        &self.attempts[self.attempts.len() - 1]
    }

    pub fn progress(&self) -> Progress {
        Progress {
            driven: self.driven,
            left: self.buttons.len() - self.driven,
            stop: self.stop,
        }
    }

    fn check(&self, from: usize, more: &[Buttons]) -> Result<(), DriveError> {
        if more.len() > MAX_UPDATES.saturating_sub(from) {
            return Err(DriveError::TooLong);
        }
        match more.iter().position(|b| !b.is_possible()) {
            Some(i) => Err(DriveError::Impossible { update: from + i }),
            None => Ok(()),
        }
    }

    /// Adds updates at the end. [`Drive::advance`] drives them.
    pub fn extend(&mut self, more: &[Buttons]) -> Result<(), DriveError> {
        self.check(self.buttons.len(), more)?;
        self.buttons.extend_from_slice(more);
        Ok(())
    }

    /// Replaces the buttons from `update` on by these, any number of them. The drive goes back as far as it has to; what came before
    /// stays as it is, to the last bit. [`Drive::advance`] drives the rest again.
    ///
    /// Taking over at an update is this with no buttons.
    pub fn change_from(&mut self, update: usize, buttons: &[Buttons]) -> Result<(), DriveError> {
        if update > self.buttons.len() {
            return Err(DriveError::NoSuchUpdate);
        }
        self.check(update, buttons)?;
        self.buttons.truncate(update);
        self.buttons.extend_from_slice(buttons);
        if update > self.driven {
            return Ok(());
        }
        if update < self.driven {
            // The first save is that of update 0.
            let i = self.saves.partition_point(|s| s.update <= update).max(1) - 1;
            self.saves.truncate(i + 1);
            let s = &self.saves[i];
            self.driven = s.update;
            self.state = s.state;
            self.writer = s.writer;
            self.records = s.records;
            self.bytes.truncate(s.bytes);
            self.attempts.truncate(s.attempts);
            self.marks.truncate(s.marks);
        }
        self.stop = self.state.race.over.then_some(Stop::RaceOver);
        Ok(())
    }

    /// Drives up to `most` of the updates that wait.
    pub fn advance(&mut self, most: usize) -> Progress {
        for _ in 0..most {
            if self.drive_one(&mut ()).is_none() {
                break;
            }
        }
        self.progress()
    }

    /// One more update at the end, driven at once: for driving live. After the end of the race it gives [`Stop::RaceOver`].
    ///
    /// An update that would need a sixth near piece is refused and is not part of the drive: the car stands where it was before. Every
    /// further call tries again from there, so X or Y still help, as they would have in the real game at that moment.
    pub fn live<T: Trace>(&mut self, buttons: Buttons, trace: &mut T) -> Result<Events, Stop> {
        self.advance(usize::MAX);
        if self.buttons.len() == self.driven
            && matches!(self.stop, Some(Stop::SixthNearPiece { .. }))
        {
            self.stop = None;
        }
        if let Some(stop) = self.stop {
            return Err(stop);
        }
        if self.extend(&[buttons]).is_err() {
            return Err(Stop::Longest);
        }
        match (self.drive_one(trace), self.stop) {
            (Some(events), _) => Ok(events),
            (None, stop) => {
                // This update cannot be driven, so it is not part of the drive.
                self.buttons.pop();
                Err(stop.unwrap_or(Stop::RaceOver))
            }
        }
    }

    /// The next waiting update. `None` when there is none, or the drive cannot go on.
    fn drive_one<T: Trace>(&mut self, trace: &mut T) -> Option<Events> {
        let update = self.driven;
        if self.stop.is_some() {
            return None;
        }
        let &buttons = self.buttons.get(update)?;
        if (update - self.attempt().first).is_multiple_of(SAVE_EVERY)
            && self.saves.last().is_none_or(|s| s.update < update)
        {
            self.saves.push(Save {
                update,
                state: self.state,
                writer: self.writer,
                records: self.records,
                bytes: self.bytes.len(),
                attempts: self.attempts.len(),
                marks: self.marks.len(),
            });
        }
        let start = RunStart {
            before: self.state.buttons_before,
            piece_ahead: self.state.near.current,
        };
        // On a copy: an update that cannot be finished leaves nothing behind.
        let mut state = self.state;
        let mut sample = Sample::default();
        let events = match step(&self.world, &mut state, buttons, &mut (&mut sample, trace)) {
            Ok(events) => events,
            Err(stop) => {
                self.stop = Some(stop);
                return None;
            }
        };
        self.state = state;
        self.driven += 1;
        if events.put_back == Some(PutBack::Start) && update > self.attempt().first {
            self.attempts.push(Attempt {
                first: update,
                start,
                records_from: self.records,
                bytes_from: self.bytes.len(),
            });
            self.writer = RecordWriter::default();
        }
        if let Some(car) = sample.0 {
            self.bytes
                .extend_from_slice(self.writer.write(&car, true).as_bytes());
            self.records += 1;
        }
        if events.put_back.is_some()
            || events.started
            || events.checkpoints != 0
            || events.laps_ended != 0
            || events.finish.is_some()
        {
            self.marks.push(Mark { update, events });
        }
        if self.state.race.over {
            self.stop = Some(Stop::RaceOver);
        }
        Some(events)
    }

    /// The state before an update that has been driven, or after the last one. It drives at most [`SAVE_EVERY`] updates for it.
    pub fn state_at(&self, update: usize) -> Option<State> {
        if update >= self.driven {
            return (update == self.driven).then_some(self.state);
        }
        let save = &self.saves[self.saves.partition_point(|s| s.update <= update).max(1) - 1];
        let mut state = save.state;
        for &b in self.buttons.get(save.update..update)? {
            step(&self.world, &mut state, b, &mut ()).ok()?;
        }
        Some(state)
    }

    // ---- one attempt of several ----

    /// An earlier attempt as a drive of its own, to keep it. It is not driven yet: call [`Drive::advance`].
    pub fn only(&self, attempt: usize) -> Option<Drive> {
        let a = self.attempts.get(attempt)?;
        let end = self
            .attempts
            .get(attempt + 1)
            .map_or(self.buttons.len(), |next| next.first);
        let mut d = Drive::new(self.world.clone(), a.start);
        d.buttons.extend_from_slice(&self.buttons[a.first..end]);
        Some(d)
    }

    /// Forgets all attempts but the last, which goes on as it is. Update 0 is then its first.
    pub fn forget_earlier_attempts(&mut self) {
        let a = *self.attempt();
        if a.first == 0 {
            return;
        }
        let marks = self.marks.partition_point(|m| m.update < a.first);
        self.marks.drain(..marks);
        for m in &mut self.marks {
            m.update -= a.first;
        }
        self.buttons.drain(..a.first);
        self.bytes.drain(..a.bytes_from);
        self.driven -= a.first;
        self.records -= a.records_from;
        // The way to the first update of the attempt is gone. Its own start gives the same state after it.
        self.saves.retain(|s| s.update > a.first);
        for s in &mut self.saves {
            s.update -= a.first;
            s.records -= a.records_from;
            s.bytes -= a.bytes_from;
            s.attempts = 1;
            s.marks -= marks;
        }
        let first = Save {
            update: 0,
            state: self.world.start_run(&a.start),
            writer: RecordWriter::default(),
            records: 0,
            bytes: 0,
            attempts: 1,
            marks: 0,
        };
        self.saves.insert(0, first);
        self.attempts = vec![Attempt {
            first: 0,
            records_from: 0,
            bytes_from: 0,
            ..a
        }];
    }

    // ---- the last attempt, as a ghost has it ----

    /// The buttons of the last attempt, as far as it is driven.
    pub fn run(&self) -> &[Buttons] {
        &self.buttons[self.attempt().first..self.driven]
    }

    /// The marks of the last attempt.
    fn run_marks(&self) -> impl Iterator<Item = &Mark> {
        let first = self.attempt().first;
        self.marks.iter().filter(move |m| m.update >= first)
    }

    /// How many records the last attempt has.
    pub fn record_count(&self) -> usize {
        self.records - self.attempt().records_from
    }

    /// Their bytes, as the game's recorder writes them.
    pub fn records(&self) -> &[u8] {
        &self.bytes[self.attempt().bytes_from..]
    }

    /// The update of the last attempt in which its record 0 is written: the one after the "go". In a puzzle the countdown comes before what is recorded
    /// (`PuzzleTestDrive::update`), so there it is that of the "go" itself.
    pub fn first_record_update(&self) -> Option<usize> {
        let go = self.run_marks().find(|m| m.events.started)?;
        let later = usize::from(self.world.rules != Rules::Puzzle);
        Some(go.update + later - self.attempt().first)
    }

    /// The finish time of the last attempt, in full.
    pub fn finish_time(&self) -> Option<i32> {
        self.run_marks().find_map(|m| m.events.finish)
    }

    /// The header of the last attempt's recording.
    pub fn header(&self) -> RecordingHeader {
        let track = &self.world.track;
        // Both come from bytes of the track.
        let mut h = RecordingHeader::new(self.world.laps() as u8, track.checkpoint_count as u8);
        let line = track.pieces[usize::from(track.start)]
            .checkpoint_number
            .unwrap_or(0xFF);
        for m in self.run_marks() {
            let e = &m.events;
            // The game tests the finish lines first, so a checkpoint in the same update belongs to the new lap.
            for lap in (e.lap - i32::from(e.laps_ended) + 1)..=e.lap {
                h.set_checkpoint_time(line.into(), lap as u32, e.time as u32);
            }
            for (i, t) in track.triggers.iter().enumerate() {
                if e.checkpoints & (1 << i) != 0
                    && let TriggerKind::Checkpoint { number } = t.kind
                {
                    h.set_checkpoint_time(number.into(), e.lap as u32, e.time as u32);
                }
            }
        }
        h.finish_time = self.finish_time().unwrap_or(0) as u32;
        h
    }

    /// Check values of the last attempt ([`World::check_v1`]): after every `interval` updates and after the last one. `interval` is a
    /// multiple of [`SAVE_EVERY`].
    pub(crate) fn checks(&self, interval: usize) -> Vec<u64> {
        let first = self.attempt().first;
        let mut out: Vec<u64> = (1..)
            .map(|k| first + k * interval)
            .take_while(|&u| u < self.driven)
            .filter_map(|u| self.state_at(u))
            .map(|s| self.world.check_v1(&s))
            .collect();
        out.push(self.world.check_v1(&self.state));
        out
    }
}
