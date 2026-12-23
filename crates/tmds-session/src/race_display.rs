//! The numbers of the game's race display for a moment: clock, speed, lap, the split with its difference, and whether the final time is there or
//! just blinks away (`docs/formats/race-display.md` 5). They depend on nothing but the step, so a video has the same as the window. How they are
//! drawn is the business of whoever draws.

use tmds_core::ghosts::{Split, SplitPoint, split_difference};
use tmds_sim::Status;

use crate::names::GhostKey;
use crate::race::Driver;
use crate::session::State;
use crate::sounds::Effect;

/// Steps for which a split is there, that of the checkpoint included (`splitFrames`).
const SPLIT: i64 = 119;
/// The final time is there and away for so many steps in turn, for so long (`HudTimer::update`).
const BLINK: i64 = 10;
const BLINKS: i64 = 1000;

/// What the display says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceDisplay {
    /// The race time, fx32 raw seconds, stopped at the finish. `None` before the start.
    pub clock: Option<i32>,
    /// `false` while the final time blinks away.
    pub is_clock_seen: bool,
    pub kmh: i32,
    /// The lap it is in, and how many there are. The game shows them if there is more than one.
    pub lap: (i32, i32),
    pub split: Option<ShownSplit>,
}

/// The time at the last checkpoint, or at the finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownSplit {
    pub time_raw: i32,
    /// That minus the other ghost's time there, fx32 raw seconds: 0 or less is ahead. `None` without another ghost, or if it has none.
    pub gap_raw: Option<i32>,
}

impl ShownSplit {
    /// `since`: steps since then.
    fn at(split: &Split, since: i64, other: Option<&Driver>) -> Option<Self> {
        if !(0..SPLIT).contains(&since) {
            return None;
        }
        let theirs = other.and_then(|d| d.ghost.time_at(split.point));
        Some(Self {
            time_raw: i32::try_from(split.time_raw).unwrap_or(i32::MAX),
            gap_raw: theirs.map(|t| split_difference(split.time_raw, t).raw),
        })
    }
}

/// Whether the final time is there, so many steps after the finish.
fn is_seen(since: i64) -> bool {
    let n = since + 1;
    n >= BLINKS || n / BLINK % 2 == 0
}

impl State {
    /// The race display for the car that is driven, or else for the followed ghost; `None` if it is switched off, or without a car. `against`:
    /// the ghost that a watched one is compared with. A drive has its own ([`crate::Wheel::against`]). It hangs on the step alone; for whoever
    /// looks at a race that stands there is [`State::over`].
    pub fn race_display(&self, against: Option<GhostKey>) -> Option<RaceDisplay> {
        if !self.doc.effect(Effect::RaceDisplay).on {
            return None;
        }
        let driver = |k: GhostKey| self.race.as_ref()?.driver(k).map(AsRef::as_ref);
        if self.drive.is_on() {
            let w = self.drive.wheel()?;
            let step = w.step_now();
            let last = w.last_split();
            let finish = last.filter(|(s, _)| s.point == SplitPoint::Finish);
            // Once it is over the picture stands.
            let is_over = w.status() == Status::Over;
            return Some(RaceDisplay {
                clock: w.countdown().is_none().then(|| w.time_raw()),
                is_clock_seen: is_over || finish.is_none_or(|(_, at)| is_seen(step - at)),
                kmh: w.kmh(),
                lap: w.lap(),
                split: last.and_then(|(split, at)| {
                    ShownSplit::at(&split, step - at, w.against.and_then(driver))
                }),
            });
        }
        let (key, d) = self.focus()?;
        let own = self.own_ticks(key).floor();
        let live = d.live(own);
        let since = |s: &Split| (own - d.tick_of(s)) as i64;
        let last = live.passed.checked_sub(1).map(|i| &d.splits[i]);
        let finish = last.filter(|s| s.point == SplitPoint::Finish);
        // Where the timeline ends the race stands, and the time is to be read.
        let is_over = self.stage.transport.ticks() >= self.end();
        let lap = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        Some(RaceDisplay {
            clock: (own >= 0.0).then_some(live.raw),
            is_clock_seen: is_over || finish.is_none_or(|s| is_seen(since(s))),
            kmh: live.kmh,
            lap: (lap(live.lap.0), lap(live.lap.1)),
            split: last.filter(|_| own >= 0.0).and_then(|s| {
                let other = against.filter(|k| *k != key).and_then(driver);
                ShownSplit::at(s, since(s), other)
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::Medal;

    use super::*;
    use crate::made_up::playback;
    use crate::{EffectChange, EffectsSet, How};

    #[test]
    fn the_final_time_blinks() {
        // Ten updates each: it begins with the update of the finish, which counts already.
        for (since, seen) in [
            (0, true),
            (8, true),
            (9, false),
            (18, false),
            (19, true),
            (28, true),
            (29, false),
            (989, false),
            (998, false),
            (999, true),
            (1009, true),
            (100_000, true),
        ] {
            assert_eq!(is_seen(since), seen, "{since}");
        }
    }

    #[test]
    fn a_split_stays_for_two_seconds() {
        let split = Split {
            point: SplitPoint::Finish,
            time_raw: 4096,
        };
        let is_there = |since| ShownSplit::at(&split, since, None).is_some();
        assert_eq!([-1, 0, 118, 119].map(is_there), [false, true, true, false]);
    }

    #[test]
    fn a_watched_ghost_has_the_numbers_of_its_moment() {
        let mut p = playback();
        p.follow(Medal::Gold);
        let silver = Some(GhostKey::Medal(Medal::Silver));
        let (_, d) = p.state().focus().expect("gold");
        let d = std::sync::Arc::clone(d);
        let first = d.splits[0];
        let at = d.tick_of(&first);
        let look = |p: &crate::made_up::Playback| p.state().race_display(silver).expect("shown");
        p.seek(at - 1.0);
        assert_eq!(look(&p).split, None);
        p.seek(at);
        let now = look(&p);
        let live = d.live(at);
        assert_eq!((now.clock, now.kmh), (Some(live.raw), live.kmh));
        let split = now.split.expect("the first checkpoint");
        assert_eq!(split.time_raw, first.time_raw as i32);
        let theirs = p.state().race.as_ref().and_then(|r| r.driver(silver?));
        let theirs = theirs.and_then(|d| d.ghost.time_at(first.point));
        let gap = first.time_raw as i32 - theirs.expect("silver's time") as i32;
        assert_eq!(split.gap_raw, Some(gap));
        // Against nobody, and against itself, there is only the time.
        for alone in [None, Some(Medal::Gold.into())] {
            let split = p.state().race_display(alone).expect("shown").split;
            assert_eq!(split.expect("the first checkpoint").gap_raw, None);
        }
        // The numbers are the game's, but it does not show them for a ghost, nor the clock in this place.
        assert_eq!(p.state().how(Effect::RaceDisplay), How::PartlyOurs);
        assert!(!p.state().in_the_game(Effect::RaceDisplay));
        // At the end the time is to be read.
        let end = p.state().end();
        p.seek(end);
        assert!(look(&p).is_clock_seen);
        p.run(EffectsSet::one(
            Effect::RaceDisplay,
            EffectChange {
                on: Some(false),
                ..EffectChange::default()
            },
        ));
        assert_eq!(p.state().race_display(silver), None);
    }
}
