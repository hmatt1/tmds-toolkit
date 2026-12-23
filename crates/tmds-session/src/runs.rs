//! Runs (R5, `docs/studio/editor.md`): ghosts whose buttons can change. The document keeps a run's buttons ([`Run`]); what they come to is
//! driven again whenever they are others than before ([`Driven`]), from the first step that is not the same. So an edit, undo and a call from
//! outside take the same way, and the result depends on nothing but the buttons.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::{Ghost, Split, split_difference};
use tmds_core::tracks::{Track, TrackSource};
use tmds_sim::ghost::{About, write_ghost, write_plain};
use tmds_sim::{Buttons, Drive, MAX_UPDATES, RunStart, SAVE_EVERY, Stop, World};

use crate::commands::{
    Around, Done, Edit, EditUndo, PointIs, RunsDeleteSteps, RunsDiscard, RunsEdit, RunsGet,
    RunsInsertSteps, RunsKeep, RunsMovePresses, RunsSetPresses, SplitIs, TimelineClose,
    TimelineOpen, View, ViewCx, resolve,
};
use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{COUNTDOWN, file_of};
use crate::error::{Error, Kind};
use crate::history::By;
use crate::names::{GhostKey, GhostRef};
use crate::own::{GhostFile, MAX_NAME, MAX_SHOWN, SKINS, clean_name};
use crate::race::{Driver, Ground, Origin, Recording};
use crate::session::{Session, State};

/// Steps that are driven at once after a change. More go on in the next turns, as many in each.
const PORTION: usize = 100 * SAVE_EVERY;
/// The longest run, countdown included: 30 minutes.
pub const MAX_STEPS: usize = MAX_UPDATES;
/// Each holds a whole drive in memory.
pub const MAX_RUNS: usize = 20;
/// The countdown and one step of the race: with fewer there is nothing to see.
const LEAST: usize = COUNTDOWN as usize + 1;

/// The buttons of a run, with the names they have outside.
const BUTTONS: [(RunButton, Buttons); 8] = [
    (RunButton::Left, Buttons::LEFT),
    (RunButton::Right, Buttons::RIGHT),
    (RunButton::Accelerate, Buttons::ACCELERATE),
    (RunButton::Brake, Buttons::BRAKE),
    (RunButton::Down, Buttons::DOWN),
    (RunButton::Up, Buttons::UP),
    (RunButton::Respawn, Buttons::RESPAWN),
    (RunButton::Horn, Buttons::HORN),
];
/// Everything a run can have. Not the restart: a run begins once.
pub const OF_A_RUN: Buttons = Buttons(Buttons::ALL.0 & !Buttons::RESTART.0);
/// They act when they are pressed, not while they are held.
const ON_PRESS: Buttons = Buttons(Buttons::RESPAWN.0 | Buttons::HORN.0);

/// A button of a run, as in `drive.hold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunButton {
    Left,
    Right,
    Accelerate,
    Brake,
    Down,
    Up,
    Respawn,
    Horn,
}

impl RunButton {
    fn button(self) -> Buttons {
        let found = BUTTONS.iter().find(|(w, _)| *w == self);
        found.map_or(Buttons::NONE, |(_, b)| *b)
    }
}

fn all_of(which: Option<&[RunButton]>) -> Buttons {
    which.map_or(OF_A_RUN, |all| {
        let buttons = all.iter().map(|w| w.button());
        buttons.fold(Buttons::NONE, |a, b| a | b)
    })
}

/// A button that is held from one step to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Press {
    pub button: RunButton,
    pub from_step: i32,
    /// Not included.
    pub to_step: i32,
}

/// What a run is in the document.
#[derive(Clone, PartialEq, Eq)]
pub struct Run {
    pub track: TrackSource,
    /// The balloons it is driven with: on some tracks they decide a collision shape.
    pub balloon: u8,
    pub start: RunStart,
    /// One entry for each step, from the first of the countdown on.
    pub buttons: Arc<[Buttons]>,
    /// The ghost it was copied from, which may be gone by now.
    pub of: u32,
    /// Its recording and its buttons as they were.
    pub original: Arc<GhostFile>,
}

/// No list of buttons in a log.
impl fmt::Debug for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let steps = self.buttons.len();
        write!(f, "{steps} steps on {} of g{}", self.track.name(), self.of)
    }
}

impl Run {
    fn original_buttons(&self) -> &[Buttons] {
        self.original.block().map_or(&[], |b| &b.buttons)
    }

    /// The first step whose buttons are not those of the original.
    pub fn changed_from(&self) -> Option<i64> {
        first_difference(&self.buttons, self.original_buttons()).map(step_of)
    }

    fn with(&self, buttons: Vec<Buttons>) -> Value {
        Value::Run(Arc::new(Self {
            buttons: buttons.into(),
            ..self.clone()
        }))
    }
}

fn step_of(update: usize) -> i64 {
    update as i64 - COUNTDOWN
}

fn first_difference<T: PartialEq>(a: &[T], b: &[T]) -> Option<usize> {
    let first = a.iter().zip(b).position(|(a, b)| a != b);
    first.or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

// --- changing buttons ---------------------------------------------------------------------------------------

/// With `more` pressed as well. What cannot be held together with it is let go.
fn press(held: Buttons, more: Buttons) -> Buttons {
    let mut held = held;
    for (a, b) in [
        (Buttons::LEFT, Buttons::RIGHT),
        (Buttons::UP, Buttons::DOWN),
    ] {
        if more.has(a) {
            held = held.without(b);
        }
        if more.has(b) {
            held = held.without(a);
        }
    }
    held | more
}

/// A change of a list of buttons. Updates, not steps: 0 is the first of the countdown. A function and nothing else, so that a script's
/// variants need no document (editor.md 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rewrite {
    /// What `buttons` do between `from` and `to` becomes `presses`. Behind the end the list grows.
    Set {
        from: usize,
        to: usize,
        buttons: Buttons,
        presses: Vec<(Buttons, usize, usize)>,
    },
    /// What `buttons` do between `from` and `to` happens so much later, or earlier; it takes the place of what they did there.
    Move {
        from: usize,
        to: usize,
        by: isize,
        buttons: Buttons,
    },
    /// Room for more time. What is held on both sides of the place stays held.
    Insert {
        at: usize,
        steps: usize,
    },
    Delete {
        from: usize,
        to: usize,
    },
}

impl Rewrite {
    pub fn apply(&self, before: &[Buttons]) -> Vec<Buttons> {
        let mut out = before.to_vec();
        // The Y that a run may have begun with stays where it is: later it would be another beginning.
        let begins = out.iter().take_while(|b| b.has(Buttons::RESTART)).count();
        match self {
            Self::Set {
                from,
                to,
                buttons,
                presses,
            } => {
                out.resize(out.len().max(*to), Buttons::NONE);
                for b in &mut out[*from..*to] {
                    *b = b.without(*buttons);
                }
                for (button, first, end) in presses {
                    for b in &mut out[*first..*end] {
                        *b = press(*b, *button);
                    }
                }
            }
            Self::Move {
                from,
                to,
                by,
                buttons,
            } => {
                let to = (*to).min(before.len());
                let taken = before.get(*from..to).unwrap_or_default();
                for b in out.iter_mut().take(to).skip(*from) {
                    *b = b.without(*buttons);
                }
                let first = from.saturating_add_signed(*by);
                out.resize(out.len().max(first + taken.len()), Buttons::NONE);
                for (b, was) in out[first..].iter_mut().zip(taken) {
                    *b = press(b.without(*buttons), Buttons(was.0 & buttons.0));
                }
            }
            Self::Insert { at, steps } => {
                let at = (*at).max(begins).min(out.len());
                let held = match at.checked_sub(1).map(|i| (out.get(i), out.get(at))) {
                    Some((Some(a), Some(b))) => Buttons(a.0 & b.0).without(ON_PRESS),
                    _ => Buttons::NONE,
                };
                out.splice(at..at, std::iter::repeat_n(held, *steps));
            }
            Self::Delete { from, to } => {
                let to = (*to).min(out.len());
                out.drain((*from).max(begins).min(to)..to);
            }
        }
        out
    }
}

/// From when to when each button is held, by their beginning.
pub fn presses_of(held: &[Buttons], from: usize, to: usize) -> Vec<(Buttons, usize, usize)> {
    let mut out = Vec::new();
    for (_, button) in BUTTONS {
        let mut since = None;
        // One more than there are, in which everything is up.
        for at in from..=to.max(from) {
            let down = at < to && held.get(at).is_some_and(|b| b.has(button));
            match (since, down) {
                (None, true) => since = Some(at),
                (Some(first), false) => {
                    out.push((button, first, at));
                    since = None;
                }
                _ => {}
            }
        }
    }
    out.sort_by_key(|p| p.1);
    out
}

/// The commands that make `want` out of `now`: what a gesture sends that has begun with other buttons. None if they are the same.
pub fn to_make(
    run: GhostKey,
    now: &[Buttons],
    want: &[Buttons],
) -> (Option<RunsSetPresses>, Option<RunsDeleteSteps>) {
    let step = |update: usize| step_of(update) as i32;
    let shorter = want.len() < now.len();
    let cut = shorter.then(|| RunsDeleteSteps {
        run: run.into(),
        from_step: step(want.len()),
        to_step: step(now.len()),
    });
    let common = now.len().min(want.len());
    let first = first_difference(&now[..common], &want[..common]);
    let from = first.or_else(|| (want.len() > now.len()).then_some(common));
    let set = from.map(|from| {
        let same = now[..common]
            .iter()
            .rev()
            .zip(want[..common].iter().rev())
            .take_while(|(a, b)| a == b);
        let to = if want.len() > now.len() {
            want.len()
        } else {
            common - same.count()
        };
        let presses = presses_of(want, from, to);
        let named = |b: Buttons| BUTTONS.iter().find(|(_, x)| *x == b).map(|(w, _)| *w);
        let presses = presses.into_iter().filter_map(|(b, first, end)| {
            Some(Press {
                button: named(b)?,
                from_step: step(first),
                to_step: step(end),
            })
        });
        RunsSetPresses {
            buttons: None,
            ..RunsSetPresses::of(run, step(from), step(to), presses.collect::<Vec<_>>())
        }
    });
    (set, cut)
}

// --- driving them -------------------------------------------------------------------------------------------

/// How a run ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It is still being driven.
    Driving,
    Finished {
        time_raw: i32,
    },
    /// The buttons end before the finish. The step of each is the last one of the run.
    NoMoreButtons {
        step: i64,
    },
    /// Where the next step would need a sixth near piece.
    TooManyPieces {
        step: i64,
    },
    /// X before the first checkpoint begins the race again.
    BackToStart {
        step: i64,
    },
}

impl Ending {
    /// As `runs.get` says it.
    fn name(self) -> &'static str {
        match self {
            Self::Driving => "driving",
            Self::Finished { .. } => "finished",
            Self::NoMoreButtons { .. } => "no_more_buttons",
            Self::TooManyPieces { .. } => "too_many_pieces",
            Self::BackToStart { .. } => "back_to_start",
        }
    }

    pub fn step(self) -> Option<i64> {
        match self {
            Self::Driving | Self::Finished { .. } => None,
            Self::NoMoreButtons { step }
            | Self::TooManyPieces { step }
            | Self::BackToStart { step } => Some(step),
        }
    }
}

/// What the buttons of a run come to.
pub struct Driven {
    run: Arc<Run>,
    drive: Drive,
    track: Option<Arc<Track>>,
    original: Arc<Driver>,
    result: Option<Arc<Driver>>,
    parted: Option<i64>,
    back_to_start: bool,
}

impl Driven {
    fn new(run: &Arc<Run>, world: World, track: Option<Arc<Track>>) -> Result<Self, String> {
        let original = read(&run.original.bytes, track.as_deref())?;
        let mut d = Self {
            run: Arc::clone(run),
            drive: Drive::new(world, run.start),
            track,
            original: Arc::new(original),
            result: None,
            parted: None,
            back_to_start: false,
        };
        d.change_from(0);
        Ok(d)
    }

    /// The run has these buttons now. Nothing happens if they are the ones it had.
    fn follow(&mut self, run: &Arc<Run>) {
        if Arc::ptr_eq(&self.run, run) {
            return;
        }
        let was = std::mem::replace(&mut self.run, Arc::clone(run));
        let from = if was.start == run.start {
            first_difference(&was.buttons, &run.buttons)
        } else {
            self.drive = Drive::new(self.drive.world().clone(), run.start);
            Some(0)
        };
        if let Some(from) = from {
            self.change_from(from);
        }
    }

    fn change_from(&mut self, update: usize) {
        // It may have ended before: then nothing changes up to there.
        let from = update.min(self.drive.buttons().len());
        let changed = self.drive.change_from(from, &self.run.buttons[from..]);
        debug_assert_eq!(changed, Ok(()), "the commands see to it");
        self.back_to_start = false;
        self.go();
    }

    /// Drives on, one portion.
    fn go(&mut self) {
        self.drive.advance(PORTION);
        if let Some(second) = self.drive.attempts().get(1).map(|a| a.first) {
            // The update that goes back is not part of the run.
            let _ = self.drive.change_from(second, &[]);
            self.drive.advance(usize::MAX);
            self.back_to_start = true;
        }
        let plain = write_plain(&self.drive).ok();
        let result = plain.and_then(|file| read(&file, self.track.as_deref()).ok());
        self.result = result.map(Arc::new);
        let records =
            |d: &Arc<Driver>| first_difference(d.ghost.records(), self.original.ghost.records());
        let parted = self.result.as_ref().map_or(Some(0), records);
        self.parted = parted.map(|record| record as i64);
    }

    pub fn is_done(&self) -> bool {
        let p = self.drive.progress();
        p.left == 0 || p.stop.is_some()
    }

    pub fn run(&self) -> &Arc<Run> {
        &self.run
    }

    /// The run as a ghost, as far as it is driven. `None` if it does not get past the countdown.
    pub fn result(&self) -> Option<&Arc<Driver>> {
        self.result.as_ref()
    }

    /// The ghost it was copied from.
    pub fn original(&self) -> &Arc<Driver> {
        &self.original
    }

    /// The first step at which the car is not where the original's was, or stands or steers otherwise.
    pub fn parted(&self) -> Option<i64> {
        self.parted
    }

    /// The last step that is driven.
    pub fn last_step(&self) -> i64 {
        step_of(self.drive.progress().driven) - 1
    }

    pub fn ending(&self) -> Ending {
        let step = self.last_step();
        if let Some(time_raw) = self.drive.finish_time() {
            return Ending::Finished { time_raw };
        }
        match self.drive.progress().stop {
            _ if self.back_to_start => Ending::BackToStart { step },
            Some(Stop::SixthNearPiece { .. }) => Ending::TooManyPieces { step },
            _ if !self.is_done() => Ending::Driving,
            _ => Ending::NoMoreButtons { step },
        }
    }

    /// The times of the run, each with the original's.
    pub fn splits(&self) -> impl Iterator<Item = (&Split, Option<u32>)> {
        let splits = self.result.iter().flat_map(|r| &r.splits);
        splits.map(|s| (s, self.original.ghost.time_at(s.point)))
    }

    /// The places where the original's time was taken and this one's is not. Not known before all of it is driven.
    pub fn missed(&self) -> Vec<&Split> {
        let there = |s: &&Split| self.splits().all(|(own, _)| own.point != s.point);
        let all = self.original.splits.iter().filter(there);
        all.filter(|_| self.is_done()).collect()
    }

    /// The same drive, not driven yet, for whoever goes on from the middle of it.
    pub(crate) fn again(&self) -> Drive {
        let mut d = Drive::new(self.drive.world().clone(), self.run.start);
        let known = d.extend(self.drive.buttons());
        debug_assert_eq!(known, Ok(()), "they were driven");
        d
    }

    fn file(&self, skin: Option<u8>, today: Option<u32>) -> Result<Vec<u8>, Error> {
        let about = About {
            skin,
            date_utc: today,
            ..About::default()
        };
        write_ghost(&self.drive, &about).map_err(|e| match e {
            tmds_sim::ghost::WriteError::NotStarted => Error::new(
                Kind::NotNow,
                "this run does not get past the countdown, so there is nothing to keep",
            ),
            e => Error::new(Kind::Failed, format!("{e}.")),
        })
    }
}

fn read(file: &[u8], track: Option<&Track>) -> Result<Driver, String> {
    let mut ghost = Ghost::decode(file).map_err(|e| e.to_string())?;
    if let Some(t) = track {
        ghost = ghost.with_track(t).map_err(|e| e.to_string())?;
    }
    Ok(Driver::from(ghost, None, Origin::Brought))
}

// --- in the session -----------------------------------------------------------------------------------------

impl Document {
    pub fn run(&self, number: u32) -> Option<&Arc<Run>> {
        match self.get(Part::Run(number))? {
            Value::Run(r) => Some(r),
            _ => None,
        }
    }

    /// Where a ghost of the project was driven, whether it is a recording or a run.
    pub fn track_of(&self, number: u32) -> Option<TrackSource> {
        let file = self.file(number).map(|f| f.track);
        file.or_else(|| self.run(number).map(|r| r.track))
    }
}

impl State {
    /// What a run comes to. `None` if there is no such run, or what it is driven on is not there yet.
    pub fn driven(&self, number: u32) -> Option<&Driven> {
        self.runs.get(&number)
    }

    /// The buttons of a ghost, from the first step of the countdown on, if it has any.
    pub fn buttons(&self, key: GhostKey) -> Option<&[Buttons]> {
        let GhostKey::Number(n) = key else {
            return None;
        };
        let run = self.doc.run(n).map(|r| &*r.buttons);
        run.or_else(|| Some(&self.doc.file(n)?.block()?.buttons))
    }

    /// A run as a file, with its buttons and the paint it wears.
    pub(crate) fn run_file(&self, number: u32) -> Option<Vec<u8>> {
        let skin = self.doc.skin(Whose::Own(number));
        self.driven(number)?.file(skin, self.today).ok()
    }

    /// The runs that are not what they were copied from.
    pub(crate) fn changed_runs(&self) -> impl Iterator<Item = u32> + '_ {
        let runs = self.doc.runs();
        runs.filter(|(_, r)| r.changed_from().is_some())
            .map(|(n, _)| n)
    }

    /// Drives what has changed, and hands every run to the race as a ghost.
    pub(crate) fn sync_runs(&mut self) {
        let doc = &self.doc;
        self.runs.retain(|n, _| doc.run(*n).is_some());
        for (n, run) in doc.runs() {
            self.checks.remove(&n);
            let here = self.race.as_mut().filter(|r| r.source == run.track);
            if let Some(d) = self.runs.get_mut(&n) {
                d.follow(run);
            } else if let Some(race) = &here
                && let Some(Ground::Ready(world)) = race.grounds.get(usize::from(run.balloon))
                && let Ok(d) = Driven::new(run, world.clone(), race.track.clone())
            {
                self.runs.insert(n, d);
            }
            let Some(race) = here else { continue };
            let ground = race.grounds.get_mut(usize::from(run.balloon));
            let recording = match (self.runs.get(&n), ground) {
                (Some(d), _) => match d.result() {
                    Some(r) => Recording::Ready(Arc::clone(r)),
                    None => Recording::Failed("This run does not get past the countdown.".into()),
                },
                (None, Some(Ground::Failed(e))) => Recording::Failed(e.clone()),
                (None, Some(g)) => {
                    if matches!(g, Ground::Unknown) {
                        *g = Ground::Wanted;
                    }
                    Recording::Waiting
                }
                (None, None) => Recording::Failed("There are no such balloons.".into()),
            };
            if let Some(e) = race.entry_mut(GhostKey::Number(n)) {
                e.recording = recording;
            }
        }
    }

    /// Whether a run is still being driven.
    pub(crate) fn has_undriven(&self) -> bool {
        self.runs.values().any(|d| !d.is_done())
    }

    /// The timeline is about a ghost that is there, and with its buttons it begins with the countdown.
    pub(crate) fn sync_timeline(&mut self) {
        let open = self.stage.timeline;
        let there = |k: &GhostKey| self.race.as_ref().is_some_and(|r| r.entry(*k).is_some());
        self.stage.timeline = open.filter(there);
        let counted = self.stage.timeline.filter(|k| self.buttons(*k).is_some());
        if let Some(race) = &mut self.race {
            race.countdown_of = counted;
        }
    }
}

impl Session {
    /// One more portion of every run that is not driven to its end.
    pub(crate) fn drive_runs(&mut self) {
        if !self.state().has_undriven() {
            return;
        }
        for d in self.state_mut().runs.values_mut() {
            if !d.is_done() {
                d.go();
            }
        }
        self.turned();
    }

    /// What is driven at the wheel becomes the run it was taken over from.
    pub(crate) fn keep_in_run(
        &mut self,
        by: By,
        number: u32,
        name: Option<Arc<str>>,
    ) -> Result<GhostKey, Error> {
        let s = self.state();
        let (Some(w), Some(run)) = (s.drive.wheel(), s.doc.run(number)) else {
            return Err(Error::new(Kind::NotFound, "there is no such run"));
        };
        // So that it says why it cannot be kept, as for every other drive.
        file_of(w, None)?;
        let new = Run {
            start: w.drive().attempt().start,
            buttons: w.drive().run().into(),
            ..(**run).clone()
        };
        let words = format!("Drive on in g{number}");
        self.edit_as(by, &words, |cx| {
            cx.set(Part::Run(number), Some(Value::Run(new.into())));
            if let Some(name) = name {
                cx.set(Part::Name(number), Some(Value::Text(name)));
            }
            Ok(())
        })?;
        Ok(GhostKey::Number(number))
    }

    /// Takes back the making of a run, if that is the last thing that its maker did.
    fn undo_making_of(&mut self, by: By, number: u32) -> bool {
        self.history().has_just_made(by.who, number) && self.run_undo(EditUndo {}, by).is_ok()
    }

    /// A run as the file of a ghost, for when its game is closed.
    pub(crate) fn run_as_ghost(&self, number: u32) -> Option<GhostFile> {
        let d = self.state().driven(number)?;
        let file = self.state().run_file(number)?;
        let ghost = Ghost::decode(&file).ok()?;
        Some(GhostFile::new(d.run.track, &file, &ghost))
    }

    fn open_timeline(&mut self, key: GhostKey) {
        let stage = &mut self.state_mut().stage;
        stage.timeline = Some(key);
        stage.followed = key;
        stage.transport.playing = false;
        self.turned();
    }
}

// --- commands -----------------------------------------------------------------------------------------------

/// The run that is meant.
fn run_of(doc: &Document, run: GhostRef) -> Result<(u32, &Arc<Run>), Error> {
    let GhostKey::Number(n) = run.key else {
        return Err(Error::invalid(
            "a medal is no run: runs.edit makes one of a ghost with buttons",
        ));
    };
    match doc.run(n) {
        Some(r) => Ok((n, r)),
        None if doc.has(n) => {
            let text = "this ghost is no run: runs.edit makes one of it";
            Err(Error::needs("run", text).with("ghost", run.key.to_string()))
        }
        None => Err(Error::new(Kind::NotFound, "there is no such run")),
    }
}

/// The updates between two steps. `most`: the last step there can be.
fn stretch(from: i32, to: i32, most: usize) -> Result<(usize, usize), Error> {
    let at = |what: &str, step: i32| {
        let update = usize::try_from(i64::from(step) + COUNTDOWN).ok();
        let update = update.filter(|u| *u <= most);
        update.ok_or_else(|| Error::out_of_range(what, -COUNTDOWN as f64, step_of(most) as f64))
    };
    let (from, to) = (at("from_step", from)?, at("to_step", to)?);
    if from >= to {
        return Err(Error::invalid("to_step has to be after from_step"));
    }
    Ok((from, to))
}

/// Puts what comes out of a change into the document.
fn rewrite(cx: &mut EditCx, (n, run): (u32, Arc<Run>), change: &Rewrite) -> Result<Done, Error> {
    let after = change.apply(&run.buttons);
    if after.len() > MAX_UPDATES {
        return Err(Error::too_large("steps of a run", MAX_UPDATES));
    }
    if after.len() < LEAST {
        let text = "a run needs its countdown and one step of the race";
        return Err(Error::invalid(text));
    }
    if *after != *run.buttons {
        cx.set(Part::Run(n), Some(run.with(after)));
    }
    Ok(Done {})
}

fn found(cx: &EditCx, run: GhostRef) -> Result<(u32, Arc<Run>), Error> {
    run_of(cx.doc(), run).map(|(n, r)| (n, Arc::clone(r)))
}

impl Edit for RunsSetPresses {
    type Out = Done;

    fn words(&self) -> String {
        format!("Change the buttons of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<Done, Error> {
        let found = found(cx, self.run)?;
        let (from, to) = stretch(self.from_step, self.to_step, MAX_UPDATES)?;
        let buttons = all_of(self.buttons.as_deref());
        let mut presses = Vec::with_capacity(self.presses.len());
        for p in &self.presses {
            let (first, end) = stretch(p.from_step, p.to_step, MAX_UPDATES)?;
            if first < from || end > to {
                let text = "every press has to be between from_step and to_step";
                return Err(Error::invalid(text).with("field", "presses"));
            }
            let button = p.button.button();
            if !buttons.has(button) {
                let text = "every press has to be of one of the buttons that are changed";
                return Err(Error::invalid(text).with("field", "presses"));
            }
            presses.push((button, first, end));
        }
        let change = Rewrite::Set {
            from,
            to,
            buttons,
            presses,
        };
        rewrite(cx, found, &change)
    }
}

impl Edit for RunsMovePresses {
    type Out = Done;

    fn words(&self) -> String {
        format!("Move buttons of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<Done, Error> {
        let found = found(cx, self.run)?;
        let (from, to) = stretch(self.from_step, self.to_step, found.1.buttons.len())?;
        let least = -(from as i64);
        let most = (MAX_UPDATES - to) as i64;
        let by = i64::from(self.by_steps);
        if !(least..=most).contains(&by) {
            return Err(Error::out_of_range("by_steps", least as f64, most as f64));
        }
        let change = Rewrite::Move {
            from,
            to,
            by: by as isize,
            buttons: all_of(self.buttons.as_deref()),
        };
        rewrite(cx, found, &change)
    }
}

impl Edit for RunsInsertSteps {
    type Out = Done;

    fn words(&self) -> String {
        format!("Insert time into {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<Done, Error> {
        let found = found(cx, self.run)?;
        let len = found.1.buttons.len();
        let room = MAX_UPDATES - len;
        let steps = usize::try_from(self.steps).ok();
        let steps = steps.filter(|n| (1..=room).contains(n));
        let steps = steps.ok_or_else(|| Error::out_of_range("steps", 1.0, room as f64))?;
        let at = usize::try_from(i64::from(self.at_step) + COUNTDOWN).ok();
        let at = at.filter(|at| *at <= len).ok_or_else(|| {
            Error::out_of_range("at_step", -COUNTDOWN as f64, step_of(len) as f64)
        })?;
        rewrite(cx, found, &Rewrite::Insert { at, steps })
    }
}

impl Edit for RunsDeleteSteps {
    type Out = Done;

    fn words(&self) -> String {
        format!("Take time out of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<Done, Error> {
        let found = found(cx, self.run)?;
        let (from, to) = stretch(self.from_step, self.to_step, found.1.buttons.len())?;
        rewrite(cx, found, &Rewrite::Delete { from, to })
    }
}

#[derive(Serialize)]
pub struct RunNumber {
    pub run: String,
}

impl RunsEdit {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<RunNumber, Error> {
        let state = s.state();
        if let Some(e) = state.drive.in_the_way_of(by.who) {
            return Err(e);
        }
        let key = resolve(&state.sight(), self.ghost)?;
        let answer = |key: GhostKey| RunNumber {
            run: key.to_string(),
        };
        if let GhostKey::Number(n) = key
            && state.doc.run(n).is_some()
        {
            s.open_timeline(key);
            return Ok(answer(key));
        }
        let old = state.can_take_over(key)?;
        let race = state.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no race is open"))?;
        let file = state.doc.file(old).cloned();
        let file = file.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
        let block = file.block();
        let block = block.ok_or_else(|| Error::new(Kind::Internal, "its buttons are gone"))?;
        let name = match self.name {
            Some(n) => clean_name(&n)?,
            None => {
                const MORE: &str = ", edited";
                let name = state.doc.name(key).unwrap_or_default().chars();
                let name: String = name.take(MAX_NAME - MORE.len()).collect();
                clean_name(&format!("{}{MORE}", name.trim_end()))?
            }
        };
        let worn: BTreeSet<u8> = race.ghosts.iter().map(|e| e.skin).collect();
        let skin = (0..SKINS).find(|s| !worn.contains(s)).unwrap_or(0);
        let offset = state.doc.offset(Whose::Own(old));
        let is_full = state.doc.shown_on(file.track) >= MAX_SHOWN;
        let run = Run {
            track: file.track,
            balloon: block.balloon,
            start: block.start,
            buttons: block.buttons.as_slice().into(),
            of: old,
            original: Arc::clone(&file),
        };
        let number = s.next_ghost();
        let new = GhostKey::Number(number);
        s.edit_as(by, &format!("Edit {key}"), |cx| {
            cx.set(Part::Name(number), Some(Value::Text(name)));
            cx.set(Part::Run(number), Some(Value::Run(run.into())));
            let whose = Whose::Own(number);
            cx.set(Part::Skin(whose), Some(Value::Number(skin.into())));
            if offset != 0 {
                cx.set(Part::Offset(whose), Some(Value::Number(offset)));
            }
            if is_full {
                // The two have to be seen beside each other.
                return Err(Error::too_large("ghosts shown on one track", MAX_SHOWN));
            }
            cx.set(Part::Shown(old), Some(Value::Flag(true)));
            Ok(())
        })?;
        s.took_number(number);
        s.open_timeline(new);
        Ok(answer(new))
    }
}

/// What a run has become.
#[derive(Serialize)]
pub struct KeptRun {
    pub ghost: String,
}

impl RunsKeep {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<KeptRun, Error> {
        let name = self.name.map(|n| clean_name(&n)).transpose()?;
        let (n, _) = run_of(&s.state().doc, self.run)?;
        while s.state().driven(n).is_some_and(|d| !d.is_done()) {
            s.drive_runs();
        }
        let state = s.state();
        let d = state.driven(n);
        let d = d.ok_or_else(|| Error::needs("track", "that run's track is not open"))?;
        let track = d.run.track;
        let bytes = d.file(state.doc.skin(Whose::Own(n)), state.today)?;
        let ghost = Ghost::decode(&bytes);
        let ghost = ghost.map_err(|e| Error::new(Kind::Internal, e.to_string()))?;
        let file = GhostFile::new(track, &bytes, &ghost);
        let hide = s.too_many(track);
        s.edit_as(by, &format!("Keep g{n}"), |cx| {
            cx.set(Part::Run(n), None);
            cx.set(Part::File(n), Some(Value::Ghost(file.into())));
            if let Some(name) = name {
                cx.set(Part::Name(n), Some(Value::Text(name)));
            }
            for other in hide {
                cx.set(Part::Shown(other), Some(Value::Flag(false)));
            }
            Ok(())
        })?;
        s.has_drive(n);
        let stage = &mut s.state_mut().stage;
        if stage.timeline == Some(GhostKey::Number(n)) {
            stage.timeline = None;
        }
        s.turned();
        Ok(KeptRun {
            ghost: GhostKey::Number(n).to_string(),
        })
    }
}

impl RunsDiscard {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let (n, run) = run_of(&s.state().doc, self.run)?;
        let of = GhostKey::Number(run.of);
        s.edit_as(by, &format!("Discard g{n}"), |cx| {
            cx.remove(n);
            Ok(())
        })?;
        s.follow_instead(GhostKey::Number(n), of);
        Ok(Done {})
    }
}

impl Session {
    /// A run has gone: whoever looked at it looks at what it was made of.
    fn follow_instead(&mut self, gone: GhostKey, of: GhostKey) {
        let stage = &mut self.state_mut().stage;
        if stage.followed == gone {
            stage.followed = of;
        }
        self.turned();
    }
}

impl View for TimelineOpen {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let key = resolve(&cx.sight, self.ghost)?;
        cx.stage.timeline = Some(key);
        cx.stage.transport.playing = false;
        crate::commands::GhostsFollow::of(self.ghost).run(cx)
    }
}

impl TimelineClose {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let open = s.state_mut().stage.timeline.take();
        if let Some(GhostKey::Number(n)) = open
            && let Some(run) = s.state().doc.run(n)
            && run.changed_from().is_none()
        {
            let of = GhostKey::Number(run.of);
            // Nothing was done with it: it leaves no trace, if nothing has come since.
            if !s.undo_making_of(by, n) {
                s.edit_as(by, &format!("Discard g{n}"), |cx| {
                    cx.remove(n);
                    Ok(())
                })?;
            }
            s.follow_instead(GhostKey::Number(n), of);
        }
        s.turned();
        Ok(Done {})
    }
}

// --- the query ----------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct RunIs {
    pub run: String,
    pub name: String,
    /// The ghost it was copied from; `null` if that is gone.
    pub of: Option<String>,
    /// Its steps with buttons.
    pub first_step: i64,
    pub last_step: i64,
    /// The first step with other buttons than the original's, and the first at which the car is not the same. `null`: none.
    pub changed_from_step: Option<i64>,
    pub differs_from_step: Option<i64>,
    /// `driving`, `finished`, `no_more_buttons`, `too_many_pieces`, `back_to_start`; `waiting` while its track is not there.
    pub state: &'static str,
    /// The last step that is driven.
    pub driven_to_step: Option<i64>,
    pub finish_time_raw: Option<i32>,
    /// How much later than the original it finishes; below 0 is earlier.
    pub finish_gap_raw: Option<i32>,
    pub splits: Vec<RunSplit>,
    /// Where the original's time was taken and this one's is not.
    pub missed: Vec<PointIs>,
}

#[derive(Serialize)]
pub struct RunSplit {
    #[serde(flatten)]
    pub split: SplitIs,
    /// Against the original.
    pub gap_raw: Option<i32>,
}

impl RunsGet {
    pub(crate) fn get(self, s: &Session) -> Result<RunIs, Error> {
        let s = s.state();
        let (n, run) = run_of(&s.doc, self.run)?;
        let key = GhostKey::Number(n);
        let d = s.driven(n);
        let ending = d.map(Driven::ending);
        let finish = match ending {
            Some(Ending::Finished { time_raw }) => Some(time_raw),
            _ => None,
        };
        let gap = |s: &Split, theirs: Option<u32>| Some(split_difference(s.time_raw, theirs?).raw);
        let splits: Vec<RunSplit> = d
            .into_iter()
            .flat_map(Driven::splits)
            .map(|(s, theirs)| RunSplit {
                split: s.into(),
                gap_raw: gap(s, theirs),
            })
            .collect();
        let missed = d.map(Driven::missed).unwrap_or_default();
        Ok(RunIs {
            run: key.to_string(),
            name: s.doc.name(key).unwrap_or_default().to_owned(),
            of: s
                .doc
                .has(run.of)
                .then(|| GhostKey::Number(run.of).to_string()),
            first_step: -COUNTDOWN,
            last_step: step_of(run.buttons.len()) - 1,
            changed_from_step: run.changed_from(),
            differs_from_step: d.and_then(Driven::parted),
            state: ending.map_or("waiting", Ending::name),
            driven_to_step: d.map(Driven::last_step),
            finish_time_raw: finish,
            finish_gap_raw: finish.and(splits.last()).and_then(|s| s.gap_raw),
            splits,
            missed: missed.iter().map(|s| s.point.into()).collect(),
        })
    }
}
