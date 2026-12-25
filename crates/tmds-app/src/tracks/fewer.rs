//! Fewer pixels for a device that is too slow for all of them (`docs/studio/touch.md`): when to begin with that, and when to stop. What is drawn with fewer is
//! the track alone; what lies over it keeps all of its pixels ([`tmds_render::Renderer::create_target_shown`]).
//!
//! It goes down quickly, after one slow second, and up only where a try begins. A slow picture can have other reasons: a battery that is spared, a slow
//! processor. So it looks whether fewer pixels help, and if they don't it goes back to all of them and leaves it at that for a while.

/// Of the pixels in each direction.
const SHARES: [f32; 3] = [1.0, 0.75, 0.5];
/// A picture that takes longer than this is slow (s). Screens with 50 pictures a second are not.
const SLOW: f64 = 0.022;
/// Longer is no picture that took its time, but a window that nobody saw.
const AWAY: f64 = 0.5;
/// So long it looks before it does something. So a single stumble changes nothing.
const LOOKS: f64 = 1.0;
/// After a change the first pictures don't count: the new one has to be made.
const SETTLES: f64 = 0.25;
/// Fewer pixels help if a picture takes no more than this share of the time it took before.
const HELPS: f64 = 0.9;
/// So long it has to be fast before it tries more again, at first.
const STAYS: f64 = 20.0;
/// So long it leaves it at that if they don't help, at first.
const RESTS: f64 = 60.0;
/// So long it is said that there are fewer.
const SAYS: f64 = 5.0;
/// Each time in vain makes both twice as long, up to this many times.
const MOST: f64 = 16.0;

/// What there is to see in this picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    /// Somebody drives, or watches a race that runs. Else there is time for all pixels.
    pub is_on: bool,
    /// And it does not wait.
    pub runs: bool,
    /// A try has just begun: nobody looks closely at the picture then.
    pub begins: bool,
}

#[derive(Default)]
pub struct Fewer {
    level: usize,
    /// Of the pictures it looks at: how long they took together, the slow ones, and how many there were.
    seen: [f64; 2],
    count: u32,
    settles: f64,
    /// How long a picture took with all pixels, while it is not known if fewer help.
    before: Option<f64>,
    /// How long it has been fast.
    fast: f64,
    /// Still so long it leaves it at that.
    rests: f64,
    /// How often going up was in vain, and how often going down.
    in_vain: [u32; 2],
    has_gone_up: bool,
    is_on: bool,
    /// Fewer pixels have helped, and since then the race has run for so long.
    helps: bool,
    told: f64,
}

fn times(n: u32) -> f64 {
    f64::from(1u32 << n.min(8)).min(MOST)
}

impl Fewer {
    /// Of the pixels in each direction. All of them while nothing runs.
    pub fn share(&self) -> f32 {
        if self.is_on { SHARES[self.level] } else { 1.0 }
    }

    /// That fewer pixels help is said once, and only if they do.
    pub fn is_news(&self) -> bool {
        self.helps && self.told < SAYS
    }

    /// After a picture that took `passed` seconds.
    pub fn turn(&mut self, passed: f64, now: Now) {
        self.is_on = now.is_on;
        if now.begins && self.level > 0 && self.before.is_none() {
            let [up, _] = self.in_vain;
            if self.fast >= STAYS * times(up) {
                self.go(self.level - 1);
                self.has_gone_up = true;
            }
        }
        if !now.runs || !(0.0..AWAY).contains(&passed) {
            self.look_anew();
            return;
        }
        self.told += if self.helps { passed } else { 0.0 };
        if self.settles > 0.0 {
            self.settles -= passed;
            return;
        }
        self.rests = (self.rests - passed).max(0.0);
        self.seen[0] += passed;
        self.seen[1] += if passed > SLOW { passed } else { 0.0 };
        self.count += 1;
        if self.seen[0] < LOOKS {
            return;
        }
        let ([all, slow], each) = (self.seen, self.seen[0] / f64::from(self.count));
        self.look_anew();
        self.fast = if slow < all * 0.05 {
            self.fast + all
        } else {
            0.0
        };
        // It could do with more for a while: what comes now is something new.
        self.has_gone_up &= self.fast < STAYS;
        self.decide(slow > all * 0.5, each);
    }

    fn decide(&mut self, is_slow: bool, each: f64) {
        let is_least = self.level + 1 == SHARES.len();
        match self.before {
            // Still slow, and there are fewer yet.
            Some(_) if is_slow && !is_least => self.go(self.level + 1),
            Some(before) => {
                self.before = None;
                if each < before * HELPS {
                    self.helps = true;
                } else {
                    self.rests = RESTS * times(self.in_vain[1]);
                    self.in_vain[1] += 1;
                    self.go(0);
                }
            }
            None if is_slow && !is_least && self.rests == 0.0 => {
                self.in_vain[0] += u32::from(std::mem::take(&mut self.has_gone_up));
                self.before = Some(each);
                self.go(self.level + 1);
            }
            None => {}
        }
    }

    fn go(&mut self, level: usize) {
        self.level = level;
        self.settles = SETTLES;
        self.fast = 0.0;
        self.look_anew();
    }

    fn look_anew(&mut self) {
        (self.seen, self.count) = ([0.0; 2], 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNS: Now = Now {
        is_on: true,
        runs: true,
        begins: false,
    };

    /// A device: how long a picture takes with this share of the pixels.
    fn drive(f: &mut Fewer, seconds: f64, device: impl Fn(f64) -> f64) -> Vec<f32> {
        let (mut gone, mut all) = (0.0, vec![f.share()]);
        while gone < seconds {
            let passed = device(f64::from(f.share()));
            f.turn(passed, RUNS);
            gone += passed;
            if all.last() != Some(&f.share()) {
                all.push(f.share());
            }
        }
        all
    }

    fn begins(f: &mut Fewer) {
        let now = Now {
            begins: true,
            ..RUNS
        };
        f.turn(1.0 / 60.0, now);
    }

    /// On a screen with 60 pictures a second, each takes a whole number of its turns.
    fn on_screen(needs: f64) -> f64 {
        (needs * 60.0 - 1e-6).ceil().max(1.0) / 60.0
    }

    #[test]
    fn a_fast_device_has_all_pixels() {
        for rate in [50.0, 59.94, 60.0, 90.0, 120.0, 144.0] {
            assert_eq!(drive(&mut Fewer::default(), 600.0, |_| 1.0 / rate), [1.0]);
        }
        // Stumbles, a window that nobody saw for a while, and a race that waits.
        let mut f = Fewer::default();
        for n in 0..6000 {
            let passed = match n % 100 {
                0 => 0.2,
                50 => 5.0,
                _ => 1.0 / 60.0,
            };
            f.turn(passed, RUNS);
            f.turn(
                0.1,
                Now {
                    runs: false,
                    ..RUNS
                },
            );
        }
        assert_eq!(f.share(), 1.0);
        assert!(!f.is_news());
    }

    #[test]
    fn a_very_slow_one_counts_as_well() {
        // Four pictures a second.
        assert_eq!(
            drive(&mut Fewer::default(), 60.0, |s| 0.15 + 0.12 * s * s),
            [1.0, 0.75, 0.5]
        );
    }

    #[test]
    fn a_slow_one_gets_fewer_and_keeps_them() {
        // Most of the time goes into the pixels.
        let device = |ms: f64| move |share: f64| on_screen(0.002 + ms / 1000.0 * share * share);
        let mut f = Fewer::default();
        assert_eq!(
            drive(&mut f, 1.1, device(24.0)),
            [1.0, 0.75],
            "within a second"
        );
        assert!(!f.is_news(), "nobody knows yet if they help");
        assert_eq!(drive(&mut f, 1.5, device(24.0)), [0.75]);
        assert!(f.is_news());
        assert_eq!(drive(&mut f, 300.0, device(24.0)), [0.75], "and stays so");
        assert!(!f.is_news(), "once");
        let mut f = Fewer::default();
        assert_eq!(drive(&mut f, 300.0, device(55.0)), [1.0, 0.75, 0.5]);
        // Nothing runs: all pixels, and fewer again when it goes on.
        f.turn(0.1, Now::default());
        assert_eq!(f.share(), 1.0);
        f.turn(0.1, RUNS);
        assert_eq!(f.share(), 0.5);
        // While it waits it stays as it is, or the picture would jump with each pause.
        f.turn(
            0.1,
            Now {
                runs: false,
                ..RUNS
            },
        );
        assert_eq!(f.share(), 0.5);
    }

    /// The battery is spared, or the processor is slow: then the picture is not made worse for nothing.
    #[test]
    fn what_does_not_help_is_taken_back() {
        let mut f = Fewer::default();
        assert_eq!(drive(&mut f, 55.0, |_| 1.0 / 30.0), [1.0, 0.75, 0.5, 1.0]);
        assert!(!f.is_news(), "nothing to say");
        // Tried again now and then, always less often.
        let changes = drive(&mut f, 1800.0, |_| 1.0 / 30.0).len();
        assert!(changes <= 1 + 3 * 5, "{changes}");
    }

    #[test]
    fn it_goes_up_only_where_a_try_begins() {
        let mut f = Fewer::default();
        let slow = |share: f64| on_screen(0.028 * share * share);
        let fast = |_: f64| 1.0 / 60.0;
        drive(&mut f, 5.0, slow);
        assert_eq!(f.share(), 0.75);
        begins(&mut f);
        assert_eq!(f.share(), 0.75, "too soon");
        assert_eq!(drive(&mut f, 25.0, fast), [0.75], "not in the middle of it");
        begins(&mut f);
        assert_eq!(f.share(), 1.0);
        assert_eq!(drive(&mut f, 60.0, fast), [1.0]);
        // Up in vain: the next time it waits twice as long.
        drive(&mut f, 5.0, slow);
        drive(&mut f, 25.0, slow);
        begins(&mut f);
        assert_eq!(drive(&mut f, 5.0, slow), [1.0, 0.75]);
        drive(&mut f, 25.0, slow);
        begins(&mut f);
        assert_eq!(f.share(), 0.75);
        drive(&mut f, 20.0, slow);
        begins(&mut f);
        assert_eq!(f.share(), 1.0);
    }
}
