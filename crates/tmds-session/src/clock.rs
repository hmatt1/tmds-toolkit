//! The one clock all ghosts share. It counts **steps**, one per record: a car stands where its record says, as in the game. Between
//! records it is moved on only in slow motion ([`Transport::interpolation`]).
//!
//! Real time comes from outside, in [`Transport::advance`]. The same calls give the same state.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::Deserialize;
use tmds_core::ghosts::{Interpolation, RECORDS_PER_SECOND, advance_ticks};

use crate::document::Document;
use crate::jobs::JobId;
use crate::names::GhostKey;
use crate::race::Race;
use crate::studio::{Picture, Report};

/// Playback speeds of the app's buttons, with their labels.
pub const SPEEDS: [(f64, &str); 5] = [
    (0.25, "1/4x"),
    (0.5, "1/2x"),
    (1.0, "1x"),
    (2.0, "2x"),
    (4.0, "4x"),
];
/// Longest time one turn moves the clock by, in seconds: after a pause (a hidden browser tab) the race goes on where it was. A
/// hidden window has a turn only every tenth of a second or so, which must not make a race that goes on there slower.
const LONGEST_SEEN: f64 = 0.25;
const LONGEST_HIDDEN: f64 = 1.0;

/// What playback does while nobody can see it: another view, a hidden tab, a panel in front, a picture that cannot be made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhenHidden {
    #[default]
    Run,
    Wait,
}

/// What the clock depends on, and what commands look things up in.
#[derive(Clone, Copy)]
pub(crate) struct Sight<'a> {
    pub race: Option<&'a Race>,
    pub doc: &'a Document,
    pub followed: GhostKey,
    pub selected: &'a BTreeSet<GhostKey>,
    /// The numbers of ghosts that are being imported, each with its job.
    pub coming: &'a BTreeMap<u32, JobId>,
    /// The last step of the longest try of the crowds, if there are any.
    pub crowds_end: Option<f64>,
}

impl Sight<'_> {
    pub fn is_ready(&self) -> bool {
        self.race.is_some_and(|r| r.is_ready(self.doc))
    }

    pub fn start(&self) -> f64 {
        self.race.map_or(0.0, |r| r.start(self.doc))
    }

    pub fn end(&self) -> f64 {
        let ghosts = self.race.map_or(0.0, |r| r.end(self.doc));
        self.crowds_end.map_or(ghosts, |c| c.max(ghosts))
    }

    /// Whether there is a ghost to be seen, or a crowd.
    pub fn anyone(&self) -> bool {
        self.crowds_end.is_some()
            || self
                .race
                .is_some_and(|r| r.focus(self.doc, self.followed).is_some())
    }

    fn any_on(&self) -> bool {
        self.crowds_end.is_some() || self.race.is_some_and(|r| r.on(self.doc).next().is_some())
    }
}

#[derive(Clone, Debug)]
pub struct Transport {
    pub playing: bool,
    pub speed: f64,
    /// Pictures between the steps at every speed. Whoever drives then sees each step one later.
    pub smooth: bool,
    /// The timeline begins with the countdown, [`crate::COUNTDOWN`] steps before the race clock.
    pub countdown: bool,
    ticks: f64,
    /// It has come here by playing from the start, and not by a step or a jump. A pause changes nothing.
    pub(crate) from_start: bool,
    pub when_hidden: WhenHidden,
    /// How often playing has begun with the wish to go behind the car. The camera's part of the view compares it.
    pub went_behind: u64,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: false,
            speed: 1.0,
            smooth: false,
            countdown: false,
            ticks: 0.0,
            from_start: false,
            when_hidden: WhenHidden::Run,
            went_behind: 0,
        }
    }
}

impl Transport {
    /// Another track: its ghosts wait at the start. The speed stays.
    pub(crate) fn rewind(&mut self, start: f64) {
        self.playing = false;
        self.ticks = start;
    }

    /// Somebody drives: the clock is where they are, or as much before it as is still to be shown of the last step.
    pub(crate) fn follow(&mut self, step: i64, to_go: f64) {
        self.playing = false;
        self.ticks = step as f64 - to_go;
    }

    pub fn ticks(&self) -> f64 {
        self.ticks
    }

    /// For a film: it is there now, and nothing has played.
    pub(crate) fn place(&mut self, ticks: f64) {
        self.ticks = ticks;
    }

    /// Between the records in slow motion or if somebody has asked for it, an addition of this viewer; else as the game.
    pub fn interpolation(&self) -> Interpolation {
        if self.speed < 1.0 || self.smooth {
            Interpolation::Linear
        } else {
            Interpolation::Off
        }
    }

    /// So long nothing moves while it plays. `None`: something moves all the time.
    pub(crate) fn rests(&self) -> Option<Duration> {
        if !self.playing || self.interpolation() != Interpolation::Off {
            return None;
        }
        let left = 1.0 - self.ticks.rem_euclid(1.0);
        Duration::try_from_secs_f64(left / (self.speed * RECORDS_PER_SECOND)).ok()
    }

    /// The clock as far as it can be seen: what the cars' places depend on.
    pub fn moment(&self) -> f64 {
        match self.interpolation() {
            Interpolation::Linear => self.ticks,
            Interpolation::Off => self.ticks.floor(),
        }
    }

    /// Goes to a moment, as far as there is one. The ghosts may not be there yet. While none is shown, the clock stays where it is:
    /// the next one that is switched on goes on from there.
    pub(crate) fn seek(&mut self, see: Sight<'_>, ticks: f64) {
        self.from_start = false;
        self.stay_within(see, ticks);
    }

    fn stay_within(&mut self, see: Sight<'_>, ticks: f64) {
        let ready = see.is_ready();
        if ready && !see.anyone() {
            return;
        }
        let end = if ready { see.end() } else { f64::MAX };
        self.ticks = advance_ticks(ticks, 0.0, 0.0, see.start()..=end);
    }

    /// Play; at the end, from the start.
    pub(crate) fn play(&mut self, see: Sight<'_>) {
        self.playing = true;
        if see.is_ready() && self.ticks >= see.end() {
            self.ticks = see.start();
        }
    }

    /// The timeline begins elsewhere now, at `start` and no longer at `was`. Whoever waits at its beginning still does.
    pub(crate) fn begins_at(&mut self, was: f64, start: f64) {
        if !self.playing && self.ticks == was {
            self.ticks = start;
        }
    }

    /// Something about the ghosts has changed: the race may be shorter now, and without any it stops.
    pub(crate) fn settle(&mut self, see: Sight<'_>) {
        self.playing &= see.any_on() && (see.anyone() || !see.is_ready());
        if see.race.is_some() {
            self.stay_within(see, self.ticks);
        }
    }

    /// Why the clock does not run, though it is playing.
    pub(crate) fn hindrance(&self, see: Sight<'_>, seen: Report) -> Option<&'static str> {
        let patient = self.when_hidden == WhenHidden::Wait;
        if !see.is_ready() || !see.anyone() || seen.picture == Some(Picture::Loading) {
            Some("loading")
        } else if seen.held {
            Some("held")
        } else if patient && seen.picture.is_none() {
            Some("hidden")
        } else if patient && seen.picture == Some(Picture::Unable) {
            Some("no_picture")
        } else {
            None
        }
    }

    /// Lets `seconds` go by. Whether anything has moved.
    pub(crate) fn advance(&mut self, see: Sight<'_>, seen: Report, seconds: f64) -> bool {
        if !self.playing || self.hindrance(see, seen).is_some() {
            return false;
        }
        let longest = match self.when_hidden {
            WhenHidden::Wait => LONGEST_SEEN,
            WhenHidden::Run => LONGEST_HIDDEN,
        };
        let before = self.moment();
        self.from_start |= self.ticks <= see.start();
        let end = see.end();
        self.ticks = advance_ticks(
            self.ticks,
            seconds.clamp(0.0, longest),
            self.speed,
            see.start()..=end,
        );
        if self.ticks >= end {
            self.playing = false;
        }
        self.moment() != before
    }
}
