//! Driving live: real time and held buttons in, updates of the race out. Everything it drives is in a [`Drive`], so it can become a ghost
//! at any moment ([`crate::ghost::write_ghost`]).
//!
//! It has no clock and no keyboard. Whoever has them says how much time went by ([`Driver::turn`]) and which buttons went down and up. The
//! same calls give the same drive, to the last bit, so all of it can be tested with a made-up clock.
//!
//! ```no_run
//! # fn demo(world: tmds_sim::World, frame: std::time::Duration) {
//! use tmds_sim::{Buttons, Driver, Status};
//! let mut driver = Driver::new(world);
//! driver.resume();
//! // Whenever a key goes down or up:
//! driver.press(Buttons::ACCELERATE);
//! // In every frame, with the time since the last one:
//! let turn = driver.turn(frame);
//! for e in turn.events() {
//!     if e.horn { /* sound it */ }
//! }
//! if let Status::Refused { .. } = driver.status() {
//!     driver.back(Driver::updates_in(std::time::Duration::from_secs(2)));
//! }
//! # }
//! ```

use std::time::Duration;

use crate::drive::{Drive, DriveError};
use crate::{Buttons, Events, RunStart, State, Stop, World};

/// The game drives this many updates in this many seconds: 59.826171875 a second (`refreshRate`).
pub const UPDATES: u64 = 30_631;
pub const IN_SECONDS: u64 = 512;
/// The most updates of one turn, as in the game (`Application::runFrames`). A computer that is too slow drives in slow motion, and no
/// update is ever left out.
pub const MOST_PER_TURN: usize = 3;
/// The updates of the countdown. The next one has record 0 and is step 0 of the race.
pub const COUNTDOWN: usize = 181;

/// One update, in billionths of a second x [`UPDATES`], so that time adds up without rounding.
const ONE_UPDATE: u128 = IN_SECONDS as u128 * 1_000_000_000;
/// Buttons that act when pressed, not while held.
const ON_PRESS: Buttons = Buttons(Buttons::RESPAWN.0 | Buttons::RESTART.0 | Buttons::HORN.0);

/// What a driver is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Waits for [`Driver::resume`]. Every driver begins so.
    Paused,
    Driving,
    /// The next update would need a sixth near piece, where the game itself writes outside its memory. The car stands where it was before.
    /// Go back ([`Driver::back`]), press X or Y, or try again with other buttons ([`Driver::resume`]).
    Refused {
        piece: u8,
    },
    /// The race is over, the run-out too. [`Driver::back`] and [`Driver::restart`] still work.
    Over,
    /// This attempt is as long as one can be: 30 minutes.
    Full,
}

/// What came of [`Driver::turn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Turn {
    events: [Events; MOST_PER_TURN],
    count: usize,
    /// Updates there was no time for. They are not left out of the drive: it is that much later than real time.
    pub late: u32,
}

impl Turn {
    /// One entry for each update that was driven, in order.
    pub fn events(&self) -> &[Events] {
        &self.events[..self.count]
    }
}

/// The buttons between two updates.
#[derive(Debug, Clone, Copy, Default)]
struct Held {
    now: Buttons,
    /// Pressed since the last update that read them. They count for one update even if they are up again.
    fresh: Buttons,
    /// Held in the last update, and since then let go and pressed again: up in one update, so that it is a press.
    gap: Buttons,
    /// Held all the time since a pause, a restart or a jump in time: they do not act before they are pressed again.
    muted: Buttons,
    /// What the last update read.
    read: Buttons,
}

impl Held {
    fn press(&mut self, buttons: Buttons) {
        let new = Buttons(buttons.0 & Buttons::ALL.0).without(self.now);
        self.now = self.now | new;
        self.fresh = self.fresh | new;
        self.gap = self.gap | Buttons(new.0 & self.read.0);
    }

    fn release(&mut self, buttons: Buttons) {
        self.now = self.now.without(buttons);
        self.muted = self.muted.without(buttons);
    }

    fn release_all(&mut self) {
        *self = Held {
            read: self.read,
            ..Held::default()
        };
    }

    /// For the next update.
    fn take(&mut self) -> Buttons {
        let out = (self.now | self.fresh).without(self.gap | self.muted);
        self.fresh = Buttons(self.fresh.0 & self.gap.0);
        self.gap = Buttons::NONE;
        self.read = out;
        out
    }

    /// Time stood still or jumped: what was pressed meanwhile is not a press any more. `before`: the buttons of the update before the next
    /// one. X, Y and R among them have to be up once, or pressing them would be no press for the race.
    fn settle(&mut self, before: Buttons) {
        self.fresh = Buttons::NONE;
        self.gap = Buttons::NONE;
        self.muted = Buttons(self.now.0 & ON_PRESS.0);
        self.read = self.now.without(self.muted) | Buttons(before.0 & ON_PRESS.0);
    }
}

/// Somebody at the wheel. See the module's text.
#[derive(Debug, Clone)]
pub struct Driver {
    drive: Drive,
    held: Held,
    /// Time that has gone by and was not driven yet; less than [`ONE_UPDATE`] after a turn.
    owed: u128,
    paused: bool,
    refused: Option<Stop>,
}

impl Driver {
    /// At the start, before the countdown. It waits: [`Driver::resume`].
    pub fn new(world: World) -> Self {
        Self::with(Drive::new(world, RunStart::default()))
    }

    /// Goes on from any moment of a drive, a recorded one for example ([`crate::ghost::Block::drive`]): its first `update` updates stay, the
    /// next one is the driver's. It waits: [`Driver::resume`].
    ///
    /// The drive should have been advanced up to there, in portions if it is long; what is missing is driven now. When it cannot be driven so
    /// far, the driver stands where it ends.
    pub fn take_over(mut drive: Drive, update: usize) -> Result<Self, DriveError> {
        drive.change_from(update, &[])?;
        drive.advance(usize::MAX);
        let driven = drive.progress().driven;
        drive.change_from(driven, &[])?;
        Ok(Self::with(drive))
    }

    fn with(drive: Drive) -> Self {
        let mut held = Held::default();
        held.settle(drive.state().buttons_before);
        Self {
            drive,
            held,
            owed: 0,
            paused: true,
            refused: None,
        }
    }

    // ---- buttons ----

    /// These buttons went down. A press lasts at least one update, however soon the button is up again. Naming one that is down already,
    /// as a keyboard's repeat does, changes nothing. Left and right may both be down: the game's rule decides ([`Buttons::from_pad`]).
    ///
    /// After [`Status::Refused`], X and Y go on by themselves.
    pub fn press(&mut self, buttons: Buttons) {
        self.held.press(buttons);
        if buttons.has(Buttons::RESPAWN | Buttons::RESTART) {
            self.refused = None;
        }
    }

    pub fn release(&mut self, buttons: Buttons) {
        self.held.release(buttons);
    }

    /// The window lost the focus, or the keyboard goes elsewhere: nothing is held any more, and what no update has read yet is forgotten.
    pub fn release_all(&mut self) {
        self.held.release_all();
    }

    /// The buttons that are down now, whatever the next update reads of them.
    pub fn held(&self) -> Buttons {
        self.held.now
    }

    // ---- time ----

    /// Real time went by. Drives what is due, at most [`MOST_PER_TURN`] updates.
    pub fn turn(&mut self, elapsed: Duration) -> Turn {
        let mut turn = Turn::default();
        if self.status() != Status::Driving {
            return turn;
        }
        self.owed += elapsed.as_nanos() * u128::from(UPDATES);
        let due = self.owed / ONE_UPDATE;
        self.owed %= ONE_UPDATE;
        let now = due.min(MOST_PER_TURN as u128) as usize;
        turn.late = u32::try_from(due - now as u128).unwrap_or(u32::MAX);
        for _ in 0..now {
            match self.update() {
                Ok(events) => {
                    turn.events[turn.count] = events;
                    turn.count += 1;
                }
                Err(_) => {
                    self.owed = 0;
                    break;
                }
            }
        }
        turn
    }

    /// So much time has to go by until the next update is due. Before that [`Driver::turn`] changes nothing.
    pub fn until_next(&self) -> Duration {
        let nanos = (ONE_UPDATE - self.owed).div_ceil(u128::from(UPDATES));
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    /// One update with the buttons as they are, without any clock and also while paused: for scripts, tests, and going on step by step.
    pub fn update(&mut self) -> Result<Events, Stop> {
        let raw = self.held.take();
        let buttons = Buttons::from_pad(raw, self.drive.state().buttons_before);
        let mut result = self.drive.live(buttons, &mut ());
        if result == Err(Stop::Longest) && self.drive.attempts().len() > 1 {
            // Only one attempt has to fit into a ghost.
            self.drive.forget_earlier_attempts();
            result = self.drive.live(buttons, &mut ());
        }
        self.refused = match result {
            Err(stop @ (Stop::SixthNearPiece { .. } | Stop::Longest)) => Some(stop),
            _ => None,
        };
        result
    }

    pub fn status(&self) -> Status {
        match (self.drive.progress().stop, self.refused) {
            (Some(Stop::RaceOver), _) => Status::Over,
            _ if self.paused => Status::Paused,
            (_, Some(Stop::SixthNearPiece { piece })) => Status::Refused { piece },
            (_, Some(_)) => Status::Full,
            _ => Status::Driving,
        }
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Goes on. Buttons held by now count, except X, Y and R, which have to be pressed anew; what was pressed and let go meanwhile does not.
    /// After [`Status::Refused`] the same update is tried again.
    pub fn resume(&mut self) {
        if self.paused || self.refused.is_some() {
            self.held.settle(self.drive.state().buttons_before);
            self.owed = 0;
        }
        self.paused = false;
        self.refused = None;
    }

    /// Back by so many updates ([`Driver::updates_in`]), at most to the first one there is. Whatever was driven since is gone; a restart too, so
    /// this also undoes a Y pressed by mistake. A driver that was paused still is.
    pub fn back(&mut self, updates: usize) {
        let to = self.drive.progress().driven.saturating_sub(updates);
        // It cannot fail: the update is one of the drive's.
        let _ = self.drive.change_from(to, &[]);
        // From the last saved state up to there: fewer than 60 updates.
        self.drive.advance(usize::MAX);
        self.held.settle(self.drive.state().buttons_before);
        self.owed = 0;
        self.refused = None;
    }

    /// From the start, whatever the state: also after the race is over, when Y does nothing any more. Gives back all that was driven until now. A
    /// driver that was paused still is.
    pub fn restart(&mut self) -> Drive {
        let new = Drive::new(self.drive.world().clone(), RunStart::default());
        self.held.settle(new.state().buttons_before);
        self.owed = 0;
        self.refused = None;
        std::mem::replace(&mut self.drive, new)
    }

    /// The updates in this much real time, rounded to the nearest.
    pub fn updates_in(time: Duration) -> usize {
        let n = (time.as_nanos() * u128::from(UPDATES) + ONE_UPDATE / 2) / ONE_UPDATE;
        usize::try_from(n).unwrap_or(usize::MAX)
    }

    // ---- what there is to see ----

    /// Everything driven so far, for a ghost, a line or a timeline.
    pub fn drive(&self) -> &Drive {
        &self.drive
    }

    pub fn into_drive(self) -> Drive {
        self.drive
    }

    pub fn state(&self) -> &State {
        self.drive.state()
    }

    /// Where the race is, in the steps of a ghost: step *n* is what record *n* shows. Negative in the countdown. A test drive from the middle of a track
    /// ([`World::from_here`]) has none, and begins with 0.
    pub fn step(&self) -> i64 {
        let first = self.drive.attempt().first;
        (self.drive.progress().driven - first) as i64 - self.drive.world().countdown() as i64
    }
}
