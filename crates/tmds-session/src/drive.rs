//! Driving (R3): who is at the wheel, and the commands for it. The car, the time and the buttons' rules are `tmds_sim::Driver`'s
//! (`docs/studio/driving.md`); here is when it runs, what it means for the race on the screen, and how a drive becomes a ghost.
//!
//! While somebody drives, the race's clock follows the car: every ghost is shown at the same step.

use std::collections::VecDeque;
use std::time::Duration;

use serde::Serialize;
use tmds_core::cars::{CarParts, CarPose, CarRig, PoseSource};
use tmds_core::ghosts::{Medal, REFRESH_RATE, Split, SplitPoint, roll_wheels, speed_between};
use tmds_core::tracks::{HudTime, TriggerKind, fx};
use tmds_sim::ghost::{About, Block, Difference, Extra, Misfit, What, WriteError};
use tmds_sim::{Buttons, Driver as Sim, Events, PutBack, Status, Stop, World};

use crate::build::{PlaceAt, Tested};
use crate::cameras::{CarCamera, Following, Met, Rig, Rigs, Seen};
use crate::commands::{
    DRIVEN, Done, DriveBack, DriveBringBack, DriveFromHere, DriveGet, DriveHold, DriveKeepLast,
    DrivePause, DriveRestart, DriveResume, DriveSetKeys, DriveStart, DriveStep, DriveStop,
    DriveTakeOver, LastSplitIs, PointIs, gaps, resolve, step_of, still_read, within,
};
use crate::error::{Error, Kind};
use crate::heard::{Doing, Moment as HeardMoment, seen, start_of};
use crate::history::{By, Caller};
use crate::jobs::JobId;
use crate::looks::Looks;
use crate::names::{Change, GhostKey, seconds};
use crate::over;
use crate::own::{SKINS, clean_name};
use crate::race::Race;
use crate::session::{Session, State};
use crate::studio::{Picture, Report};

/// Steps before the race clock starts.
pub const COUNTDOWN: i64 = tmds_sim::driver::COUNTDOWN as i64;
/// The speedometer's u/s to km/h, as in tmds-core.
const KMH: i32 = 14746;
const UPDATES_PER_SECOND: f64 =
    tmds_sim::driver::UPDATES as f64 / tmds_sim::driver::IN_SECONDS as f64;
/// After a gap this long nobody has looked: a tab that was hidden, a computer that slept.
const AWAY: f64 = 1.0;
/// Of the countdown, the steps that a short one has at once: all but its last second. The first one after them says 1, and beeps.
const AT_ONCE: usize = 120;
/// Room for two minutes, so that nothing has to grow in an ordinary drive.
const ROOM: usize = 2 * 60 * 60;
/// Things that happened that are told at once.
const MOST_EVENTS: usize = 200;

/// Buttons that go on after a pause when they are pressed.
const PEDALS_AND_WHEEL: Buttons =
    Buttons(Buttons::ACCELERATE.0 | Buttons::BRAKE.0 | Buttons::LEFT.0 | Buttons::RIGHT.0);

/// Whether somebody drives.
#[derive(Default)]
pub enum Driving {
    #[default]
    No,
    /// The track's collision map is being made, or a ghost is driven up to where somebody takes over.
    Preparing(Preparing),
    At(Box<Wheel>),
}

#[derive(Clone, Copy, Debug)]
pub struct Preparing {
    pub job: JobId,
    pub who: Caller,
    pub skin: u8,
    pub against: Option<GhostKey>,
    /// Whoever has asked for the wheel has said against whom.
    pub(crate) is_fixed: bool,
    /// It begins with the last second of the countdown.
    pub(crate) is_short: bool,
    /// The ghost that is taken over, and the update from which on.
    pub(crate) over: Option<(u32, usize)>,
    /// Somebody works on it already.
    pub(crate) begun: bool,
    /// Turns since it was asked for.
    pub(crate) turns: u8,
    /// It is a test drive on the track in the builder.
    pub(crate) tests: Option<Tested>,
    /// It begins there, and counts nothing.
    pub(crate) from: Option<tmds_sim::Place>,
    /// So many updates are driven before, with the accelerator held. It counts nothing either.
    pub(crate) run_up: Option<usize>,
}

impl Preparing {
    /// As [`Wheel::is_test`].
    pub(crate) fn is_test(&self) -> bool {
        self.tests.is_some() || self.from.is_some() || self.run_up.is_some()
    }
}

impl Driving {
    /// Whether somebody drives, or is about to, only to try a track: see [`Wheel::is_test`].
    pub fn is_test(&self) -> bool {
        match self {
            Self::No => false,
            Self::Preparing(p) => p.is_test(),
            Self::At(w) => w.is_test(),
        }
    }

    pub fn wheel(&self) -> Option<&Wheel> {
        match self {
            Self::At(w) => Some(w),
            _ => None,
        }
    }

    pub fn is_on(&self) -> bool {
        !matches!(self, Self::No)
    }

    pub fn who(&self) -> Option<Caller> {
        match self {
            Self::No => None,
            Self::Preparing(p) => Some(p.who),
            Self::At(w) => Some(w.who),
        }
    }

    /// The skin of the car that is driven, or will be.
    pub fn skin(&self) -> Option<u8> {
        match self {
            Self::No => None,
            Self::Preparing(p) => Some(p.skin),
            Self::At(w) => Some(w.skin),
        }
    }

    /// For whoever has asked for the wheel and is not at it yet.
    pub(crate) fn not_there_yet(&self, who: Caller) -> Option<Error> {
        let Self::Preparing(p) = self else {
            return None;
        };
        let e = Error::new(Kind::NotReady, "the car is not ready yet");
        (p.who == who).then(|| e.with("job", p.job.to_string()))
    }

    /// For what cannot be done meanwhile.
    pub(crate) fn in_the_way_of(&self, who: Caller) -> Option<Error> {
        Some(if self.who()? == who {
            Error::not_now("you_drive", "stop driving first")
        } else {
            let e = Error::new(Kind::Busy, "somebody is driving");
            e.with("why", "driving")
        })
    }
}

/// How far somebody has listened to a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hearing {
    begun: u32,
    count: u64,
}

/// What cannot be worked out from the car alone, for each update: going back has to give the same picture.
#[derive(Clone, Copy)]
struct Past {
    rigs: Rigs,
    /// What the wheels stand on now is what the next step is about: a loop, and a boost pad that does not push yet.
    on_loop: bool,
    on_boost: bool,
    /// Driven so far, in u, for wheels that roll.
    distance: f64,
    at: [i32; 3],
    kmh: i32,
    /// For the trail behind the car: its way up and ahead, and whether it was put here, so that no way leads here from the place before.
    up: [i32; 3],
    ahead: [i32; 3],
    is_put: bool,
}

/// Where the car was after an update, raw.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub at: [i32; 3],
    pub up: [i32; 3],
    pub ahead: [i32; 3],
    /// It did not drive here from the place before.
    pub is_put: bool,
}

/// Somebody at the wheel.
#[derive(Clone)]
pub struct Wheel {
    pub who: Caller,
    pub skin: u8,
    /// The ghost whose times are compared.
    pub against: Option<GhostKey>,
    sim: Sim,
    pub(crate) following: Following,
    /// Before the first update, and after each one.
    past: Vec<Past>,
    /// The job that has brought it here: every drive has its own.
    job: JobId,
    /// Updates that have been driven, whatever was taken back of them.
    updates: u64,
    /// The race has begun: before that it waits until the picture is there. Only for a person; a program begins when it says so.
    began: bool,
    /// It is to wait once it has begun: somebody has paused it already.
    waits: bool,
    /// It is to begin with the last second of the countdown.
    is_short: bool,
    /// The next step comes at once: before it, the picture is still in the second that was left out.
    is_due: bool,
    /// This attempt is a try that has been counted ([`crate::tries`]).
    pub(crate) is_counted: bool,
    /// Tries that have begun and that the session has not counted yet.
    pub(crate) new_tries: u32,
    /// How far the try before this one has got.
    pub(crate) last_got: Option<crate::tries::Got>,
    /// What it has come to so far is a ghost already.
    pub is_kept: bool,
    /// It is a test drive on the track in the builder.
    pub(crate) tests: Option<Tested>,
    /// Its finish has been noted there.
    pub(crate) is_noted: bool,
    /// Its finish is on its way to the host ([`Session::hand_over`]).
    pub(crate) is_handed: bool,
    /// Why this attempt is not driven in one go, as [`tmds_sim::ghost::Block::not_in_one_go`] has it.
    pub(crate) not_in_one_go: u32,
    /// It stays against that one, also after a restart.
    pub(crate) is_fixed: bool,
    /// See [`State::verdict`].
    pub(crate) best_before: Option<crate::rival::Before>,
    /// The run it was taken over from: kept, it becomes that one.
    pub run: Option<u32>,
    /// How many updates of the ghost that was taken over are still in it.
    of_the_ghost: usize,
    /// After so many updates somebody has got the wheel, and there a restart leads back to.
    run_up: Option<usize>,
    /// Pictures between the last two updates are asked for; see [`Wheel::to_go`].
    pub(crate) smooth: bool,
    /// How much of the next update's time has gone by, from 0 to 1.
    owed: f64,
    /// How the car was one update before, if nothing has come between.
    was: Option<CarPose>,
    /// The buttons that the person holds, as far as the drive knows.
    held: Buttons,
    /// The person has pressed something: whoever reads the keys knows them.
    pub touched: bool,
    /// It has just gone on: the time until then is nobody's.
    just_resumed: bool,
    noise: Noise,
    /// Its lamps and smoke after each update.
    looks: Looks,
    /// The physics lab looks at an earlier moment. The drive itself waits at its end and does not change.
    look: Option<Box<Look>>,
    /// Updates' time since the end of the race, as long as it fades.
    ended: f64,
    /// Updates that came too late, in the last second and in the one before.
    late: [u32; 2],
    since: f64,
}

/// An earlier moment of a drive, for looking only: everything that the picture shows of it.
#[derive(Clone)]
struct Look {
    step: i64,
    /// How many updates before the end that is.
    back: usize,
    state: tmds_sim::State,
    looks: Looks,
}

/// Updates that whoever listens may be behind.
const HEARD: usize = 16;

/// What can be heard of the car that is driven.
#[derive(Clone)]
struct Noise {
    doing: Doing,
    /// The last updates, the newest at the end.
    last: VecDeque<HeardMoment>,
    /// All updates so far.
    count: u64,
    /// Grows with every jump and pause: what is heard after it does not go on from what was heard before.
    begun: u32,
}

impl Noise {
    fn new(sim: &Sim) -> Self {
        Self {
            doing: doing(sim),
            last: VecDeque::with_capacity(HEARD),
            count: 0,
            begun: 0,
        }
    }
}

/// The updates before step 0: those of the countdown, if there is one.
fn before(drive: &tmds_sim::Drive) -> i64 {
    drive.world().countdown() as i64
}

fn doing(sim: &Sim) -> Doing {
    if sim.step() <= -before(sim.drive()) {
        Doing::default()
    } else {
        Doing::from_here(sim.state())
    }
}

impl Wheel {
    pub(crate) fn new(p: &Preparing, sim: Sim, following: Following) -> Self {
        let mut past = Vec::with_capacity(ROOM);
        past.push(first(sim.drive(), &following));
        let mut w = Self::with(p, sim, following, past);
        // A program's has begun already, and waits.
        if w.began && std::mem::take(&mut w.is_short) {
            w.begin_shortly();
        }
        w
    }

    fn with(p: &Preparing, sim: Sim, following: Following, past: Vec<Past>) -> Self {
        let noise = Noise::new(&sim);
        let updates = past.len() as u64;
        let looks = Looks::new(sim.drive().world().car.car);
        Self {
            who: p.who,
            skin: p.skin,
            against: p.against,
            sim,
            following,
            past,
            job: p.job,
            updates,
            began: p.who != Caller::Person,
            waits: false,
            is_short: p.is_short,
            is_due: false,
            is_counted: false,
            new_tries: 0,
            last_got: None,
            is_kept: false,
            tests: p.tests,
            is_noted: false,
            is_handed: false,
            not_in_one_go: 0,
            is_fixed: p.is_fixed,
            best_before: None,
            run: None,
            of_the_ghost: 0,
            run_up: p.run_up,
            smooth: false,
            owed: 0.0,
            was: None,
            held: Buttons::NONE,
            touched: false,
            just_resumed: false,
            noise,
            looks,
            look: None,
            ended: 0.0,
            late: [0; 2],
            since: 0.0,
        }
    }

    // --- time and buttons -----------------------------------------------------------------------------------

    fn begin(&mut self) {
        self.began = true;
        if !self.waits {
            self.resume();
        }
        if std::mem::take(&mut self.is_short) {
            self.begin_shortly();
        }
    }

    /// All of the countdown but its last second at once, with the pedals that are held now. Nothing in the drive tells it from one for which nobody has
    /// touched anything else meanwhile: it has the same steps, driven in the same way.
    ///
    /// **Steering that is held only counts from then on,** as if somebody had begun to steer at that moment. Whoever restarts after a crash in a bend still
    /// has the key down: two seconds of that would be in the car all at once, and what brakes it in bends would take longer to fade than there is time.
    /// On 27 of 91 tracks that made a difference of 0.01 s or more within three seconds, at worst 0.045 s behind (`docs/studio/hunting.md` 6.2).
    fn begin_shortly(&mut self) {
        // In the middle of a track there is no countdown.
        if self.is_from_here() {
            return;
        }
        let ran = self.sim.status() == Status::Driving;
        // What is held counts as after a pause: no horn that somebody has pressed before.
        self.sim.resume();
        let steers = Buttons(self.sim.held().0 & (Buttons::LEFT | Buttons::RIGHT).0);
        self.sim.release(steers);
        for _ in 0..AT_ONCE {
            let was = self.pose();
            let before = *self.state();
            let Ok(e) = self.sim.update() else { break };
            self.remember(was, &before, &e);
        }
        self.sim.press(steers);
        if !ran {
            self.sim.pause();
        }
        self.noise.doing = doing(&self.sim);
        self.jumped();
        self.is_due = true;
    }

    /// Whether this drive counts: whatever is stored by itself, held, rated or a try. The one place that says so, but for [`Wheel::solves`].
    pub(crate) fn counts(&self) -> bool {
        // Whoever only tries their own track, or a place on one, drives for nothing.
        self.who == Caller::Person && !self.is_test()
    }

    /// Whether it is the person's drive from the start of the puzzle that is in the builder: its finish is stored like any other, where finished drives are stored
    /// by themselves. In all else it is a test drive.
    pub(crate) fn solves(&self) -> bool {
        let is_a_puzzle = self.tests.is_some_and(|t| t.solves);
        self.who == Caller::Person && is_a_puzzle && !self.is_from_here()
    }

    fn resume(&mut self) {
        self.waits = false;
        // It goes on from its end, whatever was looked at.
        self.look = None;
        if self.began {
            self.sim.resume();
            self.jumped();
            self.just_resumed = true;
        }
    }

    /// It is about to stand still, if it goes on: the file says that somebody has paused in the middle of the race.
    fn is_paused_now(&mut self) {
        let is_racing = self.step_now() > 0 && self.finish_raw().is_none();
        if self.is_running() && is_racing {
            self.not_in_one_go |= tmds_sim::ghost::WAS_PAUSED;
        }
    }

    /// Time stood still, or went back.
    fn jumped(&mut self) {
        self.owed = 0.0;
        self.was = None;
        self.noise.begun = self.noise.begun.wrapping_add(1);
        self.noise.last.clear();
    }

    /// Works out what could be heard of the last update, by driving it once more from the state before it.
    fn listen(&mut self, mut before: tmds_sim::State) {
        let drive = self.sim.drive();
        let button = drive.buttons().get(drive.progress().driven.wrapping_sub(1));
        let Some(&button) = button else { return };
        let n = &mut self.noise;
        n.count += 1;
        if let Ok(m) = n.doing.step(drive.world(), &mut before, button) {
            debug_assert!(before.car == self.sim.state().car, "the same update");
            if n.last.len() == HEARD {
                n.last.pop_front();
            }
            n.last.push_back(m);
        }
    }

    /// What can be heard of the car since the update `after`, with where the cameras were, and the number of the last one. `after`: as this gave it the last time. `None` if
    /// something came between, so that it begins anew: then it is only the last update.
    pub(crate) fn heard(
        &self,
        after: Option<Hearing>,
    ) -> (Hearing, bool, impl Iterator<Item = (&HeardMoment, &Rigs)>) {
        let n = &self.noise;
        let now = Hearing {
            begun: n.begun,
            count: n.count,
        };
        let new = after
            .filter(|a| a.begun == now.begun)
            .and_then(|a| usize::try_from(now.count - a.count).ok())
            .filter(|new| *new <= n.last.len());
        // From the very start on nothing is left out.
        let all = n
            .last
            .len()
            .min(usize::try_from(self.step_now() + self.lead()).unwrap_or(0));
        let is_start = self.step_now() + self.lead() <= HEARD as i64 && all == n.last.len();
        let count = new.unwrap_or(if is_start { all } else { all.min(1) });
        // Each update has left a place behind, too.
        let rigs = self.past[self.past.len().saturating_sub(count)..].iter();
        let moments = n.last.iter().skip(n.last.len() - count);
        (now, new.is_some(), moments.zip(rigs.map(|p| &p.rigs)))
    }

    /// After each update.
    fn remember(&mut self, was: CarPose, before: &tmds_sim::State, e: &Events) {
        let drive = self.sim.drive();
        let held = drive.buttons().get(drive.progress().driven.wrapping_sub(1));
        let held = held.copied().unwrap_or_default();
        let now = seen(drive.world(), before, self.sim.state(), e, held);
        self.looks.push(&now);
        self.was = e.put_back.is_none().then_some(was);
        if e.put_back == Some(PutBack::Start) {
            let drive = self.sim.drive();
            let now = drive.attempt().first;
            let before = drive.attempts().iter().rev().nth(1);
            let before = before.map_or(now, |a| a.first);
            self.ends_a_try(before..now);
            // Another attempt, and only that one is in its file.
            self.not_in_one_go = 0;
        }
        if e.started {
            self.begins_a_try();
        }
        let next = next(self.sim.drive(), &self.following, self.here(), e);
        self.past.push(next);
        self.updates += 1;
        // The simulation forgets earlier attempts when there is no more room.
        let kept = self.sim.drive().progress().driven + 1;
        let too_many = self.past.len().saturating_sub(kept);
        self.past.drain(..too_many);
    }

    fn here(&self) -> &Past {
        // There is always the first.
        let last = self.past.len() - 1;
        &self.past[last.saturating_sub(self.looks_back().unwrap_or(0))]
    }

    /// Real time goes by. Whether the car has moved on.
    pub(crate) fn advance(&mut self, mut seconds: f64, seen: Report) -> bool {
        let is_person = self.who == Caller::Person;
        if !self.began {
            if seen.ready_to_drive && seen.picture == Some(Picture::Shown) {
                self.begin();
            }
            return false;
        }
        if is_person && (seen.picture != Some(Picture::Shown) || seconds > AWAY) {
            self.let_go();
            self.is_paused_now();
            self.sim.pause();
        }
        if std::mem::take(&mut self.just_resumed) {
            if !self.is_running() || !std::mem::take(&mut self.is_due) {
                return false;
            }
            // A little more, so that it is surely one.
            seconds = 1.000_1 / UPDATES_PER_SECOND;
        }
        if self.fades() {
            self.ended += seconds.min(0.25) * UPDATES_PER_SECOND;
            return true;
        }
        // In pieces that are shorter than an update, because each update leaves something behind. The simulation adds them up exactly.
        const PIECE: Duration = Duration::from_millis(16);
        let mut left = Duration::try_from_secs_f64(seconds).unwrap_or_default();
        let mut driven = 0;
        while !left.is_zero() && driven < tmds_sim::driver::MOST_PER_TURN {
            let piece = left.min(PIECE);
            left -= piece;
            let before = self.sim.drive().progress().driven;
            let was = self.pose();
            let state = *self.state();
            let turn = self.sim.turn(piece);
            if let Some(e) = turn.events().first() {
                self.remember(was, &state, e);
                self.listen(state);
                driven += 1;
            } else if self.sim.status() != Status::Driving {
                debug_assert_eq!(before, self.sim.drive().progress().driven);
                break;
            }
        }
        let updates = (seconds - left.as_secs_f64()) * UPDATES_PER_SECOND;
        self.owed = (self.owed + updates - driven as f64).clamp(0.0, 1.0);
        self.since += seconds;
        let late = u32::try_from(Sim::updates_in(left)).unwrap_or(u32::MAX);
        if self.is_running() {
            self.late[0] = self.late[0].saturating_add(late);
        }
        if self.since >= 1.0 {
            self.late = [0, self.late[0]];
            self.since = 0.0;
        }
        driven > 0
    }

    /// The person's keys and pad: these went down.
    pub(crate) fn press(&mut self, buttons: Buttons) {
        self.touched = true;
        self.held = self.held | buttons;
        self.sim.press(buttons);
        if buttons.has(PEDALS_AND_WHEEL) {
            let stands = matches!(self.sim.status(), Status::Paused | Status::Refused { .. });
            if !self.began {
                self.waits = false;
            } else if stands {
                self.resume();
            }
        }
    }

    pub(crate) fn release(&mut self, buttons: Buttons) {
        self.held = self.held.without(buttons);
        self.sim.release(buttons);
    }

    /// The keyboard goes elsewhere.
    pub(crate) fn let_go(&mut self) {
        self.held = Buttons::NONE;
        self.sim.release_all();
    }

    /// So long nothing moves while it runs. `None`: nobody can say.
    pub(crate) fn rests(&self) -> Option<Duration> {
        let is_known = self.is_running() && !self.just_resumed && !self.fades() && !self.smooth;
        is_known.then(|| self.sim.until_next())
    }

    /// The buttons that the person holds, as far as the drive knows.
    pub fn held(&self) -> Buttons {
        self.held
    }

    pub(crate) fn pause(&mut self) {
        self.waits |= !self.began;
        self.is_paused_now();
        self.sim.pause();
        self.jumped();
    }

    /// From the countdown. The clock runs on if it was running, else it stands. `is_short`: from its last second. Whoever waits for the race to begin gets
    /// that then.
    fn restart(&mut self, is_short: bool) {
        if let Some(first) = self.run_up {
            // To where they have got the wheel, and it waits for them there as it did then.
            let driven = self.sim.drive().progress().driven;
            self.back(driven.saturating_sub(first));
            self.sim.pause();
            return;
        }
        let ran = !self.began || self.is_running();
        let from = self.sim.drive().attempt().first;
        self.ends_a_try(from..usize::MAX);
        self.is_due = false;
        self.look = None;
        self.ended = 0.0;
        self.sim.restart();
        self.noise.doing = doing(&self.sim);
        let start = first(self.sim.drive(), &self.following);
        self.past.clear();
        self.past.push(start);
        self.looks = Looks::new(self.world().car.car);
        self.late = [0; 2];
        self.is_kept = false;
        self.is_noted = false;
        self.is_handed = false;
        self.not_in_one_go = 0;
        self.of_the_ghost = 0;
        self.jumped();
        if !ran {
            self.sim.pause();
        } else if self.began {
            self.resume();
        }
        if self.began && is_short {
            self.begin_shortly();
        }
    }

    /// Exactly so many updates on, without any time, or back; then it waits. How many it were: the end of the race, or a place where the
    /// simulation cannot go on, may come first.
    pub(crate) fn step(&mut self, steps: i32) -> i32 {
        self.began = true;
        self.look = None;
        self.sim.pause();
        if steps < 0 {
            return -self.back(steps.unsigned_abs() as usize);
        }
        let was_over = self.finish_raw().is_some();
        let mut driven = 0;
        while driven < steps {
            let was = self.pose();
            let before = *self.state();
            let Ok(e) = self.sim.update() else { break };
            self.remember(was, &before, &e);
            driven += 1;
        }
        if driven > 0 && self.step_now() > 0 && !was_over {
            self.not_in_one_go |= tmds_sim::ghost::STEPPED;
        }
        self.noise.doing = doing(&self.sim);
        self.jumped();
        driven
    }

    /// Shows an earlier moment of this attempt, or its end again, and lets the drive wait. Nothing of it changes. Gives the step that is shown.
    pub(crate) fn look_at(&mut self, step: i64) -> Result<i64, Error> {
        let drive = self.sim.drive();
        let (first, driven) = (drive.attempt().first, drive.progress().driven);
        let end = self.step_now();
        let lead = self.lead();
        if !self.began || end <= -lead {
            return Err(Error::not_now("not_started", "nothing has been driven yet"));
        }
        let step = step.clamp(1 - lead, end);
        let back = driven - (first + (step + lead) as usize);
        let state = drive.state_at(driven - back);
        let gone = || Error::new(Kind::NotFound, "this drive has no such step");
        let state = state.ok_or_else(gone)?;
        self.is_paused_now();
        self.sim.pause();
        self.jumped();
        self.look = (back > 0).then(|| {
            let mut looks = self.looks.clone();
            looks.truncate(looks.len().saturating_sub(back), state.car.body.position);
            Box::new(Look {
                step,
                back,
                state,
                looks,
            })
        });
        Ok(step)
    }

    /// The end is shown again.
    pub(crate) fn look_no_more(&mut self) {
        if self.look.take().is_some() {
            self.jumped();
        }
    }

    /// How many steps before the end of the drive the picture is, if the physics lab looks back.
    pub fn looks_back(&self) -> Option<usize> {
        self.look.as_ref().map(|l| l.back)
    }

    fn back(&mut self, updates: usize) -> i32 {
        self.look = None;
        let before = self.sim.drive().progress().driven;
        self.sim.back(updates);
        self.noise.doing = doing(&self.sim);
        let driven = self.sim.drive().progress().driven;
        self.ended = 0.0;
        // As many of its last steps as are left of the drive: an attempt before it has been forgotten, or is still there.
        let gone = before.saturating_sub(driven);
        let left = self.looks.len().saturating_sub(gone);
        self.looks
            .truncate(left, self.sim.state().car.body.position);
        self.past.truncate(driven + 1);
        self.is_kept = false;
        self.is_noted = false;
        self.is_handed &= self.finish_raw().is_some();
        self.best_before = self.best_before.filter(|_| self.finish_raw().is_some());
        if self.step_now() > 0 {
            self.not_in_one_go |= tmds_sim::ghost::WENT_BACK;
        } else {
            // In the countdown nothing has been driven yet.
            self.not_in_one_go &= tmds_sim::ghost::FROM_ANOTHER;
        }
        // Back in an attempt before it, that is the one which goes on.
        self.is_counted |= self.step_now() > 0 && self.is_a_try();
        self.of_the_ghost = self.of_the_ghost.min(driven);
        self.jumped();
        i32::try_from(before - driven).unwrap_or(i32::MAX)
    }

    // --- what there is to see -------------------------------------------------------------------------------

    /// How much of the last update is still to be shown, in updates: with [`crate::Transport::smooth`] the picture goes from the update before it to
    /// this one while the time for the next one goes by. 0: the picture shows the last update.
    pub fn to_go(&self) -> f64 {
        let glides = self.smooth && self.is_running() && self.was.is_some();
        if glides { 1.0 - self.owed } else { 0.0 }
    }

    /// From this step on it was driven here; before that it is the ghost's that was taken over. `None`: nothing is, since it began anew.
    pub fn driven_from(&self) -> Option<i64> {
        let began_anew = self.of_the_ghost == 0 || self.sim.drive().attempt().first > 0;
        (!began_anew).then(|| self.of_the_ghost as i64 - COUNTDOWN)
    }

    /// Whether it is a test drive on the track that is in the builder: its best time stays with the track, and nothing else of it anywhere, but for a finish on a
    /// puzzle.
    pub fn is_test(&self) -> bool {
        self.tests.is_some() || self.is_from_here() || self.run_up.is_some()
    }

    /// Whether it was driven in one go until now: nobody has gone back in time in it, or driven it step by step. Only such a drive wins a medal.
    pub fn is_one_go(&self) -> bool {
        tmds_sim::ghost::is_one_go(self.not_in_one_go)
    }

    /// Whether it has begun in the middle of the track: a test in which nothing counts, no checkpoint, no lap, no retry and no finish. It has no time either.
    pub fn is_from_here(&self) -> bool {
        self.world().from.is_some()
    }

    /// Whether anything of it was driven at this wheel, and not by the ghost that it goes on from.
    pub fn has_been_driven(&self) -> bool {
        self.sim.drive().progress().driven > self.of_the_ghost
    }

    pub(crate) fn lead(&self) -> i64 {
        before(self.sim.drive())
    }

    /// Whether the clock runs.
    pub fn is_running(&self) -> bool {
        self.began && self.sim.status() == Status::Driving
    }

    /// The race is over, and its picture goes to white and comes back.
    pub fn fades(&self) -> bool {
        let is_over = self.began && self.status() == Status::Over && self.look.is_none();
        is_over && self.ended < 2.0 * over::FADE as f64
    }

    /// What the car shows besides itself, update by update. The last one is now.
    pub fn looks(&self) -> &Looks {
        self.look.as_ref().map_or(&self.looks, |l| &l.looks)
    }

    /// See [`State::white`].
    pub(crate) fn white(&self) -> u8 {
        let n = self.ended as i64;
        if !self.fades() {
            0
        } else if n < over::FADE {
            over::to_white(n + 1)
        } else {
            over::from_white(n + 1 - over::FADE)
        }
    }

    /// Whether the race has begun, countdown included.
    pub fn has_begun(&self) -> bool {
        self.began
    }

    pub fn status(&self) -> Status {
        self.sim.status()
    }

    /// The last step that was driven: the drive's end.
    pub fn step_now(&self) -> i64 {
        self.sim.step()
    }

    /// The step that the picture shows: the last one, or an earlier one that the physics lab looks at.
    pub fn step_shown(&self) -> i64 {
        self.look.as_ref().map_or(self.step_now(), |l| l.step)
    }

    /// Whether the picture shows the end of a race that is over.
    pub fn shows_the_end(&self) -> bool {
        self.status() == Status::Over && self.look.is_none()
    }

    /// The state that the picture shows.
    fn state(&self) -> &tmds_sim::State {
        self.look.as_ref().map_or(self.sim.state(), |l| &l.state)
    }

    pub fn world(&self) -> &World {
        self.sim.drive().world()
    }

    pub fn drive(&self) -> &tmds_sim::Drive {
        self.sim.drive()
    }

    /// 3, 2, 1 before the start; `None` from then on.
    pub fn countdown(&self) -> Option<i32> {
        let race = &self.state().race;
        let seconds = (race.clock.max(1) + 4095) / 4096;
        (!race.started).then_some(if race.counting_down { seconds } else { 3 })
    }

    /// The race time as the game shows it, stopped at the finish.
    pub fn clock(&self) -> HudTime {
        HudTime::from_raw(self.time_raw())
    }

    pub(crate) fn time_raw(&self) -> i32 {
        if self.is_from_here() {
            // The game's clock counts down to 0 there, and nobody waits for it.
            return 0;
        }
        let race = &self.state().race;
        let finish = self.finish_shown();
        finish.unwrap_or(if race.started { race.clock } else { 0 })
    }

    /// The race time where the drive waits, whatever the physics lab looks at.
    pub fn clock_at_the_end(&self) -> HudTime {
        let race = &self.sim.state().race;
        let time = if race.started { race.clock } else { 0 };
        HudTime::from_raw(self.finish_raw().unwrap_or(time))
    }

    /// The finish time, if the picture shows a moment after the finish.
    pub fn finish_shown(&self) -> Option<i32> {
        let is_there = self.look.as_ref().is_none_or(|l| l.state.race.finish_noted);
        self.finish_raw().filter(|_| is_there)
    }

    /// The finish time in full, as a ghost has it.
    pub fn finish_raw(&self) -> Option<i32> {
        self.sim.drive().finish_time()
    }

    pub fn kmh(&self) -> i32 {
        self.here().kmh
    }

    /// The lap it is in, and how many there are.
    pub fn lap(&self) -> (i32, i32) {
        let laps = self.world().laps();
        let left = self.state().race.laps_left;
        ((laps - left + 1).clamp(1, laps.max(1)), laps)
    }

    pub fn respawns(&self) -> u32 {
        self.state().race.respawn_count
    }

    pub(crate) fn respawns_at_the_end(&self) -> u32 {
        self.sim.state().race.respawn_count
    }

    /// Updates of the last second there was no time for: then the race is slower than it should be.
    pub fn late(&self) -> u32 {
        self.late[1]
    }

    /// For [`Wheel::passed`]: which drive it is, a number that changes whenever the car does not go on from where it was, and the number of the
    /// last update.
    pub(crate) fn way(&self) -> (JobId, u32, u64) {
        (self.job, self.noise.begun, self.updates)
    }

    /// How many places are known.
    pub(crate) fn places(&self) -> usize {
        self.past.len()
    }

    /// Where the car was so many updates ago, if that is known.
    pub(crate) fn place(&self, ago: usize) -> Option<Place> {
        let p = self.past.get(self.past.len().checked_sub(ago + 1)?)?;
        Some(Place {
            at: p.at,
            up: p.up,
            ahead: p.ahead,
            is_put: p.is_put,
        })
    }

    /// Where the car is, in u.
    pub fn position(&self) -> [f32; 3] {
        self.shown().matrix.m[3].map(|v| fx::to_f64(v) as f32)
    }

    /// The cameras after the update that the picture shows. `in_the_lab`: those of the physics lab, which stay behind the car.
    pub(crate) fn rig(&self, in_the_lab: bool) -> &Rig {
        self.here().rigs.of(in_the_lab)
    }

    /// What this camera of the game shows: [`State::driver_sees`] has the chosen one.
    pub fn seen(&self, camera: CarCamera, in_the_lab: bool) -> Seen {
        let seen = |p: &Past| {
            let rig = p.rigs.of(in_the_lab);
            rig.seen(&self.following.cameras, camera)
        };
        let here = seen(self.here());
        let to_go = self.to_go() as f32;
        match self.past.len().checked_sub(2) {
            Some(before) if to_go > 0.0 => here.towards(&seen(&self.past[before]), to_go),
            _ => here,
        }
    }

    /// The car after the last update. Its wheels have not turned yet.
    fn pose(&self) -> CarPose {
        let s = self.state();
        CarPose {
            matrix: s.race.shown.into(),
            body_roll: s.car.lean,
            steering: s.car.steering,
            spin: [0; 4],
            compression: s.car.wheels.map(|w| w.compression),
        }
    }

    /// The car as the picture shows it.
    fn shown(&self) -> CarPose {
        let here = self.pose();
        match &self.was {
            Some(was) if self.to_go() > 0.0 => between(&here, was, self.to_go()),
            _ => here,
        }
    }

    /// How far it had come at the step that the picture shows, in u.
    pub(crate) fn distance(&self) -> f64 {
        self.here().distance
    }

    /// The car's parts, for drawing.
    pub fn car(&self, rig: &CarRig) -> Option<CarParts> {
        let mut pose = self.shown();
        let before = self.past.len().checked_sub(2).map_or(0.0, |i| {
            (self.here().distance - self.past[i].distance) * self.to_go()
        });
        pose.spin = roll_wheels(self.here().distance - before, rig.radius);
        rig.assemble(&pose, PoseSource::Physics).ok()
    }

    /// The last place where the time was taken in this attempt, and the step it was at.
    pub fn last_split(&self) -> Option<(Split, i64)> {
        let shown = self.step_shown();
        self.splits().rev().find(|(_, step)| *step <= shown)
    }

    /// Every place where the time was taken in this attempt, in driving order.
    fn splits(&self) -> impl DoubleEndedIterator<Item = (Split, i64)> + '_ {
        let first = self.sim.drive().attempt().first;
        self.marks().flat_map(move |m| {
            let step = (m.update - first) as i64 + 1 - self.lead();
            let late = self.finish_is_late();
            points(self.world(), &m.events).map(move |s| (s, step - late(&s)))
        })
    }

    /// A puzzle notes its finish one update after the line was crossed (`PuzzleTestDrive::update`). The clock stands since the crossing.
    fn finish_is_late(&self) -> impl Fn(&Split) -> i64 + use<> {
        let is_puzzle = self.world().rules == tmds_sim::Rules::Puzzle;
        move |s| i64::from(is_puzzle && s.point == SplitPoint::Finish)
    }

    /// What has happened in this attempt, up to the finish: the car rolls on, and what it crosses then counts for nothing.
    fn marks(&self) -> impl DoubleEndedIterator<Item = &tmds_sim::Mark> + '_ {
        let drive = self.sim.drive();
        let from = drive
            .marks()
            .partition_point(|m| m.update < drive.attempt().first);
        let all = &drive.marks()[from..];
        let finish = all.iter().position(|m| m.events.finish.is_some());
        all[..finish.map_or(all.len(), |i| i + 1)].iter()
    }
}

/// The places of one update. The ends of laps come first, as in the game. More than four in one update cannot be told apart anyway.
pub(crate) fn points(world: &World, e: &Events) -> impl DoubleEndedIterator<Item = Split> + use<> {
    let mut out = [None; 4];
    let mut n = 0;
    let mut add = |point, time: i32| {
        if let Some(free) = out.get_mut(n) {
            *free = Some(Split {
                point,
                time_raw: time.unsigned_abs(),
            });
            n += 1;
        }
    };
    for lap in (e.lap - i32::from(e.laps_ended))..e.lap {
        let lap = lap.unsigned_abs();
        add(SplitPoint::LapEnd { lap }, e.time);
    }
    if e.checkpoints != 0 {
        for (i, t) in world.track.triggers.iter().enumerate() {
            if e.checkpoints & (1 << i) != 0
                && let TriggerKind::Checkpoint { number } = t.kind
            {
                let point = SplitPoint::Checkpoint {
                    lap: e.lap.unsigned_abs(),
                    checkpoint: number.into(),
                };
                add(point, e.time);
            }
        }
    }
    if let Some(time) = e.finish {
        add(SplitPoint::Finish, time);
    }
    out.into_iter().flatten()
}

/// `t` of the way from one pose to another that is one update away: the directions are made square again afterwards.
fn between(a: &CarPose, b: &CarPose, t: f64) -> CarPose {
    let mix = |a: i32, b: i32| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as i32;
    let row =
        |r: usize| std::array::from_fn(|k| fx::to_f64(mix(a.matrix.m[r][k], b.matrix.m[r][k])));
    let long = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
    let unit = |v: [f64; 3]| v.map(|x| x / long(v));
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let (up, ahead) = (unit(row(1)), row(2));
    let side = unit(cross(up, ahead));
    let ahead = cross(side, up);
    let raw = |v: [f64; 3]| v.map(|x| (x * 4096.0).round() as i32);
    let mut out = *a;
    out.matrix.m = [raw(side), raw(up), raw(ahead), raw(row(3))];
    out.body_roll = mix(a.body_roll, b.body_roll);
    out.steering = mix(a.steering, b.steering);
    out.compression = std::array::from_fn(|w| mix(a.compression[w], b.compression[w]));
    out
}

/// Where a car stands before its first update.
fn first(drive: &tmds_sim::Drive, f: &Following) -> Past {
    // The game's camera looks at the car once before it has settled on its wheels.
    let start = match drive.world().from {
        Some(_) => drive.state().race.shown,
        None => start_of(drive.world()),
    };
    standing(drive, Rigs::behind(f, start))
}

/// Surfaces of the road (`hzc.md` 5).
const SPEED_BOOST: i32 = 7;
const LOOP: i32 = 9;

fn standing(drive: &tmds_sim::Drive, rigs: Rigs) -> Past {
    let state = drive.state();
    let (on_loop, on_boost) = under(drive);
    let shown = state.race.shown;
    let matrix: fx::Mtx43 = shown.into();
    Past {
        rigs,
        on_loop,
        on_boost,
        distance: 0.0,
        at: shown.position,
        kmh: 0,
        up: matrix.m[1],
        ahead: matrix.m[2],
        is_put: true,
    }
}

/// Whether a wheel is on a loop, and whether one is on a boost pad that does not push yet.
fn under(drive: &tmds_sim::Drive) -> (bool, bool) {
    let car = &drive.state().car;
    let on = |surface: i32| car.wheels.iter().any(|w| w.surface == surface);
    let pushes = car.pull_factor == drive.world().car.numbers.speed_boost_torque;
    (on(LOOP), on(SPEED_BOOST) && !pushes)
}

fn next(drive: &tmds_sim::Drive, f: &Following, before: &Past, e: &Events) -> Past {
    let state = drive.state();
    let shown = state.race.shown;
    let met = |from: [i32; 3], on_loop, boost| Met {
        car: shown,
        velocity: fx::scale3(fx::sub3(shown.position, from), REFRESH_RATE),
        in_air: state.car.steps_in_air != 0,
        on_loop,
        boost,
    };
    if e.put_back.is_some() {
        let piece = &drive.world().track.pieces[usize::from(state.race.respawn_piece)];
        let is_there = drive.world().from.is_none();
        let from = piece.respawn.filter(|_| is_there);
        let from = from.map_or(shown.position, |r| r.position);
        let met = met(from, false, false);
        return Past {
            distance: before.distance,
            ..standing(drive, Rigs::new(&f.cameras).led(f, &met))
        };
    }
    let met = met(before.at, before.on_loop, before.on_boost);
    let mut rigs = before.rigs.led(f, &met);
    if e.finish.is_some() && f.habits.finish {
        rigs.finish();
    }
    let (on_loop, on_boost) = under(drive);
    // Before the start it only settles on its wheels, which is no speed.
    let raw = if state.race.started {
        speed_between(before.at, shown.position)
    } else {
        0
    };
    let apart = |k: usize| (fx::to_f64(shown.position[k]) - fx::to_f64(before.at[k])).powi(2);
    let matrix: fx::Mtx43 = shown.into();
    Past {
        rigs,
        on_loop,
        on_boost,
        distance: before.distance + (apart(0) + apart(1) + apart(2)).sqrt(),
        at: shown.position,
        kmh: kmh_of(raw),
        up: matrix.m[1],
        ahead: matrix.m[2],
        is_put: false,
    }
}

/// What the speedometer shows for a speed.
pub(crate) fn kmh_of(raw: i32) -> i32 {
    fx::mul(raw, KMH) >> 12
}

/// A ghost that is driven again up to the update from which on somebody takes over.
pub(crate) struct UpTo {
    drive: tmds_sim::Drive,
    until: usize,
    past: Vec<Past>,
    looks: Looks,
    following: Following,
}

impl UpTo {
    pub fn new(
        block: &Block,
        world: World,
        until: usize,
        following: Following,
    ) -> Result<Self, Error> {
        let drive = block.drive(world);
        let drive = drive.map_err(|e| Error::new(Kind::Failed, format!("{e}.")))?;
        Ok(Self::of(drive, until, following))
    }

    /// Of a drive that has its buttons and is not driven yet.
    pub fn of(drive: tmds_sim::Drive, until: usize, following: Following) -> Self {
        Self {
            looks: Looks::new(drive.world().car.car),
            drive,
            until,
            past: Vec::with_capacity(until + ROOM),
            following,
        }
    }

    /// Goes on for as long as `more` says yes. The simulation at the wheel's place, when it is there.
    pub fn go(mut self, mut more: impl FnMut() -> bool) -> Result<Result<Rest, Error>, Box<Self>> {
        // One after the other, as somebody would drive it: the camera and the wheels depend on every update.
        while self.drive.progress().driven < self.until {
            let before = self.drive.progress().driven;
            if self.past.is_empty() {
                self.past.push(first(&self.drive, &self.following));
            }
            let state = *self.drive.state();
            if self.drive.advance(1).driven == before {
                break;
            }
            // The tyres' speeds are known only within the update, so it is driven once more.
            let world = self.drive.world();
            let mut again = state;
            if let Some(b) = self.drive.buttons().get(before)
                && let Ok(e) = tmds_sim::step(world, &mut again, *b, &mut ())
            {
                self.looks.push(&seen(world, &state, &again, &e, *b));
            }
            let events = self.drive.marks().last().filter(|m| m.update == before);
            let events = events.map(|m| m.events).unwrap_or_default();
            let last = self.past[self.past.len() - 1];
            self.past
                .push(next(&self.drive, &self.following, &last, &events));
            if before % 64 == 63 && !more() {
                return Err(Box::new(self));
            }
        }
        if self.past.is_empty() {
            self.past.push(first(&self.drive, &self.following));
        }
        let driven = self.drive.progress().driven;
        Ok(match Sim::take_over(self.drive, driven) {
            Ok(sim) => Ok(Rest {
                sim: Box::new(sim),
                past: self.past,
                looks: self.looks,
                following: self.following,
            }),
            Err(e) => Err(Error::new(Kind::Failed, format!("{e}."))),
        })
    }
}

/// A place at the wheel that somebody can take.
pub(crate) struct Rest {
    sim: Box<Sim>,
    past: Vec<Past>,
    looks: Looks,
    following: Following,
}

impl Rest {
    pub fn wheel(self, p: &Preparing) -> Wheel {
        let mut w = Wheel::with(p, *self.sim, self.following, self.past);
        w.looks = self.looks;
        // It waits until somebody presses something: nobody's fingers are ready in the middle of a race.
        w.began = true;
        w.sim.pause();
        w.of_the_ghost = w.sim.drive().progress().driven;
        w.not_in_one_go = tmds_sim::ghost::FROM_ANOTHER;
        w
    }
}

/// What a drive has come to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// `None` if it has not got to the finish.
    pub time_raw: Option<i32>,
    pub won: Option<Grade>,
    /// The ghost it was kept as.
    pub ghost: Option<GhostKey>,
}

/// What a time is worth, by the game's rule: it has to be faster, not as fast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Bronze,
    Silver,
    Gold,
    Author,
}

impl Grade {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bronze => "bronze",
            Self::Silver => "silver",
            Self::Gold => "gold",
            Self::Author => "author",
        }
    }
}

impl Race {
    /// What to beat, from bronze up, as far as it is known: times, or on a platform track retries.
    pub fn goals(&self) -> Vec<(Grade, u32)> {
        let track = self.track.as_ref().map(|t| t.medals);
        let all = match track {
            Some(m) => crate::score::goals(m),
            None => {
                let of = |m: Medal| self.driver(m.into())?.time_raw();
                [of(Medal::Bronze), of(Medal::Silver), of(Medal::Gold), None]
            }
        };
        let grades = [Grade::Bronze, Grade::Silver, Grade::Gold, Grade::Author];
        let known = grades.into_iter().zip(all);
        known.filter_map(|(g, t)| Some((g, t?))).collect()
    }

    /// What this time would have won. For a platform track see [`Race::grade_of`].
    pub fn grade(&self, time_raw: i32) -> Option<Grade> {
        let time = u32::try_from(time_raw).ok()?;
        let won = self.goals().into_iter().filter(|(_, goal)| time < *goal);
        won.map(|(g, _)| g).max()
    }
}

/// Whether a ghost's buttons give its drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Checking(JobId),
    /// To the last bit.
    Same,
    /// The difference arose in one of these steps, both included, or before in something that `what` does not show.
    Differs {
        from_step: i64,
        to_step: i64,
        /// Which part has shown it, always one of the same words; see [`Check::words`].
        what: &'static str,
        /// The physics that the file was driven with.
        sim_version: u16,
    },
    /// Why nobody can say.
    NotChecked(String),
}

impl Check {
    pub(crate) fn differs(d: &Difference, sim_version: u16) -> Self {
        let what = match d.what {
            What::State => "state",
            What::Record(_) => "place",
            What::Times => "times",
            What::Header => "header",
            What::Respawns => "respawns",
            What::Stopped(_) => "stopped",
            What::BackToStart => "back_to_start",
        };
        Self::Differs {
            from_step: d.from as i64 - COUNTDOWN,
            to_step: d.to as i64 - COUNTDOWN,
            what,
            sim_version,
        }
    }

    /// One of `what`'s words in a sentence.
    pub fn words(what: &str) -> &'static str {
        match what {
            "stopped" => "the drive cannot go on there",
            "times" => "finish or checkpoint times are others",
            "respawns" => "the car was put back another number of times",
            "back_to_start" => "the car goes back to the start",
            _ => "the car is somewhere else",
        }
    }
}

/// Why a ghost has no buttons, or that it has: `medal`, `plain_file`, `damaged`, `newer`.
pub(crate) fn why_no_buttons(extra: Option<&Extra>) -> Option<&'static str> {
    match extra {
        None => Some("medal"),
        Some(Extra::None) => Some("plain_file"),
        Some(Extra::Damaged(_)) => Some("damaged"),
        Some(Extra::Newer { .. }) => Some("newer"),
        Some(Extra::Good(_)) => None,
    }
}

pub(crate) fn misfit(m: Misfit) -> &'static str {
    match m {
        Misfit::Track => "it was driven on another track",
        Misfit::Kind => "it was driven by other rules",
        Misfit::Balloon => "the track has no such balloons",
        Misfit::Car => "it was driven with another car",
        Misfit::CarNumbers => "the car had other numbers than the one of this game",
        Misfit::Meshes => "the track's blocks had other shapes than those of this game",
    }
}

/// Whether a drive there takes the track's layout along: on the solution of a puzzle, which most people change after each drive, and nobody could watch it any more.
/// It is for the person's own library only ([`tmds_sim::ghost::to_give_away`]). Not on one of the game's tracks, nor on one with blocks of one's own.
pub(crate) fn takes_layout(world: &World) -> bool {
    let id = world.track.id.as_ref();
    let is_a_solution =
        |id: &tmds_sim::TrackId| id.name.is_none() && id.layout.own_kinds().is_empty();
    world.rules == tmds_sim::Rules::Puzzle && id.is_some_and(is_a_solution)
}

/// The ghost file of what is driven, with its buttons, and the day if it is known.
pub(crate) fn file_of(w: &Wheel, today: Option<u32>) -> Result<Vec<u8>, Error> {
    let about = About {
        skin: Some(w.skin),
        date_utc: today,
        with_track: takes_layout(w.world()),
        ..About::default()
    };
    let driven = Some(w.not_in_one_go);
    tmds_sim::ghost::write_ghost_driven(w.drive(), &about, driven).map_err(|e| match e {
        WriteError::NotStarted => {
            Error::not_now("not_started", "there is nothing to keep before the start")
        }
        e => Error::new(Kind::Failed, format!("{e}.")),
    })
}

impl State {
    /// A ghost of the project as a file, with the paint it wears now, for whoever wants it outside: without what is the game's.
    pub fn file_of(&self, number: u32) -> Option<Vec<u8>> {
        let file = self.whole_file_of(number)?;
        Some(tmds_sim::ghost::to_give_away(&file).unwrap_or(file))
    }

    fn whole_file_of(&self, number: u32) -> Option<Vec<u8>> {
        if self.doc.run(number).is_some() {
            return self.run_file(number);
        }
        let file = self.doc.file(number)?;
        let Some(block) = file.block() else {
            return Some(file.bytes.to_vec());
        };
        // What it wears, also if somebody has put that back to the first paint.
        let skin = self.doc.skin(crate::document::Whose::Own(number));
        let skin = skin.unwrap_or(0);
        if block.about.skin.unwrap_or(0) == skin {
            return Some(file.bytes.to_vec());
        }
        let about = About {
            skin: Some(skin),
            ..block.about.clone()
        };
        let again = tmds_sim::ghost::write_again(&file.bytes, &about);
        let again = again.and_then(Result::ok);
        Some(again.unwrap_or_else(|| file.bytes.to_vec()))
    }

    /// The day that is written in a ghost's file, as days since 1970-01-01.
    pub fn day_of(&self, number: u32) -> Option<u32> {
        self.doc.file(number)?.block()?.about.date_utc
    }

    /// From this step of its own on a ghost cannot be taken over any more: it has finished. `None`: it never does.
    pub fn finish_step(&self, key: GhostKey) -> Option<f64> {
        let d = self.race.as_ref()?.driver(key)?;
        let finish = d.splits.iter().find(|s| s.point == SplitPoint::Finish)?;
        Some(d.tick_of(finish).floor())
    }

    /// Whether a ghost can be taken over, or why not.
    ///
    /// # Errors
    /// `needs_buttons` or `not_ready`.
    pub fn can_take_over(&self, key: GhostKey) -> Result<u32, Error> {
        let needs = |why: &'static str| {
            let text = "this ghost has no buttons that can be used, so nobody can take it over";
            let e = Error::new(Kind::NeedsButtons, text);
            e.with("ghost", key.to_string()).with("why", why)
        };
        let GhostKey::Number(n) = key else {
            return Err(needs("medal"));
        };
        if self.doc.run(n).is_some() {
            // It is made of its buttons.
            let there = self.driven(n).is_some_and(crate::Driven::is_done);
            let e = || Error::new(Kind::NotReady, "this run is still being driven");
            return there.then_some(n).ok_or_else(e);
        }
        let file = self.doc.file(n);
        if let Some(why) = why_no_buttons(file.map(|f| &f.extra)) {
            return Err(needs(why));
        }
        match self.checks.get(&n) {
            Some(Check::Same) => Ok(n),
            Some(Check::Checking(job)) => Err(still_read(*job)),
            None => Err(Error::new(Kind::NotReady, "this ghost is still being read")),
            Some(Check::Differs { .. }) => Err(needs("differs")),
            Some(Check::NotChecked(_)) => Err(needs("not_checked")),
        }
    }
}

// --- commands -----------------------------------------------------------------------------------------------

/// The job, for what takes time.
#[derive(Serialize)]
pub struct Getting {
    pub job: String,
}

/// Whoever is not at the wheel cannot take it. The person at the app always can.
fn may(s: &State, by: By) -> Result<(), Error> {
    match s.drive.who() {
        Some(who) if who != by.who && by.who != Caller::Person => {
            let e = Error::new(Kind::Busy, "somebody is driving");
            Err(e.with("why", "driving"))
        }
        _ => Ok(()),
    }
}

/// The wheel that the caller is at.
fn at_the_wheel(s: &mut Session, by: By) -> Result<&mut Wheel, Error> {
    may(s.state(), by)?;
    if let Some(e) = s.state().drive.not_there_yet(by.who) {
        return Err(e);
    }
    match &mut s.state_mut().drive {
        Driving::At(w) => Ok(w),
        _ => Err(Error::needs("drive", "nobody is driving")),
    }
}

impl DriveStart {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Getting, Error> {
        may(s.state(), by)?;
        let state = s.state();
        let race = state.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no race is open"))?;
        // Only by the medals: with each drive that is stored there would be another paint, or none left.
        let medals = || race.ghosts.iter().filter(|e| e.key.medal().is_some());
        let worn = |skin: &u8| medals().any(|e| e.skin == *skin);
        // As in the game, which gives the medal ghosts paints that the player's car does not wear.
        let free = || (0..SKINS).find(|skin| !worn(skin)).unwrap_or(0);
        let skin = match self.skin {
            None => free(),
            Some(v) => within("skin", f64::from(v), (0.0, f64::from(SKINS - 1)))? as u8,
        };
        let from = self.place.map(PlaceAt::read).transpose()?;
        let run_up = match self.run_up_steps {
            Some(_) if from.is_some() => {
                let text = "say `place` or `run_up_steps`, not both";
                return Err(Error::invalid(text).with("field", "run_up_steps"));
            }
            Some(n) => {
                let n = within("run_up_steps", n.into(), (1.0, DRIVEN.1));
                Some(n.map_err(|e| e.with("field", "run_up_steps"))? as usize)
            }
            None => None,
        };
        // A test drive on a track that is being built is no race against one's best, and nobody comes along for it.
        let is_test = from.is_some() || run_up.is_some() || state.tested_by(by.who).is_some();
        let is_free = by.who == Caller::Person && !is_test;
        let is_fixed = self.against.is_some() || !is_free;
        let against = match self.against {
            Some(g) => Some(resolve(&state.sight(), g)?),
            None if is_free => state.rival(),
            None => state.focus().map(|(k, _)| k),
        };
        let job = s.wants_to_drive(
            by,
            None,
            skin,
            (against, is_fixed),
            (from, run_up),
            self.short,
        );
        let job = job.to_string();
        Ok(Getting { job })
    }
}

impl DriveTakeOver {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Getting, Error> {
        may(s.state(), by)?;
        let state = s.state();
        let key = resolve(&state.sight(), self.ghost)?;
        let n = state.can_take_over(key)?;
        let race = state.race.as_ref();
        let entry = race.and_then(|r| r.entry(key));
        let entry = entry.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
        // Its own steps, with its countdown.
        let step = entry.own_ticks(step_of(&state.sight(), self.at)?).floor();
        let updates = match state.driven(n) {
            Some(d) => (d.last_step() + 1 + COUNTDOWN) as f64,
            None => state.buttons(key).map_or(0, <[_]>::len) as f64,
        };
        let from = -(COUNTDOWN as f64);
        let mut last = updates + from;
        if let Some(finish) = state.finish_step(key) {
            if step >= finish {
                let text = "it has finished by then: nothing is left to drive";
                let e = Error::invalid(text).with("min", from);
                return Err(e.with("max", finish - 1.0));
            }
            last = finish - 1.0;
        }
        let step = within("the step of this ghost", step, (from, last))?;
        let (until, skin) = ((step - from) as usize, entry.skin);
        let over = Some((n, until));
        let job = s.wants_to_drive(by, over, skin, (Some(key), true), (None, None), false);
        let job = job.to_string();
        Ok(Getting { job })
    }
}

impl DriveHold {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let w = at_the_wheel(s, by)?;
        for (hold, button) in [
            (self.left, Buttons::LEFT),
            (self.right, Buttons::RIGHT),
            (self.accelerate, Buttons::ACCELERATE),
            (self.brake, Buttons::BRAKE),
            (self.down, Buttons::DOWN),
            (self.up, Buttons::UP),
            (self.respawn, Buttons::RESPAWN),
            (self.restart, Buttons::RESTART),
            (self.horn, Buttons::HORN),
        ] {
            match hold {
                Some(true) => w.sim.press(button),
                Some(false) => w.sim.release(button),
                None => {}
            }
        }
        Ok(Done {})
    }
}

/// How far a drive has come.
#[derive(Serialize)]
pub struct Stepped {
    pub step: i64,
    /// How many steps it were, which can be fewer than asked for; below 0 is back.
    pub driven: i32,
    /// As in `drive.get`.
    pub state: &'static str,
}

impl DriveStep {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Stepped, Error> {
        within("steps", f64::from(self.steps), DRIVEN)?;
        at_the_wheel(s, by)?;
        let finished = s.finished(false).filter(|_| self.steps < 0);
        let w = at_the_wheel(s, by)?;
        let driven = w.step(self.steps);
        let out = Stepped {
            step: w.step_now(),
            driven,
            state: w.state_name(),
        };
        // As with `drive.back`: whatever goes back over a finish, the finished drive is not lost.
        let still = w.finish_raw().is_some();
        if let Some(new) = finished.filter(|_| !still) {
            s.hold(new);
        }
        s.note_test_drive();
        s.turned();
        Ok(out)
    }
}

impl DrivePause {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        at_the_wheel(s, by)?.pause();
        s.turned();
        Ok(Done {})
    }
}

impl DriveResume {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        at_the_wheel(s, by)?.resume();
        s.turned();
        Ok(Done {})
    }
}

impl DriveFromHere {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let back = at_the_wheel(s, by)?.looks_back();
        let end = || {
            let text = "the picture shows the end of the drive already";
            Error::not_now("at_the_end", text)
        };
        let steps = back.ok_or_else(end)?;
        let steps = i32::try_from(steps).unwrap_or(i32::MAX);
        s.state_mut().stage.lab.at = None;
        DriveBack { steps }.run(s, by)
    }
}

impl DriveBack {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let most = f64::from(i32::MAX);
        let steps = within("steps", f64::from(self.steps), (1.0, most))? as usize;
        at_the_wheel(s, by)?;
        let finished = s.finished(false);
        let w = at_the_wheel(s, by)?;
        w.back(steps);
        w.just_resumed = true;
        let still = w.finish_raw().is_some();
        if let Some(new) = finished.filter(|_| !still) {
            s.hold(new);
        }
        s.turned();
        Ok(Done {})
    }
}

/// What was kept, if anything.
#[derive(Serialize)]
pub struct Kept {
    pub ghost: Option<String>,
}

impl DriveRestart {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Kept, Error> {
        at_the_wheel(s, by)?;
        let ghost = self.keep.then(|| s.keep(by, None)).transpose()?;
        s.hold_finished(false);
        let rival = s.state().rival();
        let w = at_the_wheel(s, by)?;
        w.restart(self.short);
        w.begin_against(rival);
        s.turned();
        let ghost = ghost.map(|g| g.to_string());
        Ok(Kept { ghost })
    }
}

impl DriveStop {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Kept, Error> {
        may(s.state(), by)?;
        if !s.state().drive.is_on() {
            return Err(Error::needs("drive", "nobody is driving"));
        }
        let name = self.name.map(|n| clean_name(&n)).transpose()?;
        // If it cannot be kept, driving goes on: nothing is lost by an error.
        let ghost = self.keep.then(|| s.keep(by, name)).transpose()?;
        let state = s.state();
        let ended = state.drive.wheel().map(|w| {
            let time_raw = w.finish_raw();
            let race = state.race.as_ref();
            Ended {
                time_raw,
                won: w.score().and_then(|s| race?.grade_of(s)),
                ghost,
            }
        });
        s.leave_the_wheel(true);
        let state = s.state_mut();
        state.ended = ended;
        if let Some(key) = ghost {
            // The camera stays where it is.
            state.stage.followed = key;
            // It is about this drive now, not about the ghost that was looked at before.
            state.stage.timeline = state.stage.timeline.filter(|open| *open == key);
        }
        s.turned();
        let ghost = ghost.map(|g| g.to_string());
        Ok(Kept { ghost })
    }
}

impl DriveKeepLast {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Kept, Error> {
        s.only_for_the_person(by.who)?;
        let name = self.name.map(|n| clean_name(&n)).transpose()?;
        let ghost = Some(s.keep_last(by, name, self.fastest)?.to_string());
        s.turned();
        Ok(Kept { ghost })
    }
}

impl DriveBringBack {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Kept, Error> {
        s.only_for_the_person(by.who)?;
        let ghost = Some(s.bring_back(by)?.to_string());
        s.turned();
        Ok(Kept { ghost })
    }
}

impl DriveSetKeys {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        if by.who != Caller::Person {
            let text = "the keys are the person's: only they can change them";
            return Err(Error::new(Kind::NotAllowed, text));
        }
        let keys = match self.keys {
            Change::Keep => return Ok(Done {}),
            Change::Reset => None,
            Change::To(keys) => Some(keys),
        };
        let set = s.state_mut().keys.set(self.does, keys);
        set.map_err(Error::invalid)?;
        s.turned();
        Ok(Done {})
    }
}

// --- the query ----------------------------------------------------------------------------------------------

/// Something that happened in this drive.
#[derive(Serialize)]
pub struct Happened {
    /// The step after which it was so.
    pub step: i64,
    #[serde(flatten)]
    pub what: Happening,
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Happening {
    /// The countdown is over.
    Started,
    /// The time was taken.
    Split {
        place: PointIs,
        time_raw: u32,
        time_s: f64,
    },
    /// The car was put back, to the `start` or the last `checkpoint`.
    PutBack { to: &'static str },
}

#[derive(Serialize)]
pub struct DriveIs {
    /// `nobody`, `preparing`, `waiting` (for the person's picture), `driving`, `paused`, `refused`, `over`, or `full` after half an hour.
    pub state: &'static str,
    /// While it is prepared.
    pub job: Option<String>,
    /// `person`, or a connection like `c3`.
    pub who: Option<String>,
    /// The ghost whose times are compared.
    pub against: Option<String>,
    /// The step that the picture shows, and with it the place, time, speed, lap and split below. That is the last one that was driven, unless
    /// `waits_at_step` is there.
    pub step: Option<i64>,
    /// While the physics lab looks back: the drive's end. It waits there and goes on from there.
    pub waits_at_step: Option<i64>,
    /// Where the car is. 1 m is 1 u of the game, and the second number is up.
    pub position_m: Option<[f32; 3]>,
    pub race_time_raw: Option<i32>,
    pub race_time_s: Option<f64>,
    pub kmh: Option<i32>,
    pub lap: Option<i32>,
    pub laps: Option<i32>,
    /// How often `respawn` put the car back to a checkpoint. On a platform track that is what counts, and not the time.
    pub respawns: Option<u32>,
    /// The track is rated by them: fewer is better.
    pub counts_respawns: Option<bool>,
    pub last_split: Option<LastSplitIs>,
    pub finish_time_raw: Option<i32>,
    pub finish_time_s: Option<f64>,
    /// What the finish would have won, by its time, or on a platform track by its respawns: `bronze`, `silver`, `gold`, `author`.
    pub won: Option<&'static str>,
    /// The sixth near piece, where the simulation cannot go on: `drive.back`, or press `respawn` or `restart`.
    pub refused_piece: Option<u8>,
    /// Steps of the last second for which there was no time: the race is slower than real time.
    pub late_steps: Option<u32>,
    /// Of this attempt, the last 200.
    pub events: Vec<Happened>,
    /// The ghost that the last drive was kept as.
    pub kept: Option<String>,
    /// The person's last finished drive, if they have not kept it: `drive.keep_last`.
    pub last: Option<LastIs>,
    /// Their fastest one on the same track, if that is another: `drive.keep_last` with `fastest`.
    pub fastest: Option<LastIs>,
}

impl LastIs {
    fn new(d: &crate::LastDrive) -> Self {
        Self {
            track: d.track.name(),
            finish_time_raw: d.time_raw,
            finish_time_s: d.time_raw.map(seconds),
            respawns: d.retries,
            won: d.won.map(Grade::name),
        }
    }
}

#[derive(Serialize)]
pub struct LastIs {
    pub track: String,
    pub finish_time_raw: Option<i32>,
    pub finish_time_s: Option<f64>,
    /// On a platform track, where they count.
    pub respawns: Option<u32>,
    pub won: Option<&'static str>,
}

impl DriveGet {
    pub(crate) fn get(self, s: &Session) -> Result<DriveIs, Error> {
        let s = s.state();
        let w = s.drive.wheel();
        let preparing = match &s.drive {
            Driving::Preparing(p) => Some(p.job.to_string()),
            _ => None,
        };
        let state = match (w, &preparing) {
            (None, None) => "nobody",
            (None, Some(_)) => "preparing",
            (Some(w), _) => w.state_name(),
        };
        let race = s.race.as_ref();
        let ended = s.ended.as_ref();
        let finish = w.and_then(Wheel::finish_raw);
        let won = w.and_then(Wheel::score).and_then(|s| race?.grade_of(s));
        let last_split = w.and_then(|w| {
            let (split, _) = w.last_split()?;
            Some(LastSplitIs {
                split: (&split).into(),
                gaps: gaps(race?, None, &split),
            })
        });
        let finish_time = finish.or(ended.and_then(|e| e.time_raw));
        Ok(DriveIs {
            state,
            job: preparing,
            who: s.drive.who().map(|w| w.to_string()),
            against: w.and_then(|w| w.against).map(|k| k.to_string()),
            step: w.map(Wheel::step_shown),
            waits_at_step: w.filter(|w| w.looks_back().is_some()).map(Wheel::step_now),
            position_m: w.map(Wheel::position),
            race_time_raw: w.map(Wheel::time_raw),
            race_time_s: w.map(|w| seconds(w.time_raw())),
            kmh: w.map(Wheel::kmh),
            lap: w.map(|w| w.lap().0),
            laps: w.map(|w| w.lap().1),
            respawns: w.map(Wheel::respawns),
            counts_respawns: w.map(|w| w.retries().is_some()),
            last_split,
            finish_time_raw: finish_time,
            finish_time_s: finish_time.map(seconds),
            won: won.or(ended.and_then(|e| e.won)).map(Grade::name),
            refused_piece: w.and_then(Wheel::refused),
            late_steps: w.map(Wheel::late),
            events: w.map(Wheel::events).unwrap_or_default(),
            kept: ended.and_then(|e| e.ghost).map(|g| g.to_string()),
            last: s.held().0.map(LastIs::new),
            fastest: s.held().1.map(LastIs::new),
        })
    }
}

impl Wheel {
    /// As `drive.get` says it.
    pub(crate) fn state_name(&self) -> &'static str {
        if !self.began {
            return "waiting";
        }
        match self.status() {
            // Refused in a step by a command, which pauses.
            Status::Paused if self.refused().is_some() => "refused",
            Status::Driving => "driving",
            Status::Paused => "paused",
            Status::Refused { .. } => "refused",
            Status::Over => "over",
            Status::Full => "full",
        }
    }

    /// The piece for which there is no room, if that is why it does not go on.
    pub fn refused(&self) -> Option<u8> {
        match (self.sim.status(), self.sim.drive().progress().stop) {
            (Status::Refused { piece }, _) => Some(piece),
            (Status::Paused, Some(Stop::SixthNearPiece { piece })) => Some(piece),
            _ => None,
        }
    }

    fn events(&self) -> Vec<Happened> {
        let first = self.sim.drive().attempt().first;
        let mut out = Vec::new();
        for m in self.marks() {
            let step = (m.update - first) as i64 + 1 - self.lead();
            let late = self.finish_is_late();
            let mut add = |what| out.push(Happened { step, what });
            if let Some(to) = m.events.put_back {
                add(Happening::PutBack {
                    to: match to {
                        PutBack::Start => "start",
                        PutBack::Checkpoint => "checkpoint",
                    },
                });
            }
            if m.events.started {
                add(Happening::Started);
            }
            for s in points(self.world(), &m.events) {
                let step = step - late(&s);
                let what = Happening::Split {
                    place: s.point.into(),
                    time_raw: s.time_raw,
                    time_s: seconds(s.time_raw),
                };
                out.push(Happened { step, what });
            }
        }
        let too_many = out.len().saturating_sub(MOST_EVENTS);
        out.drain(..too_many);
        out
    }
}
