//! Tries: how often somebody has begun on a track, and how far the last one has got that has not finished (`docs/studio/hunting.md` 6).
//!
//! **A try begins when the clock does.** Going back in time and the last checkpoint go on with the same one. X before the first checkpoint begins the race
//! anew, and so another try. What counts for nothing else is no try either ([`Wheel::counts`]), nor is a drive that goes on from another one.
//!
//! The session counts what is begun in this window. The host has the rest in its storage and says how many there were before ([`Session::set_tries_before`]).

use std::collections::BTreeMap;

use tmds_core::ghosts::{Split, SplitPoint, split_difference};
use tmds_core::tracks::{HudTime, TrackKind, TrackSource, TriggerKind};
use tmds_sim::ghost::is_one_go;

use crate::drive::{Driving, Wheel, points};
use crate::names::GhostKey;
use crate::score::HUNDREDTH;
use crate::session::{Session, State};

#[derive(Default)]
pub(crate) struct Tries {
    /// The person wants all three seconds after a restart as well.
    whole_countdown: bool,
    /// Begun in this window.
    here: BTreeMap<TrackSource, u32>,
    /// What there is besides on the track that the host has spoken of last. Below 0 if somebody has forgotten some of those that are counted here.
    before: Option<(TrackSource, i64)>,
}

impl Tries {
    /// How somebody wants to begin stays.
    pub fn forget(&mut self) {
        self.here.clear();
        self.before = None;
    }
}

/// How far a try has got that has not finished: the last place where the time was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Got {
    split: Split,
    /// Checkpoints of the lap it was in.
    passed: u32,
    is_one_go: bool,
}

/// The try before this one, if it has not finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastTry {
    pub number: u64,
    /// The lap it was in, from 1, and how many there are.
    pub lap: u32,
    pub laps: u32,
    /// The checkpoints of that lap that it has passed, and how many a lap has.
    pub passed: u32,
    pub of: u32,
    /// At the last of them, or at the end of the lap before: so much behind the person's best, or ahead of it if it is below 0. `None`: there is none to
    /// compare with, or the time does not count.
    pub behind: Option<i32>,
}

impl LastTry {
    /// "Try 36: to checkpoint 2 of 3" and below it "0:00.15 behind your best". `is_narrow`: "Checkpoint 2 of 3" and "0:00.15 behind", which does not
    /// reach the car on a phone.
    pub fn lines(&self, is_narrow: bool) -> Vec<String> {
        let Self {
            number,
            lap,
            laps,
            passed,
            of,
            behind,
        } = *self;
        let place = match (passed, laps, is_narrow) {
            // It has only just got into that lap.
            (0, _, true) => format!("End of lap {}", lap - 1),
            (0, ..) => format!("Try {number}: to the end of lap {}", lap - 1),
            (_, ..=1, true) => format!("Checkpoint {passed} of {of}"),
            (_, ..=1, false) => format!("Try {number}: to checkpoint {passed} of {of}"),
            (_, _, true) => format!("Lap {lap}, {passed} of {of}"),
            _ => format!("Try {number}: to checkpoint {passed} of {of} in lap {lap}"),
        };
        let beside = behind.map(|raw| {
            let time = HudTime::from_raw(raw.saturating_abs());
            match (raw, is_narrow) {
                // Less than the display shows.
                _ if raw.unsigned_abs() < HUNDREDTH => "as fast as your best".to_owned(),
                (1.., true) => format!("{time} behind"),
                (1.., false) => format!("{time} behind your best"),
                (_, true) => format!("{time} ahead"),
                (_, false) => format!("{time} ahead of your best"),
            }
        });
        [Some(place), beside].into_iter().flatten().collect()
    }
}

impl State {
    /// Whether the person wants only the last second of the countdown after a restart.
    pub fn wants_short_countdown(&self) -> bool {
        !self.tries.whole_countdown
    }

    /// Whether the person has ever begun a try on the open track, as far as anybody knows: in this window, or in those that the host has told of.
    pub fn has_tried_here(&self) -> bool {
        let Some(here) = self.race.as_ref().map(|r| r.source) else {
            return false;
        };
        self.tries.here.contains_key(&here) || self.tries_so_far().is_some_and(|n| n > 0)
    }

    /// All that were begun on the open track. `None`: the host has not said yet how many there were.
    fn tries_so_far(&self) -> Option<u64> {
        let here = self.race.as_ref()?.source;
        let (_, before) = self.tries.before.filter(|(track, _)| *track == here)?;
        let begun = self.tries.here.get(&here).copied().unwrap_or(0);
        let all = before.saturating_add(begun.into()).max(0);
        Some(all.unsigned_abs())
    }

    /// The tries that were begun in this window, by their tracks.
    pub fn tries_here(&self) -> &BTreeMap<TrackSource, u32> {
        &self.tries.here
    }

    /// Which try the person is at, or is about to begin, from 1. `None`: it is none, or the host has not said yet how many there were.
    pub fn this_try(&self) -> Option<u64> {
        let w = self.drive.wheel().filter(|w| w.is_a_try())?;
        let all = self.tries_so_far()? + u64::from(!w.is_counted);
        // Another window may have forgotten all of them while this one is on the way.
        Some(all.max(1))
    }

    /// How far the one before has got.
    pub fn last_try(&self) -> Option<LastTry> {
        let number = self.this_try()?.checked_sub(1).filter(|n| *n > 0)?;
        let race = self.race.as_ref()?;
        let w = self.drive.wheel()?;
        let got = w.last_got?;
        let laps = w.lap().1.unsigned_abs();
        let lap = match got.split.point {
            SplitPoint::Checkpoint { lap, .. } => lap + 1,
            SplitPoint::LapEnd { lap } => lap + 2,
            SplitPoint::Finish => laps,
        };
        let triggers = w.world().track.triggers.iter();
        let is_checkpoint = |k: &TriggerKind| matches!(k, TriggerKind::Checkpoint { .. });
        let of = triggers.filter(|t| is_checkpoint(&t.kind)).count();
        let best = || {
            // On a platform track the time says nothing, and nobody can drive again what somebody has gone back in.
            let counts = race.source.kind != TrackKind::Platform && got.is_one_go;
            let best = self.my_best().filter(|_| counts)?.ghost?;
            let best = race.driver(GhostKey::Number(best))?;
            let theirs = best.ghost.time_at(got.split.point)?;
            Some(split_difference(got.split.time_raw, theirs).raw)
        };
        Some(LastTry {
            number,
            lap,
            laps,
            passed: got.passed,
            of: u32::try_from(of).unwrap_or(u32::MAX),
            behind: best(),
        })
    }
}

impl Session {
    /// As the person has chosen it: only the last second of the countdown after a restart, or all of it.
    pub fn want_short_countdown(&mut self, yes: bool) {
        let s = self.state_mut();
        if s.tries.whole_countdown == yes {
            s.tries.whole_countdown = !yes;
            s.revision += 1;
        }
    }

    /// How many tries the person has begun on this track besides those of this window ([`State::tries_here`]).
    pub fn set_tries_before(&mut self, track: TrackSource, before: i64) {
        let s = self.state_mut();
        if s.tries.before != Some((track, before)) {
            s.tries.before = Some((track, before));
            s.revision += 1;
        }
    }

    /// Adds what has been begun at the wheel since the last time.
    pub(crate) fn count_tries(&mut self) {
        let s = self.state_mut();
        let (Some(race), Driving::At(w)) = (&s.race, &mut s.drive) else {
            return;
        };
        let new = std::mem::take(&mut w.new_tries);
        if new > 0 {
            let all = s.tries.here.entry(race.source).or_default();
            *all = all.saturating_add(new);
            s.revision += 1;
        }
    }
}

impl Wheel {
    /// Whether this drive is one: it counts, and it does not go on from another.
    pub(crate) fn is_a_try(&self) -> bool {
        self.counts() && self.not_in_one_go & tmds_sim::ghost::FROM_ANOTHER == 0
    }

    /// The clock begins.
    pub(crate) fn begins_a_try(&mut self) {
        if !self.is_counted && self.is_a_try() {
            self.is_counted = true;
            self.new_tries += 1;
        }
    }

    /// The race begins anew: the attempt with these updates is over. To be called before anything is forgotten of how it was driven. In the countdown
    /// there is no new one yet, and what was said of the one before stays.
    pub(crate) fn ends_a_try(&mut self, updates: std::ops::Range<usize>) {
        if std::mem::take(&mut self.is_counted) {
            self.last_got = self.got_in(updates);
        }
    }

    /// `None`: it has not got to any place, or to the finish.
    fn got_in(&self, updates: std::ops::Range<usize>) -> Option<Got> {
        let marks = self.drive().marks().iter();
        let (mut last, mut passed) = (None, 0);
        for m in marks.filter(|m| updates.contains(&m.update)) {
            for s in points(self.world(), &m.events) {
                match s.point {
                    SplitPoint::Finish => return None,
                    SplitPoint::LapEnd { .. } => passed = 0,
                    SplitPoint::Checkpoint { .. } => passed += 1,
                }
                last = Some(s);
            }
        }
        last.map(|split| Got {
            split,
            passed,
            is_one_go: is_one_go(self.not_in_one_go),
        })
    }
}
