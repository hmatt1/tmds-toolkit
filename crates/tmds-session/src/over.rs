//! What the game shows for a moment at the start: 3, 2, 1, go over the picture, and the lamps of the start (`docs/formats/race-display.md`). Which
//! one belongs to a moment is told here; how it is drawn is the business of whoever draws.

use crate::session::State;
use crate::sounds::Effect;

/// A picture over the middle of the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StartSign {
    Three,
    Two,
    One,
    Go,
}

impl StartSign {
    pub const ALL: [Self; 4] = [Self::Three, Self::Two, Self::One, Self::Go];

    /// Steps for which "Go!" stays, that of the start included (`CountdownDisplay::update`).
    const GO: i64 = 60;

    /// The one of a step of the race. It changes in the step in which the countdown beeps. The game shows nothing in its very first update, at
    /// step -181; here the 3 is there as well, for whoever waits there.
    pub fn at(step: i64) -> Option<Self> {
        match step {
            ..-120 => Some(Self::Three),
            -120..-60 => Some(Self::Two),
            -60..0 => Some(Self::One),
            0..Self::GO => Some(Self::Go),
            _ => None,
        }
    }

    /// For people, and where the game's own picture cannot be shown.
    pub fn text(self) -> &'static str {
        match self {
            Self::Three => "3",
            Self::Two => "2",
            Self::One => "1",
            Self::Go => "Go!",
        }
    }
}

/// Which lamp of the start is lit. Not every start has lamps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StartLamp {
    #[default]
    Red,
    Amber,
    Green,
}

impl StartLamp {
    /// The one of a step of the race (`RaceState::updateCountdown`): red for 3 and 2, amber for 1, green from the start on.
    pub fn at(step: i64) -> Self {
        match step {
            ..-60 => Self::Red,
            -60..0 => Self::Amber,
            0.. => Self::Green,
        }
    }
}

impl State {
    /// The step that the picture shows.
    fn step_shown(&self) -> i64 {
        self.stage.transport.moment().floor() as i64
    }

    /// Whether there is a race and it begins with the countdown: always for whoever drives, for whoever watches if they want it, and while the
    /// timeline of a ghost with buttons is open.
    fn has_countdown(&self) -> bool {
        if self.drive.is_on() {
            return self.drive.wheel().is_some();
        }
        let race = self.race.as_ref();
        race.is_some_and(|r| r.countdown || r.countdown_of.is_some())
    }

    /// The sign over the picture, if there is one now.
    pub fn start_sign(&self) -> Option<StartSign> {
        // Without a car there is nothing to wait for.
        let is_seen = self.drive.is_on() || self.focus().is_some() && self.is_ready();
        let is_on = self.doc.effect(Effect::CountdownPictures).on && self.has_countdown();
        (is_on && is_seen)
            .then(|| StartSign::at(self.step_shown()))
            .flatten()
    }

    /// The lamp of the start. Without the countdown it is red until the race runs, also while a ghost that starts earlier is on its way.
    pub fn start_lamp(&self) -> StartLamp {
        let step = self.step_shown();
        if !self.doc.effect(Effect::StartLamps).on || step <= 0 && !self.has_countdown() {
            return StartLamp::Red;
        }
        StartLamp::at(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{Playback, playback};
    use crate::{EffectChange, EffectsSet, PlaybackSet};

    fn set(p: &mut Playback, e: Effect, on: bool) {
        let change = EffectChange {
            on: Some(on),
            ..EffectChange::default()
        };
        p.run(EffectsSet::one(e, change));
    }

    #[test]
    fn signs_and_lamps_change_with_the_beeps() {
        use StartLamp::{Amber, Green, Red};
        use StartSign::{Go, One, Three, Two};
        for (step, sign, lamp) in [
            (-181, Some(Three), Red),
            (-180, Some(Three), Red),
            (-121, Some(Three), Red),
            (-120, Some(Two), Red),
            (-61, Some(Two), Red),
            (-60, Some(One), Amber),
            (-1, Some(One), Amber),
            (0, Some(Go), Green),
            (59, Some(Go), Green),
            (60, None, Green),
        ] {
            assert_eq!(
                (StartSign::at(step), StartLamp::at(step)),
                (sign, lamp),
                "{step}"
            );
        }
    }

    #[test]
    fn whoever_watches_chooses() {
        let mut p = playback();
        // Without the countdown the race waits at step 0, and the lamp turns green when it runs.
        assert_eq!(p.state().start_sign(), None);
        assert_eq!(p.state().start_lamp(), StartLamp::Red);
        p.seek(1.0);
        assert_eq!(p.state().start_sign(), None);
        assert_eq!(p.state().start_lamp(), StartLamp::Green);
        p.run(PlaybackSet {
            countdown: Some(true),
            ..PlaybackSet::of()
        });
        p.seek(-30.0);
        assert_eq!(p.state().start_sign(), Some(StartSign::One));
        assert_eq!(p.state().start_lamp(), StartLamp::Amber);
        p.seek(0.0);
        assert_eq!(p.state().start_sign(), Some(StartSign::Go));
        assert_eq!(p.state().start_lamp(), StartLamp::Green);
        // Each has a switch of its own.
        set(&mut p, Effect::CountdownPictures, false);
        assert_eq!(p.state().start_sign(), None);
        assert_eq!(p.state().start_lamp(), StartLamp::Green);
        set(&mut p, Effect::StartLamps, false);
        assert_eq!(p.state().start_lamp(), StartLamp::Red);
        set(&mut p, Effect::CountdownPictures, true);
        assert_eq!(p.state().start_sign(), Some(StartSign::Go));
        // A track without a race waits for nobody.
        set(&mut p, Effect::StartLamps, true);
        assert_eq!(p.state().start_lamp(), StartLamp::Green);
        p.0.open_race(None);
        assert!(p.state().stage.transport.countdown);
        assert_eq!(p.state().start_lamp(), StartLamp::Red);
        assert_eq!(p.state().start_sign(), None);
    }
}
