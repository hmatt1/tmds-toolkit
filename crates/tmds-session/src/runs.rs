//! Runs (R5, `docs/studio/editor.md`): ghosts whose buttons can change. The document keeps a run's buttons ([`Run`]); what they come to is
//! driven again whenever they are others than before ([`Driven`]), from the first step that is not the same. So an edit, undo and a call from
//! outside take the same way, and the result depends on nothing but the buttons.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::{
    Ghost, GhostRecord, RECORDS_PER_SECOND, Split, speed_between, split_difference,
};
use tmds_core::tracks::{Track, TrackSource, fx};
use tmds_sim::ghost::{About, BY_HAND, games_part, write_ghost_driven};
use tmds_sim::{Buttons, Drive, MAX_UPDATES, PutBack, RunStart, SAVE_EVERY, Stop, World};

use crate::commands::{
    Around, Done, Edit, PointIs, RunsAdd, RunsDeleteSteps, RunsDiscard, RunsGet, RunsHoldLast,
    RunsInsertSteps, RunsKeep, RunsMovePresses, RunsSetPresses, RunsTry, SplitIs, TimelineClose,
    TimelineOpen, View, ViewCx, read_ghost, resolve,
};
use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{COUNTDOWN, file_of, kmh_of, points};
use crate::error::{Error, Kind};
use crate::history::By;
use crate::names::{GhostKey, GhostRef, seconds};
use crate::own::{GhostFile, MAX_NAME, SKINS, clean_name};
use crate::race::{Driver, Ground, Origin, Recording};
use crate::score::{self, Score};
use crate::session::{Session, State};

/// Steps that are driven at once after a change: more than three minutes, which is longer than any medal's drive. More go on in the next turns, as
/// many in each.
const PORTION: usize = 200 * SAVE_EVERY;
/// How long the last buttons are held at most until the car is at the finish: ten seconds.
const HOLD_ON: usize = 598;
/// Steps that one `runs.try` drives, if it does not say how many, and at most. The window stands still for so long: about a hundredth of a second,
/// so that a program that calls again at once leaves the person a picture that still moves, and less than a tenth.
const TRIED: usize = 10_000;
const TRIED_AT_MOST: usize = 100_000;
/// Buttons that are copied, changed or compared in the time of one step: measured, it is twice as many.
const BUTTONS_A_STEP: usize = 1500;
/// What the changes of one variant touch at most: every button of the longest run, and all of them pressed.
const TOUCHED: usize = MAX_UPDATES * (BUTTONS.len() + 1);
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

/// How many steps at its beginning hold the Y with which a drive has begun.
fn begins(held: &[Buttons]) -> usize {
    held.iter().take_while(|b| b.has(Buttons::RESTART)).count()
}

/// The buttons of a drive as a run has them. Y that is pressed later did nothing there, because the car had finished; in a run that comes to the
/// finish later it would begin the race again.
fn for_a_run(held: &[Buttons]) -> Vec<Buttons> {
    let mut out = held.to_vec();
    for b in &mut out[begins(held)..] {
        *b = b.without(Buttons::RESTART);
    }
    out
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
        let (own, original) = (&self.buttons, self.original_buttons());
        let begins = begins(original);
        let taken = original.iter().enumerate().map(|(i, b)| match i < begins {
            true => *b,
            false => b.without(Buttons::RESTART),
        });
        let first = own.iter().zip(taken).position(|(a, b)| *a != b);
        let shorter = own.len().min(original.len());
        let first = first.or_else(|| (own.len() != original.len()).then_some(shorter));
        first.map(step_of)
    }

    /// Whether the original has a Y behind its beginning, which the run does not have.
    pub fn leaves_out_restarts(&self) -> bool {
        let original = self.original_buttons();
        let later = &original[begins(original)..];
        later.iter().any(|b| b.has(Buttons::RESTART))
    }

    /// About what it takes in memory while it is driven, with what it was made of.
    pub(crate) fn memory(&self) -> usize {
        const EACH: usize = 2 * size_of::<Buttons>()
            + 2 * (size_of::<GhostRecord>() + size_of::<f64>())
            + size_of::<tmds_sim::State>() / SAVE_EVERY;
        self.buttons.len() * EACH + self.original.memory()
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
        self.apply_to(&mut out);
        out
    }

    /// The first update that it changes, and how many buttons it touches, one press after the other.
    fn reach(&self) -> (usize, usize) {
        match self {
            Self::Set {
                from, to, presses, ..
            } => {
                let held = presses.iter().map(|(_, first, end)| end - first);
                (*from, to - from + held.sum::<usize>())
            }
            Self::Move { from, to, by, .. } => {
                (from.saturating_add_signed(*by).min(*from), 2 * (to - from))
            }
            Self::Insert { at, steps } => (*at, *steps),
            Self::Delete { from, to } => (*from, to - from),
        }
    }

    fn apply_to(&self, out: &mut Vec<Buttons>) {
        // The Y that a run may have begun with stays where it is: later it would be another beginning.
        let begins = begins(out);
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
                let to = (*to).min(out.len());
                let taken = out.get(*from..to).unwrap_or_default().to_vec();
                for b in out.iter_mut().take(to).skip(*from) {
                    *b = b.without(*buttons);
                }
                let first = from.saturating_add_signed(*by);
                out.resize(out.len().max(first + taken.len()), Buttons::NONE);
                for (b, was) in out[first..].iter_mut().zip(&taken) {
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
#[derive(Clone)]
pub struct Driven {
    run: Arc<Run>,
    drive: Drive,
    track: Option<Arc<Track>>,
    original: Arc<Driver>,
    result: Option<Arc<Driver>>,
    parted: Option<i64>,
    back_to_start: bool,
    /// See [`Driven::to_the_finish`].
    to_the_finish: OnceLock<Option<usize>>,
}

/// Where a car is before a step, how fast it is, and which way it goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CarAt {
    pub step: i64,
    /// 1 m is 1 u of the game. The second number is up.
    #[serde(rename = "position_m")]
    pub position: [f64; 3],
    /// What the game's speedometer shows, which has whole numbers only.
    pub kmh: i32,
    /// 0 up to the start, where the car only settles on its wheels.
    #[serde(rename = "velocity_m_per_s")]
    pub velocity: [f64; 3],
    /// The way it goes, of length 1; not always the way it looks. `null` while it stands.
    pub direction: Option<[f64; 3]>,
}

impl CarAt {
    /// `from`: where it was one step before.
    fn new(step: i64, from: [i32; 3], to: [i32; 3]) -> Self {
        let way = [0, 1, 2].map(|k| fx::to_f64(to[k]) - fx::to_f64(from[k]));
        let long = way.iter().map(|v| v * v).sum::<f64>().sqrt();
        // Before the start it only settles on its wheels.
        let moves = step > 0 && long > 0.0;
        Self {
            step,
            position: to.map(fx::to_f64),
            kmh: if moves {
                kmh_of(speed_between(from, to))
            } else {
                0
            },
            velocity: way.map(|v| if moves { v * RECORDS_PER_SECOND } else { 0.0 }),
            direction: moves.then(|| way.map(|v| v / long)),
        }
    }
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
            to_the_finish: OnceLock::new(),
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
        self.drive_on();
        self.read();
    }

    /// Drives one more portion. What comes of it is read when all is driven: reading takes as long as the whole drive is.
    fn go(&mut self) {
        self.drive_on();
        if self.is_done() {
            self.read();
        }
    }

    fn drive_on(&mut self) {
        self.drive.advance(PORTION);
        if let Some(second) = self.drive.attempts().get(1).map(|a| a.first) {
            // The update that goes back is not part of the run.
            let _ = self.drive.change_from(second, &[]);
            self.drive.advance(usize::MAX);
            self.back_to_start = true;
        }
    }

    fn read(&mut self) {
        self.to_the_finish = OnceLock::new();
        let plain = games_part(&self.drive).ok();
        let result = plain.and_then(|file| read(&file, self.track.as_deref()).ok());
        let retries = Some(self.drive.state().race.respawn_count);
        let result = result.map(|mut d| {
            d.retries = retries;
            d
        });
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

    /// Whether its drive, and so a file of it, has all of its buttons, or at least all that were left to press before the race was over.
    pub(crate) fn is_whole(&self) -> bool {
        let p = self.drive.progress();
        p.driven == self.run.buttons.len() || p.stop == Some(Stop::RaceOver)
    }

    pub fn run(&self) -> &Arc<Run> {
        &self.run
    }

    /// The buttons of its last step, if they are to stay held: without those that act when they are pressed.
    fn last_held(&self) -> Buttons {
        let last = self.run.buttons.last().copied();
        last.unwrap_or_default()
            .without(ON_PRESS | Buttons::RESTART)
    }

    /// How many steps more the buttons of the last one have to stay held for the car to finish. `None` if it does not within ten seconds, or if the
    /// run does not end for want of buttons.
    pub fn to_the_finish(&self) -> Option<usize> {
        *self.to_the_finish.get_or_init(|| {
            if !matches!(self.ending(), Ending::NoMoreButtons { .. }) {
                return None;
            }
            let (world, held) = (self.drive.world(), self.last_held());
            let mut state = *self.drive.state();
            let most = HOLD_ON.min(MAX_UPDATES - self.run.buttons.len());
            for n in 1..=most {
                match tmds_sim::step(world, &mut state, held, &mut ()) {
                    Ok(e) if e.finish.is_some() => return Some(n),
                    Ok(_) => {}
                    Err(_) => return None,
                }
            }
            None
        })
    }

    /// All its buttons, as far as they are driven.
    pub(crate) fn drive(&self) -> &Drive {
        &self.drive
    }

    /// The car before a step, if that is driven.
    pub fn car_at(&self, step: i64) -> Option<CarAt> {
        let updates = usize::try_from(step + COUNTDOWN).ok()?;
        let at = |u: usize| Some(self.drive.state_at(u)?.race.shown.position);
        let now = at(updates)?;
        Some(CarAt::new(step, at(updates.saturating_sub(1))?, now))
    }

    /// Drives a variant: these changes, one after the other, up to the update `until`. `report`: the update before which the car is told. And how long
    /// that has taken, in steps.
    fn try_out(
        &self,
        changes: &[Rewrite],
        until: Option<usize>,
        report: Option<usize>,
        along: &Driver,
    ) -> Result<(Tried, usize), Error> {
        let own = &*self.run.buttons;
        let mut want = own.to_vec();
        // Up to there nothing is changed.
        let mut same = own.len();
        let mut touched = 2 * own.len();
        for c in changes {
            let (from, buttons) = c.reach();
            same = same.min(from);
            touched += buttons;
            c.apply_to(&mut want);
        }
        let end = until.map_or(want.len(), |u| u.min(want.len()));
        let known = self.drive.progress().driven;
        let first = first_difference(&want[same..], &own[same..]);
        let first = first.map_or(want.len(), |i| same + i);
        let from = first.min(known).min(end);
        let lost = || Error::new(Kind::Internal, "a step of this run is gone");
        let mut state = self.drive.state_at(from).ok_or_else(lost)?;
        let world = self.drive.world();
        let mut splits = Vec::new();
        // With the update behind it. What the car crosses while it rolls out counts for nothing.
        let mut finish = None;
        for m in self.drive.marks().iter().take_while(|m| m.update < from) {
            splits.extend(points(world, &m.events));
            finish = m.events.finish.map(|time| (time, m.update + 1));
            if finish.is_some() {
                break;
            }
        }
        let mut car = report
            .filter(|u| *u <= from)
            .and_then(|u| self.car_at(step_of(u)));
        let waits = |at: usize| report.is_some_and(|u| u > at);
        let mut how = None;
        let mut at = from;
        while at < end && (finish.is_none() || waits(at)) {
            // On a copy: a step that cannot be finished leaves nothing behind.
            let mut next = state;
            match tmds_sim::step(world, &mut next, want[at], &mut ()) {
                Ok(e) if e.put_back == Some(PutBack::Start) && at > 0 => {
                    how = Some("back_to_start");
                    break;
                }
                Ok(e) => {
                    if finish.is_none() {
                        splits.extend(points(world, &e));
                        finish = e.finish.map(|time| (time, at + 1));
                    }
                }
                Err(Stop::SixthNearPiece { .. }) => {
                    how = Some("too_many_pieces");
                    break;
                }
                Err(_) => break,
            }
            at += 1;
            if report == Some(at) {
                let (was, is) = (state.race.shown.position, next.race.shown.position);
                car = Some(CarAt::new(step_of(at), was, is));
            }
            state = next;
        }
        let passed = (splits.len(), finish.is_some());
        let progress = along.progress_of(passed, state.race.shown.position);
        // Behind the finish X does nothing.
        let retries = score::counted(world, state.race.respawn_count);
        let state = match (finish, how) {
            (Some(_), _) => "finished",
            (None, Some(how)) => how,
            (None, None) if at < want.len() => "until_step",
            (None, None) => "no_more_buttons",
        };
        let tried = Tried {
            state,
            step: step_of(finish.map_or(at, |(_, behind)| behind)),
            finish_time_raw: finish.map(|(time, _)| time),
            finish_time_s: finish.map(|(time, _)| seconds(time)),
            retries,
            progress_m: progress,
            splits: splits.iter().map(SplitIs::from).collect(),
            car,
        };
        // Up to a state that is kept it is less than that many.
        Ok((tried, at - from + SAVE_EVERY + touched / BUTTONS_A_STEP))
    }

    /// Places that the car crosses while it rolls out.
    #[cfg(test)]
    pub(crate) fn marks_behind_the_finish(&self) -> usize {
        let marks = self.drive.marks();
        let finish = marks.iter().position(|m| m.events.finish.is_some());
        let later = finish.map_or(&[][..], |i| &marks[i + 1..]);
        let world = self.drive.world();
        let points = later.iter().map(|m| points(world, &m.events).count());
        points.sum()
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

    /// Its time at the finish, and how much later than the original's that is.
    fn finish(&self) -> (Option<i32>, Option<i32>) {
        let Ending::Finished { time_raw } = self.ending() else {
            return (None, None);
        };
        let last = self.splits().last();
        let gap = last.and_then(|(s, theirs)| Some(split_difference(s.time_raw, theirs?).raw));
        (Some(time_raw), gap)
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

    /// What can be heard of it follows from this: what it is driven on, how it begins, and the buttons that are driven.
    pub(crate) fn to_listen(&self) -> (World, (RunStart, Vec<Buttons>)) {
        let driven = &self.drive.buttons()[..self.drive.progress().driven];
        let world = self.drive.world().clone();
        (world, (self.run.start, driven.to_vec()))
    }

    fn file(&self, skin: Option<u8>, today: Option<u32>) -> Result<Vec<u8>, Error> {
        let about = About {
            skin,
            date_utc: today,
            with_track: crate::drive::takes_layout(self.drive.world()),
            ..About::default()
        };
        // As its original was driven, and changed. Where that does not say, only a change is known.
        let original = self.run.original.block();
        let original = original.and_then(tmds_sim::ghost::Block::not_in_one_go);
        let driven = match self.run.changed_from() {
            Some(_) => Some(original.unwrap_or(0) | BY_HAND),
            None => original,
        };
        write_ghost_driven(&self.drive, &about, driven).map_err(|e| match e {
            tmds_sim::ghost::WriteError::NotStarted => Error::not_now(
                "not_started",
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
        let run = || self.run(number).map(|r| r.track);
        file.or_else(run).or_else(|| Some(self.copy_of(number)?.0))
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
        let driven = self.driven(number).filter(|d| d.is_done());
        driven?.file(skin, self.today).ok()
    }

    /// Changed runs that are not in a file either.
    pub(crate) fn unsaved_runs(&self) -> impl Iterator<Item = u32> + '_ {
        let is_saved = |n: u32| self.doc.run(n).is_some_and(|run| self.is_run_saved(n, run));
        self.changed_runs().filter(move |n| !is_saved(*n))
    }

    /// Whether the person has a file of the run with this number that gives the same drive as `run`.
    pub(crate) fn is_run_saved(&self, number: u32, run: &Run) -> bool {
        let saved = self.saved_runs.get(&number);
        saved.is_some_and(|saved| run.buttons == saved.buttons && run.start == saved.start)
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
            // They were about the ghost that it was kept as, and somebody has undone that. If it is kept again, the host has to store it again.
            self.checks.remove(&n);
            if self.stored.remove(&n).is_some() && !self.saved.contains(&n) {
                self.unsaved.insert(n);
            }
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

    /// The runs that are still being driven.
    pub(crate) fn undriven(&self) -> impl Iterator<Item = u32> + '_ {
        let undriven = self.runs.iter().filter(|(_, d)| !d.is_done());
        undriven.map(|(n, _)| *n)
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
        if self.state().undriven().next().is_none() {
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
            buttons: for_a_run(w.drive().run()).into(),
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
            "a medal is no run: runs.add makes one of a ghost with buttons",
        ));
    };
    match doc.run(n) {
        Some(r) => Ok((n, r)),
        None if doc.has(n) => {
            let text = "this ghost is no run: runs.add makes one of it";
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

/// What the presses of a call do. Together they are no longer than all buttons held all the time: more could only say the same again.
fn set_of(
    (from_step, to_step): (i32, i32),
    buttons: Option<&[RunButton]>,
    all: &[Press],
) -> Result<Rewrite, Error> {
    let (from, to) = stretch(from_step, to_step, MAX_UPDATES)?;
    let buttons = all_of(buttons);
    let refuse = |text: &str| Err(Error::invalid(text).with("field", "presses"));
    let mut presses = Vec::with_capacity(all.len().min((to - from) * BUTTONS.len()));
    let mut room = (to - from) * BUTTONS.len();
    for p in all {
        let (first, end) = stretch(p.from_step, p.to_step, MAX_UPDATES)?;
        if first < from || end > to {
            return refuse("every press has to be between from_step and to_step");
        }
        let button = p.button.button();
        if !buttons.has(button) {
            return refuse("every press has to be of one of the buttons that are changed");
        }
        room = room.checked_sub(end - first).ok_or_else(|| {
            let most = (to - from) * BUTTONS.len();
            Error::too_large("steps of all presses together", most)
        })?;
        presses.push((button, first, end));
    }
    Ok(Rewrite::Set {
        from,
        to,
        buttons,
        presses,
    })
}

/// Puts what comes out of a change into the document.
fn rewrite(cx: &mut EditCx, (n, run): (u32, Arc<Run>), change: &Rewrite) -> Result<RunEnds, Error> {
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
    Ok(RunEnds {
        run: GhostKey::Number(n).to_string(),
        number: n,
        ..RunEnds::default()
    })
}

/// How a run ends now that its buttons are others. The fields are those of `runs.get`.
#[derive(Default, Serialize)]
pub struct RunEnds {
    pub run: String,
    #[serde(skip)]
    number: u32,
    /// `null` while its track is not open.
    pub state: Option<&'static str>,
    pub driven_to_step: Option<i64>,
    pub finish_time_raw: Option<i32>,
    pub finish_time_s: Option<f64>,
    pub finish_gap_raw: Option<i32>,
    pub finish_gap_s: Option<f64>,
    pub retries: Option<u32>,
}

impl RunEnds {
    fn told(self, s: &Session) -> Self {
        let Some(d) = s.state().driven(self.number) else {
            return self;
        };
        let (finish, gap) = d.finish();
        Self {
            state: Some(d.ending().name()),
            driven_to_step: Some(d.last_step()),
            finish_time_raw: finish,
            finish_time_s: finish.map(seconds),
            finish_gap_raw: gap,
            finish_gap_s: gap.map(seconds),
            retries: d.retries(),
            ..self
        }
    }
}

fn found(cx: &EditCx, run: GhostRef) -> Result<(u32, Arc<Run>), Error> {
    run_of(cx.doc(), run).map(|(n, r)| (n, Arc::clone(r)))
}

impl Edit for RunsSetPresses {
    type Out = RunEnds;

    fn after(out: RunEnds, s: &mut Session) -> RunEnds {
        out.told(s)
    }

    fn words(&self) -> String {
        format!("Change the buttons of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<RunEnds, Error> {
        let found = found(cx, self.run)?;
        let steps = (self.from_step, self.to_step);
        let change = set_of(steps, self.buttons.as_deref(), &self.presses)?;
        rewrite(cx, found, &change)
    }
}

impl Edit for RunsMovePresses {
    type Out = RunEnds;

    fn after(out: RunEnds, s: &mut Session) -> RunEnds {
        out.told(s)
    }

    fn words(&self) -> String {
        format!("Move buttons of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<RunEnds, Error> {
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
    type Out = RunEnds;

    fn after(out: RunEnds, s: &mut Session) -> RunEnds {
        out.told(s)
    }

    fn words(&self) -> String {
        format!("Insert time into {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<RunEnds, Error> {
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
    type Out = RunEnds;

    fn after(out: RunEnds, s: &mut Session) -> RunEnds {
        out.told(s)
    }

    fn words(&self) -> String {
        format!("Take time out of {}", self.run.key)
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<RunEnds, Error> {
        let found = found(cx, self.run)?;
        let (from, to) = stretch(self.from_step, self.to_step, found.1.buttons.len())?;
        rewrite(cx, found, &Rewrite::Delete { from, to })
    }
}

#[derive(Serialize)]
pub struct RunNumber {
    pub run: String,
}

/// What a run is called that is made of one with this name: another one for each.
fn name_for(doc: &Document, of: &str, is_run: bool) -> Result<Arc<str>, Error> {
    const EDITED: &str = ", edited";
    // Behind it comes a number of up to four digits.
    let short = |s: &str| {
        s.chars()
            .take(MAX_NAME - EDITED.len() - 5)
            .collect::<String>()
    };
    let number = of.rsplit_once(' ');
    let number = number.filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let without = number.map_or(of, |(name, _)| name);
    // A run that has been kept is a ghost with such a name.
    let base = if is_run || without.ends_with(EDITED) {
        short(without)
    } else {
        format!("{}{EDITED}", short(of).trim_end())
    };
    let taken: BTreeSet<&str> = doc
        .numbers()
        .keys()
        .filter_map(|n| doc.name(GhostKey::Number(*n)))
        .collect();
    let numbered = (2..).map(|n| format!("{base} {n}"));
    let mut all = std::iter::once(base.clone()).chain(numbered);
    let free = all.find(|name| !taken.contains(name.as_str()));
    clean_name(&free.unwrap_or(base))
}

impl RunsAdd {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<RunNumber, Error> {
        let state = s.state();
        if self.open
            && let Some(e) = state.drive.in_the_way_of(by.who)
        {
            return Err(e);
        }
        let key = resolve(&state.sight(), self.of)?;
        let race = state.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no race is open"))?;
        let of_a_run = match key {
            GhostKey::Number(n) => state.doc.run(n),
            GhostKey::Medal(_) => None,
        };
        let run = if let Some(run) = of_a_run {
            // Beside it, and compared with the same ghost.
            (**run).clone()
        } else {
            let of = state.can_take_over(key)?;
            let file = state.doc.file(of).cloned();
            let file = file.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
            let block = file.block();
            let block = block.ok_or_else(|| Error::new(Kind::Internal, "its buttons are gone"))?;
            Run {
                track: file.track,
                balloon: block.balloon,
                start: block.start,
                buttons: for_a_run(&block.buttons).into(),
                of,
                original: Arc::clone(&file),
            }
        };
        let name = match self.name {
            Some(n) => clean_name(&n)?,
            None => name_for(
                &state.doc,
                state.doc.name(key).unwrap_or_default(),
                of_a_run.is_some(),
            )?,
        };
        let worn: BTreeSet<u8> = race.ghosts.iter().map(|e| e.skin).collect();
        let skin = (0..SKINS).find(|s| !worn.contains(s)).unwrap_or(0);
        let offset = race.entry(key).map_or(0, |e| e.offset);
        // The two are to be seen beside each other, if somebody looks.
        let original = Some(run.of).filter(|n| self.open && state.doc.file(*n).is_some());
        let number = s.next_ghost();
        let new = GhostKey::Number(number);
        s.edit_as(by, &format!("Make {new} of {key}"), |cx| {
            cx.set(Part::Name(number), Some(Value::Text(name)));
            cx.set(Part::Run(number), Some(Value::Run(run.into())));
            let whose = Whose::Own(number);
            cx.set(Part::Skin(whose), Some(Value::Number(skin.into())));
            if offset != 0 {
                cx.set(Part::Offset(whose), Some(Value::Number(offset)));
            }
            if let Some(n) = original.filter(|n| !cx.doc().shown(*n)) {
                cx.set(Part::Shown(n), Some(Value::Flag(true)));
            }
            Ok(())
        })?;
        s.took_number(number);
        if self.open {
            s.open_timeline(new);
        }
        Ok(RunNumber {
            run: new.to_string(),
        })
    }
}

#[derive(Serialize)]
pub struct Longer {
    /// How many steps it is longer now.
    pub steps: usize,
}

impl RunsHoldLast {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Longer, Error> {
        let (n, run) = run_of(&s.state().doc, self.run)?;
        let run = Arc::clone(run);
        let d = driven_to_the_end(s, n)?;
        let steps = d.to_the_finish().ok_or_else(|| match d.ending() {
            Ending::NoMoreButtons { .. } => Error::not_now(
                "no_finish",
                "with these buttons the car does not get to the finish within 10 seconds",
            ),
            _ => Error::not_now(
                "other_ending",
                "this run does not end because its buttons do",
            ),
        })?;
        let mut buttons = run.buttons.to_vec();
        buttons.resize(buttons.len() + steps, d.last_held());
        s.edit_as(by, &format!("Hold the last buttons of g{n}"), |cx| {
            cx.set(Part::Run(n), Some(run.with(buttons)));
            Ok(())
        })?;
        Ok(Longer { steps })
    }
}

/// What a run comes to, once nothing of it is left to drive.
fn driven_to_the_end(s: &mut Session, number: u32) -> Result<&Driven, Error> {
    while s.state().driven(number).is_some_and(|d| !d.is_done()) {
        s.drive_runs();
    }
    let d = s.state().driven(number);
    d.ok_or_else(|| Error::needs("track", "that run's track is not open"))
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
        driven_to_the_end(s, n)?;
        let state = s.state();
        let d = state.driven(n);
        let d = d.ok_or_else(|| Error::needs("track", "that run's track is not open"))?;
        let track = d.run.track;
        let bytes = d.file(state.doc.skin(Whose::Own(n)), state.today)?;
        let ghost = Ghost::decode(&bytes);
        let ghost = ghost.map_err(|e| Error::new(Kind::Internal, e.to_string()))?;
        let file = GhostFile::new(track, &bytes, &ghost);
        let original = Arc::clone(&d.run.original.bytes);
        let original = d.run.changed_from().is_none().then_some(original);
        let hide = s.too_many(track);
        let is_saved = d.is_whole() && !state.unsaved_runs().any(|other| other == n);
        let is_saved = is_saved && state.saved_runs.contains_key(&n);
        s.is_driven_by(n, by.who);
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
        // It may have been a ghost before, with other buttons: what the person has as a file is that one.
        s.state_mut().saved.remove(&n);
        match original {
            Some(original) => s.state_mut().same_drive.insert(n, original),
            None => s.state_mut().same_drive.remove(&n),
        };
        s.has_drive(n);
        if is_saved {
            s.mark_saved(n);
        }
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
            // Undone edits are there for as long as they can be done again, and that needs the run.
            && !s.history().has_undone(n)
        {
            let of = GhostKey::Number(run.of);
            // Nothing was done with it: it leaves no trace, if nothing has come since.
            if !s.take_back_making(by, n) {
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
    pub finish_time_s: Option<f64>,
    /// How much later than the original it finishes; below 0 is earlier.
    pub finish_gap_raw: Option<i32>,
    pub finish_gap_s: Option<f64>,
    /// How often X put the car back to a checkpoint, up to there. `null` but on a platform track, where that counts and not the time.
    pub retries: Option<u32>,
    pub splits: Vec<RunSplit>,
    /// Where the original's time was taken and this one's is not.
    pub missed: Vec<PointIs>,
    /// The car before the step that was asked for; `null` without one, and where nothing is driven.
    pub car: Option<CarAt>,
}

#[derive(Serialize)]
pub struct RunSplit {
    #[serde(flatten)]
    pub split: SplitIs,
    /// Against the original.
    pub gap_raw: Option<i32>,
    pub gap_s: Option<f64>,
}

impl RunsGet {
    pub(crate) fn get(self, s: &Session) -> Result<RunIs, Error> {
        let s = s.state();
        let (n, run) = run_of(&s.doc, self.run)?;
        let key = GhostKey::Number(n);
        let d = s.driven(n);
        let ending = d.map(Driven::ending);
        let (finish, finish_gap) = d.map_or((None, None), Driven::finish);
        let gap = |s: &Split, theirs: Option<u32>| Some(split_difference(s.time_raw, theirs?).raw);
        let splits: Vec<RunSplit> = d
            .into_iter()
            .flat_map(Driven::splits)
            .map(|(s, theirs)| RunSplit {
                split: s.into(),
                gap_raw: gap(s, theirs),
                gap_s: gap(s, theirs).map(seconds),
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
            finish_time_s: finish.map(seconds),
            finish_gap_raw: finish_gap,
            finish_gap_s: finish_gap.map(seconds),
            retries: d.and_then(Driven::retries),
            splits,
            missed: missed.iter().map(|s| s.point.into()).collect(),
            car: self.at_step.and_then(|step| d?.car_at(step.into())),
        })
    }
}

// --- variants -----------------------------------------------------------------------------------------------

/// A run with a few changes, as `runs.set_presses` makes them, one after the other.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub changes: Vec<VariantChange>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantChange {
    pub from_step: i32,
    pub to_step: i32,
    pub presses: Vec<Press>,
    #[serde(default)]
    pub buttons: Option<Vec<RunButton>>,
}

/// What a variant comes to.
#[derive(Serialize)]
pub struct Tried {
    /// `finished`, `until_step`, `no_more_buttons`, `too_many_pieces` or `back_to_start`.
    pub state: &'static str,
    /// The step before which that was so. Behind the finish nothing counts any more, and nothing is driven but what is needed for `at`.
    pub step: i64,
    pub finish_time_raw: Option<i32>,
    pub finish_time_s: Option<f64>,
    /// How often X put the car back to a checkpoint, up to `step`. `null` but on a platform track, where that counts and not the time.
    pub retries: Option<u32>,
    /// How far the car has got at `step`, along the way of the ghost that it is measured by. That is searched behind the last place where a time was
    /// taken and before the next one, so a shortcut past a checkpoint gains nothing.
    pub progress_m: f64,
    pub splits: Vec<SplitIs>,
    /// The car before `at_step`; `null` if it never gets that far.
    pub car: Option<CarAt>,
}

#[derive(Serialize)]
pub struct AllTried {
    /// How many of the variants have been driven, from the first on. The others are for the next call.
    pub tried: usize,
    /// Which of the results is the best one, counted from 0; of several that are as good the first. `null` if there is none.
    pub best: Option<usize>,
    pub results: Vec<Tried>,
}

impl Tried {
    /// The better one is less: whoever finishes before whoever does not, by the finish as everywhere ([`Score::rank`]), or else by how far it has got.
    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        let finish = |t: &Self| Some(Score::of(t.finish_time_raw?, t.retries).rank());
        match (finish(self), finish(other)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => other.progress_m.total_cmp(&self.progress_m),
        }
    }
}

impl RunsTry {
    pub(crate) fn get(self, s: &Session) -> Result<AllTried, Error> {
        // Nobody's picture stands still where nobody looks.
        let (usual, most_at_once) = match s.has_window() {
            true => (TRIED, 2 * TRIED),
            false => (TRIED_AT_MOST, TRIED_AT_MOST),
        };
        let s = s.state();
        let (n, _) = run_of(&s.doc, self.run)?;
        let d = s.driven(n).filter(|d| d.is_done());
        let d = d.ok_or_else(|| Error::new(Kind::NotReady, "this run is still being driven"))?;
        let update = |what: &str, step: Option<i32>| {
            let at = step.map(|step| {
                let update = usize::try_from(i64::from(step) + COUNTDOWN).ok();
                let update = update.filter(|u| *u <= MAX_UPDATES);
                let (least, most) = (-COUNTDOWN as f64, step_of(MAX_UPDATES) as f64);
                update.ok_or_else(|| Error::out_of_range(what, least, most))
            });
            at.transpose()
        };
        let most = match self.most_steps {
            None => usual,
            Some(n) => {
                let n = usize::try_from(n).ok();
                let n = n.filter(|n| (1..=TRIED_AT_MOST).contains(n));
                let n =
                    n.ok_or_else(|| Error::out_of_range("most_steps", 1.0, TRIED_AT_MOST as f64))?;
                // However much somebody asks for, a person's picture does not stand still for that long.
                n.min(most_at_once)
            }
        };
        let until = update("until_step", self.until_step)?;
        let report = update("at_step", self.at_step)?;
        let along = match self.along {
            Some(g) => read_ghost(s, resolve(&s.sight(), g)?)?,
            None => &**d.original(),
        };
        let (mut results, mut driven) = (Vec::new(), 0);
        for v in &self.variants {
            if driven >= most {
                break;
            }
            let set = |c: &VariantChange| {
                set_of((c.from_step, c.to_step), c.buttons.as_deref(), &c.presses)
            };
            let changes: Result<Vec<Rewrite>, Error> = v.changes.iter().map(set).collect();
            let touched = |all: &Vec<Rewrite>| all.iter().map(|c| c.reach().1).sum::<usize>();
            let changes = changes.and_then(|all| {
                let fits = touched(&all) <= TOUCHED;
                let e =
                    || Error::too_large("steps of all changes and presses of a variant", TOUCHED);
                fits.then_some(all).ok_or_else(e)
            });
            let changes = changes.map_err(|e| e.with("variant", results.len()))?;
            let (tried, steps) = d.try_out(&changes, until, report, along)?;
            results.push(tried);
            driven += steps;
        }
        let all = results.iter().enumerate();
        let best = all.min_by(|(_, a), (_, b)| a.compare(b)).map(|(i, _)| i);
        Ok(AllTried {
            tried: results.len(),
            best,
            results,
        })
    }
}
