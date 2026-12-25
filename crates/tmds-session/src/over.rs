//! What the game shows for a moment at the start: 3, 2, 1, go over the picture, and the lamps of the start (`docs/formats/race-display.md`). Which
//! one belongs to a moment is told here; how it is drawn is the business of whoever draws.

use crate::names::GhostKey;
use crate::race_display::RaceDisplay;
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

/// Updates that a fade takes (`brightnessFadeUpdate`): 0 to `0x1000` by `0xF6`.
pub(crate) const FADE: i64 = 17;

/// How white the picture is so many updates after it began to fade from white, in sixteenths.
pub(crate) fn from_white(updates: i64) -> u8 {
    let left = 0x1000 - updates.clamp(0, FADE) * 0xF6;
    (left.max(0) >> 8) as u8
}

/// The same for a fade to white.
pub(crate) fn to_white(updates: i64) -> u8 {
    let so_far = updates.clamp(0, FADE) * 0xF6;
    (so_far.min(0x1000) >> 8) as u8
}

/// For whom a picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Somebody at the screen. A race that stands is there to be looked at: nothing blinks away. And white hides it only where it plays from its start,
    /// at the game's speed: not from whoever goes there step by step, jumps there, or looks at it slowly.
    Person,
    /// A film, whose pictures are made one by one: each hangs on its step alone, whether the clock runs or not. It does not come from white: that could only be
    /// at its beginning, and a white picture is what chats and folders would show of it.
    Film,
}

/// All that the game draws over the picture of a moment, the last one on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Over {
    pub display: Option<RaceDisplay>,
    pub sign: Option<StartSign>,
    /// See [`State::white`].
    pub white: u8,
}

impl State {
    /// `against`: see [`State::race_display`].
    pub fn over(&self, against: Option<GhostKey>, audience: Audience) -> Over {
        let mut over = Over {
            display: self.race_display(against),
            sign: self.start_sign(),
            white: self.white(),
        };
        if audience == Audience::Film {
            over.white = 0;
        } else {
            over.white = self.white_for_a_person();
            if let Some(d) = over.display.as_mut().filter(|_| self.stands()) {
                d.is_clock_seen = true;
            }
        }
        over
    }

    /// See [`Audience::Person`].
    pub(crate) fn white_for_a_person(&self) -> u8 {
        let t = &self.stage.transport;
        let at_start = self.step_shown() <= self.start().floor() as i64;
        let plays_from_there = t.speed == 1.0
            && if at_start {
                !self.stands()
            } else {
                t.from_start
            };
        if self.drive.is_on() || plays_from_there {
            self.white()
        } else {
            0
        }
    }

    /// The clock does not run: nobody has begun, somebody has paused, or it is over.
    pub fn stands(&self) -> bool {
        match self.drive.wheel() {
            Some(w) => !w.is_running(),
            None => !self.stage.transport.playing || self.waiting().is_some(),
        }
    }

    /// How white the picture is, from 0 to 16 sixteenths. A race that is watched comes from white at its start, as the game's replay does after a
    /// race; that hangs on the step alone. For whoever looks at it there are exceptions ([`Audience::Person`]). A drive begins without, as
    /// in the game, and goes to white and back after its end, where no steps go by any more.
    pub fn white(&self) -> u8 {
        if !self.doc.effect(Effect::Fades).on {
            return 0;
        }
        if self.drive.is_on() {
            return self.drive.wheel().map_or(0, crate::Wheel::white);
        }
        if self.focus().is_none() {
            return 0;
        }
        from_white(self.step_shown() - self.start().floor() as i64)
    }

    /// How many updates the sky has turned for at this moment: since the countdown began, whether there is one or not. `None` if it stands as it
    /// is in the track's file.
    pub fn sky_turned(&self) -> Option<u32> {
        let is_on = self.doc.effect(Effect::TurningSky).on && self.race.is_some();
        is_on.then(|| u32::try_from(self.step_shown() + crate::COUNTDOWN).unwrap_or(0))
    }

    /// The step that the picture shows.
    fn step_shown(&self) -> i64 {
        self.stage.transport.moment().floor() as i64
    }

    /// Whether there is a race and it begins with the countdown: always for whoever drives, for whoever watches if they want it, and while the
    /// timeline of a ghost with buttons is open.
    fn has_countdown(&self) -> bool {
        if self.drive.is_on() {
            return self.drive.wheel().is_some_and(|w| !w.is_from_here());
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
        // From the middle of a track nobody starts anything.
        let is_from_here = self.drive.wheel().is_some_and(crate::Wheel::is_from_here);
        let is_red = is_from_here || step <= 0 && !self.has_countdown();
        if !self.doc.effect(Effect::StartLamps).on || is_red {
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
    fn fades_take_seventeen_updates() {
        let from: Vec<u8> = (0..=FADE).map(from_white).collect();
        assert_eq!(
            from,
            [16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 0]
        );
        let to: Vec<u8> = (0..=FADE).map(to_white).collect();
        assert_eq!(
            to,
            [0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
        assert_eq!((from_white(-5), from_white(1000)), (16, 0));
    }

    #[test]
    fn a_race_that_is_played_from_its_start_comes_from_white() {
        let mut p = playback();
        let white = |p: &Playback| p.state().over(None, Audience::Person).white;
        // It waits there: one can see it.
        assert_eq!(white(&p), 0);
        p.play().expect("plays");
        // It has to wait until somebody sees it, and can be seen meanwhile.
        assert_eq!(p.state().waiting(), Some("hidden"));
        assert_eq!(white(&p), 0);
        p.advance(0.0);
        assert_eq!(white(&p), 16);
        p.advance(3.0 / 60.0);
        let now = white(&p);
        assert!((12..16).contains(&now));
        // A pause changes nothing, so going on does not flash.
        p.toggle();
        assert!(p.state().stands());
        assert_eq!(white(&p), now);
        p.toggle();
        assert_eq!(white(&p), now);
        p.advance(0.25);
        p.advance(0.25);
        assert_eq!(white(&p), 0);
        // From the middle on there is no fade, and neither is there one for whoever does not want it.
        p.seek(100.0);
        assert_eq!(white(&p), 0);
        p.seek(0.0);
        assert_eq!(white(&p), 16);
        set(&mut p, Effect::Fades, false);
        assert_eq!(white(&p), 0);
    }

    /// White is for whoever sees the race begin, not for whoever wants to see its first steps.
    #[test]
    fn white_hides_nothing_from_whoever_looks_closely() {
        let mut p = playback();
        let white = |p: &Playback| p.state().over(None, Audience::Person).white;
        // A jump into the first steps, and going on from there.
        p.seek(5.0);
        assert_eq!(white(&p), 0);
        p.play().expect("plays");
        p.advance(0.0);
        p.advance(2.0 / 60.0);
        assert!(p.state().white() > 0 && white(&p) == 0);
        // Slowly, however it begins.
        p.seek(0.0);
        p.speed(0.25);
        for _ in 0..20 {
            p.advance(1.0 / 60.0);
            assert_eq!(white(&p), 0);
        }
        // From the start at the game's speed, a step in between ends it.
        p.speed(1.0);
        p.seek(0.0);
        assert_eq!(white(&p), 16);
        p.advance(3.0 / 60.0);
        assert!(white(&p) > 10);
        p.step(1);
        assert_eq!(white(&p), 0);
        p.play().expect("goes on");
        p.advance(1.0 / 60.0);
        assert_eq!(white(&p), 0);
    }

    /// Whoever makes a film sets the clock and never plays: each picture hangs on its step.
    #[test]
    fn a_film_hangs_on_its_steps_alone() {
        let mut p = playback();
        let of = |p: &Playback, a| p.state().over(None, a);
        for step in 0..18 {
            p.seek(f64::from(step));
            assert!(p.state().stands());
            assert_eq!(p.state().white(), from_white(step.into()));
            assert_eq!(of(&p, Audience::Film).white, 0, "its first picture is seen");
        }
        // Whoever only looks at the start sees it, and so does whoever goes there step by step.
        p.seek(0.0);
        assert_eq!(of(&p, Audience::Person).white, 0);
        for _ in 0..10 {
            p.step(1);
            assert_eq!(of(&p, Audience::Person).white, 0);
        }
        // The final time blinks in the film, and can be read by whoever stops there.
        p.follow(tmds_core::ghosts::Medal::Gold);
        let (_, d) = p.state().focus().expect("gold");
        let finish = d.tick_of(d.splits.last().expect("the finish"));
        p.seek(finish + 12.0);
        let is_seen = |p: &Playback, a| of(p, a).display.expect("shown").is_clock_seen;
        assert!(!is_seen(&p, Audience::Film));
        assert!(is_seen(&p, Audience::Person));
        p.play().expect("plays");
        p.advance(0.0);
        assert!(!is_seen(&p, Audience::Person), "while it runs");
    }

    #[test]
    fn the_sky_goes_with_the_steps() {
        let mut p = playback();
        assert_eq!(p.state().sky_turned(), Some(181));
        p.seek(100.0);
        assert_eq!(p.state().sky_turned(), Some(281));
        set(&mut p, Effect::TurningSky, false);
        assert_eq!(p.state().sky_turned(), None);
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
