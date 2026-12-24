//! Between the race, whose steps come when a picture is drawn, and a device that wants samples at any moment. [`Feed`] waits for a few
//! steps before it begins, which is the delay, bridges short gaps, and comes back to the same delay after them. Whatever begins or ends,
//! begins and ends with a short fade of everything at once, so nothing clicks.
//!
//! It runs on the sound device's thread: nothing here asks for memory after [`Feed::new`].

use std::collections::VecDeque;

use tmds_session::heard::{Heard, Sound};

use super::mixer::{Mixer, STEP};

/// Sounds in a step, at most: 32 with a place, and a few without.
const MOST: usize = 48;

/// What is heard in a step, all in one piece, so that it can be handed over without memory being asked for or given back.
#[derive(Clone, Copy)]
pub struct Step {
    len: u8,
    all: [Heard; MOST],
}

impl Step {
    pub fn new(heard: &[Heard]) -> Self {
        let nothing = Heard {
            play: 0,
            sound: Sound::Go,
            volume: 0,
            pan: 0,
            pitch: 0,
        };
        let mut all = [nothing; MOST];
        let len = heard.len().min(MOST);
        all[..len].copy_from_slice(&heard[..len]);
        Self {
            len: len as u8,
            all,
        }
    }

    pub fn heard(&self) -> &[Heard] {
        &self.all[..usize::from(self.len)]
    }
}

/// Steps that wait before the first sample is heard, while a race is watched: 67 ms.
pub const WATCHING: usize = 4;
/// The same for whoever drives, who feels a delay: 33 ms.
pub const DRIVING: usize = 2;
/// So many steps can wait at once.
const ROOM: usize = 16;
/// So many steps in a row more than wanted have to wait before one is left out. Each step says everything that is heard in it, so
/// nothing is missed but a sixtieth of a second.
const LONG: u32 = 8;
/// So many steps the last one is held when no new one comes. After that it fades.
const PATIENCE: usize = 6;
/// The length of a fade.
pub const FADE_S: f64 = 0.010;
/// While it waits, it looks for new steps after so many samples.
const LOOK: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Now {
    /// Silent until enough steps wait.
    Waiting,
    Playing,
    /// Fades. What comes meanwhile begins after that.
    Leaving,
}

/// See the module's text.
pub struct Feed {
    mixer: Mixer,
    now: Now,
    /// What sounded is over, and not only held up: once it has faded it is forgotten.
    over: bool,
    /// How many steps are to wait.
    delay: usize,
    waiting: VecDeque<Step>,
    last: Step,
    /// So often `last` has been held.
    held: usize,
    /// So many steps in a row too many have been waiting.
    long: u32,
    gain: f32,
    /// What a sample changes of `gain` in a fade.
    fade: f32,
    made: Vec<f32>,
    used: usize,
}

impl Feed {
    pub fn new(mixer: Mixer) -> Self {
        let rate = mixer.rate_hz();
        let step = (rate * STEP.0 / STEP.1).ceil() as usize + 1;
        Self {
            now: Now::Waiting,
            over: false,
            delay: WATCHING,
            waiting: VecDeque::with_capacity(ROOM + 1),
            last: Step::new(&[]),
            held: 0,
            long: 0,
            gain: 0.0,
            fade: (1.0 / (FADE_S * rate)) as f32,
            made: Vec::with_capacity(2 * step.max(LOOK)),
            used: 0,
            mixer,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.mixer.set_volume(volume);
    }

    /// How many steps are to wait: [`WATCHING`] or [`DRIVING`].
    pub fn set_delay(&mut self, steps: usize) {
        self.delay = steps.clamp(1, ROOM / 2);
    }

    /// What is heard in the next step.
    pub fn push(&mut self, step: Step) {
        if self.waiting.len() == ROOM {
            self.waiting.pop_front();
        }
        self.waiting.push_back(step);
    }

    /// Everything is over. What comes after this is another moment.
    pub fn silence(&mut self) {
        self.waiting.clear();
        self.over = true;
        if self.now == Now::Playing {
            self.now = Now::Leaving;
        }
    }

    /// The next two samples, left and right.
    pub fn next(&mut self) -> [f32; 2] {
        if self.now != Now::Playing && self.gain == 0.0 {
            if std::mem::take(&mut self.over) {
                self.mixer.clear();
            }
            if self.now == Now::Leaving {
                self.made.clear();
                self.now = Now::Waiting;
            }
        }
        if self.used >= self.made.len() {
            self.made.clear();
            self.used = 0;
            self.make();
        }
        self.gain = match self.now {
            Now::Playing => (self.gain + self.fade).min(1.0),
            _ => (self.gain - self.fade).max(0.0),
        };
        let at = self.used;
        self.used += 2;
        match self.made.get(at..at + 2) {
            Some(s) => [s[0] * self.gain, s[1] * self.gain],
            None => [0.0; 2],
        }
    }

    fn make(&mut self) {
        if self.now == Now::Waiting {
            if self.waiting.len() < self.delay {
                self.made.resize(2 * LOOK, 0.0);
                return;
            }
            (self.now, self.held, self.long) = (Now::Playing, 0, 0);
            // After a gap a crash goes on where it was held up. It does not begin again.
            if let Some(next) = self.waiting.front() {
                self.mixer.resume(next.heard());
            }
        }
        if self.now == Now::Playing {
            self.take();
        }
        self.mixer.step(self.last.heard(), &mut self.made);
    }

    /// Goes on to the next step.
    fn take(&mut self) {
        // After a hitch many steps come at once. The delay must not stay longer than it was.
        let is_long = self.waiting.len() > self.delay + 1;
        self.long = if is_long { self.long + 1 } else { 0 };
        if self.long >= LONG {
            self.waiting.pop_front();
            self.long = 0;
        }
        match self.waiting.pop_front() {
            Some(step) => (self.last, self.held) = (step, 0),
            None if self.held < PATIENCE => self.held += 1,
            None => self.now = Now::Leaving,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::mixer::tests::{ENGINE, RATE, bank, heard};
    use super::super::mixer::{Bank, Recording};
    use super::*;

    fn feed() -> Feed {
        Feed::new(Mixer::new(bank(), RATE, 1.0))
    }

    fn engine() -> Step {
        Step::new(&[heard(0, ENGINE, 127, 0, 0)])
    }

    /// The left side of so many steps from now on.
    fn samples(f: &mut Feed, steps: f64) -> Vec<f32> {
        let n = (steps * RATE * STEP.0 / STEP.1) as usize;
        (0..n).map(|_| f.next()[0]).collect()
    }

    /// The loudest of them.
    fn listen(f: &mut Feed, steps: f64) -> f32 {
        let all = samples(f, steps);
        all.iter().fold(0.0, |a, s| a.max(s.abs()))
    }

    fn roughest(all: &[f32]) -> f32 {
        let jump = |w: &[f32]| (w[1] - w[0]).abs();
        all.windows(2).map(jump).fold(0.0, f32::max)
    }

    #[test]
    fn it_begins_after_its_delay() {
        for delay in [WATCHING, DRIVING] {
            let mut f = feed();
            f.set_delay(delay);
            for _ in 0..delay - 1 {
                f.push(engine());
                assert_eq!(listen(&mut f, 1.0), 0.0);
            }
            f.push(engine());
            assert!(listen(&mut f, 1.9) > 0.2, "{delay}");
        }
    }

    #[test]
    fn it_bridges_a_gap_and_gives_up_on_a_long_one() {
        let mut f = feed();
        (0..WATCHING).for_each(|_| f.push(engine()));
        listen(&mut f, WATCHING as f64 + 1.0);
        assert!(listen(&mut f, 3.0) > 0.4, "held");
        listen(&mut f, 4.0);
        assert_eq!(listen(&mut f, 3.0), 0.0, "quiet");
        // It begins again with the same delay.
        f.push(engine());
        assert_eq!(listen(&mut f, 1.0), 0.0);
        (0..WATCHING).for_each(|_| f.push(engine()));
        assert!(listen(&mut f, 3.0) > 0.2);
    }

    /// A pause, a jump and a gap in the middle of a loud wave.
    #[test]
    fn nothing_clicks() {
        // What a wave of 100 Hz and this height rises by from sample to sample, and what a fade adds.
        let steepest = 0.5 * std::f32::consts::TAU * 100.0 / RATE as f32;
        let allowed = steepest * 1.35 + 0.5 / (FADE_S * RATE) as f32;
        let mut f = feed();
        let mut all = Vec::new();
        for round in 0..20 {
            (0..WATCHING + 3).for_each(|_| f.push(engine()));
            // Each time at another place of the wave.
            all.extend(samples(&mut f, 3.0 + f64::from(round) * 0.137));
            if round % 3 < 2 {
                f.silence();
            }
            if round % 3 == 1 {
                // Another moment: what follows is another sound.
                let other = Step::new(&[heard(9, ENGINE, 90, 30, 100)]);
                (0..WATCHING).for_each(|_| f.push(other));
            }
            all.extend(samples(&mut f, 14.0));
        }
        assert!(all.iter().any(|s| s.abs() > 0.4) && all.ends_with(&[0.0; 100]));
        assert!(roughest(&all) < allowed, "{}", roughest(&all));
        // It is quiet after the length of a fade.
        let mut f = feed();
        (0..8).for_each(|_| f.push(engine()));
        listen(&mut f, 3.0);
        f.silence();
        let after = samples(&mut f, 2.0);
        let last = after.iter().rposition(|s| *s != 0.0).expect("a fade");
        assert!((last as f64 / RATE - FADE_S).abs() < 0.001, "{last}");
    }

    /// After a hitch all its steps come at once. They do not stay in the way.
    #[test]
    fn the_delay_comes_back() {
        let mut f = feed();
        (0..WATCHING).for_each(|_| f.push(engine()));
        for _ in 0..30 {
            samples(&mut f, 1.0);
            f.push(engine());
        }
        let usual = f.waiting.len();
        assert!(
            (WATCHING - 1..=WATCHING + 1).contains(&usual),
            "{usual} wait"
        );
        // Nothing for eight steps, then all of them.
        samples(&mut f, 8.0);
        (0..8).for_each(|_| f.push(engine()));
        assert!(f.waiting.len() > WATCHING + 2);
        let mut took = 0;
        while f.waiting.len() > WATCHING + 1 {
            samples(&mut f, 1.0);
            f.push(engine());
            took += 1;
            assert!(took < 60, "a second is too long");
        }
        for _ in 0..200 {
            samples(&mut f, 1.0);
            f.push(engine());
            assert!((1..=WATCHING + 2).contains(&f.waiting.len()));
        }
    }

    #[test]
    fn it_asks_for_no_memory() {
        let env = tmds_core::pieces::Environment::Stadium;
        let music = heard(7, Sound::Music(env), 126, 0, 0);
        let mut f = Feed::new(Mixer::new(Arc::new(Bank::waves(env)), RATE, 1.0));
        // All there is that could grow. The music's notes and channels are of a fixed size.
        let room = |f: &Feed| {
            let made = (f.made.capacity(), f.made.as_ptr());
            (made, f.waiting.capacity(), f.mixer.room())
        };
        let before = room(&f);
        for i in 0..400u32 {
            for _ in 0..(i % 5) {
                let one = |k| heard(i * 60 + k, ENGINE, 90, 0, 0);
                let all = std::iter::once(music).chain((0..60).map(one));
                f.push(Step::new(&all.collect::<Vec<_>>()));
            }
            if i % 50 == 0 {
                f.silence();
            }
            listen(&mut f, 1.0);
        }
        assert_eq!(room(&f), before);
    }

    /// The page or the program was busy for a moment: a crash that was on its way is not heard twice.
    #[test]
    fn a_crash_across_a_gap_does_not_begin_again() {
        // Louder from sample to sample, so that each tells its place.
        let ramp: Vec<f32> = (0..RATE as usize).map(|i| i as f32 / RATE as f32).collect();
        let ramp = Recording {
            samples: ramp,
            rate_hz: RATE,
            loop_start: None,
        };
        let crash = Sound::Crash(0);
        let bank = Bank::made_up([(crash, ramp)]);
        let crash = |play| Step::new(&[heard(play, crash, 127, 0, 0)]);
        let last = |all: &[f32]| all.iter().copied().fold(0.0, f32::max);
        for silence in [false, true] {
            let mut f = Feed::new(Mixer::new(Arc::new(bank.clone()), RATE, 1.0));
            (0..WATCHING).for_each(|_| f.push(crash(1)));
            let before = last(&samples(&mut f, 20.0));
            assert!(before > 0.05);
            if silence {
                f.silence();
                samples(&mut f, 1.0);
            }
            (0..WATCHING).for_each(|_| f.push(crash(1)));
            samples(&mut f, 1.0);
            let after = samples(&mut f, 1.0)[0];
            if silence {
                assert!(after < 0.02, "another moment: from its beginning, {after}");
            } else {
                assert!(after > before * 0.9, "{after} after {before}");
            }
        }
    }

    #[test]
    fn the_volume_can_change_while_it_plays() {
        let mut f = feed();
        (0..WATCHING).for_each(|_| f.push(engine()));
        f.set_volume(0.0);
        listen(&mut f, 2.0);
        assert_eq!(listen(&mut f, 1.0), 0.0);
    }
}
