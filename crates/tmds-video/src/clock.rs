//! The film's clock: which moment of the race a picture shows, and which samples of sound belong to it.
//!
//! All of it is counted in whole numbers from the picture's or the sample's own number, and never added up. So nothing drifts, however long
//! the film is.

/// Samples of sound a second.
pub const SAMPLE_RATE: u32 = 48_000;

/// Updates of the race in a second, about 59.83: the DS's own clock, and how many of its beats a picture takes.
pub const UPDATES: Ratio = Ratio {
    num: 33_513_982,
    den: 560_190,
};

/// A fraction of two whole numbers above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    pub num: u32,
    pub den: u32,
}

impl Ratio {
    /// In its smallest form. `None` if a part of it is 0.
    #[must_use]
    pub fn new(num: u32, den: u32) -> Option<Self> {
        let (mut a, mut b) = (num, den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        (num != 0 && den != 0).then(|| Self {
            num: num / a,
            den: den / a,
        })
    }

    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
}

/// An exact moment of the race: `step`, and `part / of` of the way to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub step: i64,
    pub part: u64,
    pub of: u64,
}

impl Moment {
    /// In steps, as [`tmds-session`](https://github.com/hmatt1/tmds-toolkit) counts them.
    #[must_use]
    pub fn steps(self) -> f64 {
        self.step as f64 + self.part as f64 / self.of as f64
    }
}

/// See the module's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    from: i64,
    to: i64,
    rate: Ratio,
}

/// `a / b`, rounded up.
fn up(a: u128, b: u128) -> u64 {
    a.div_ceil(b) as u64
}

impl Clock {
    /// A film of the steps `from` to `to`, the end excluded, with `rate` pictures a second. Backwards is empty.
    #[must_use]
    pub fn new(from: i64, to: i64, rate: Ratio) -> Self {
        let to = to.max(from);
        Self { from, to, rate }
    }

    #[must_use]
    pub fn rate(&self) -> Ratio {
        self.rate
    }

    /// The moment `time / per_second` seconds after the film's beginning.
    fn moment(&self, time: u128, per_second: u128) -> Moment {
        let of = per_second * u128::from(UPDATES.den);
        let all = time * u128::from(UPDATES.num);
        Moment {
            step: self.from + (all / of) as i64,
            part: (all % of) as u64,
            of: of as u64,
        }
    }

    /// How many pictures the film has: all whose moment is before the end.
    #[must_use]
    pub fn pictures(&self) -> u64 {
        let steps = u128::from(self.to.abs_diff(self.from));
        up(
            steps * u128::from(UPDATES.den) * u128::from(self.rate.num),
            u128::from(UPDATES.num) * u128::from(self.rate.den),
        )
    }

    /// What picture `n` shows.
    #[must_use]
    pub fn picture(&self, n: u64) -> Moment {
        self.moment(
            u128::from(n) * u128::from(self.rate.den),
            self.rate.num.into(),
        )
    }

    /// How many samples of sound the film has. The last one is within half a sample of the last picture's end.
    #[must_use]
    pub fn samples(&self) -> u64 {
        self.sample_at(self.pictures())
    }

    /// The sample that is heard when picture `n` appears, to the nearest.
    #[must_use]
    pub fn sample_at(&self, n: u64) -> u64 {
        let num = u128::from(self.rate.num);
        let time = u128::from(n) * u128::from(SAMPLE_RATE) * u128::from(self.rate.den);
        ((2 * time + num) / (2 * num)) as u64
    }

    /// The moment at which sample `k` is heard.
    #[must_use]
    pub fn sample(&self, k: u64) -> Moment {
        self.moment(k.into(), SAMPLE_RATE.into())
    }

    /// The first sample that belongs to `step`: what happens in that step is heard from here on. The samples of a step are those from here to
    /// where the next step begins. A step before the film has the film's first one.
    #[must_use]
    pub fn first_sample_of(&self, step: i64) -> u64 {
        let steps = u128::try_from(i128::from(step) - i128::from(self.from)).unwrap_or(0);
        up(
            steps * u128::from(SAMPLE_RATE) * u128::from(UPDATES.den),
            UPDATES.num.into(),
        )
    }

    /// How long the film is.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.pictures() as f64 / self.rate.as_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn per_second(num: u32) -> Ratio {
        Ratio { num, den: 1 }
    }

    #[test]
    fn fractions_are_made_small() {
        assert_eq!(Ratio::new(60_000, 1000), Some(per_second(60)));
        assert_eq!(
            Ratio::new(30_000, 1001),
            Some(Ratio {
                num: 30_000,
                den: 1001
            })
        );
        assert_eq!((Ratio::new(0, 1), Ratio::new(1, 0)), (None, None));
        assert!((UPDATES.as_f64() - 59.8261).abs() < 1e-5);
    }

    /// One second is 59 whole steps and a known part of the next, at every rate; an hour is 3600 times that, to the last bit.
    #[test]
    fn a_picture_shows_the_same_moment_however_late_it_comes() {
        for rate in [24, 25, 30, 50, 60, 120] {
            let c = Clock::new(0, 1 << 40, per_second(rate));
            for seconds in [1, 60, 3600, 100_000_u64] {
                let m = c.picture(seconds * u64::from(rate));
                let all = u128::from(seconds) * 33_513_982;
                assert_eq!(m.step as u128, all / 560_190);
                // The same fraction, written with other numbers.
                assert_eq!(
                    u128::from(m.part) * 560_190,
                    all % 560_190 * u128::from(m.of)
                );
            }
        }
    }

    #[test]
    fn at_the_games_own_rate_every_picture_is_a_step() {
        let own = Ratio::new(UPDATES.num, UPDATES.den).expect("a rate");
        let c = Clock::new(-181, 419, own);
        assert_eq!(c.pictures(), 600);
        for n in [0, 1, 181, 599] {
            let m = c.picture(n);
            assert_eq!((m.step, m.part), (n as i64 - 181, 0));
        }
    }

    #[test]
    fn the_last_picture_is_the_last_one_before_the_end() {
        for (from, to, rate) in [(0, 1, 30), (-181, 0, 60), (100, 3690, 60), (5, 7, 120)] {
            let c = Clock::new(from, to, per_second(rate));
            let n = c.pictures();
            assert!(c.picture(n - 1).step < to, "{from} {to} {rate}");
            assert!(c.picture(n).step >= to, "{from} {to} {rate}");
            assert_eq!(c.picture(0).steps(), from as f64);
        }
        assert_eq!(Clock::new(5, 5, per_second(60)).pictures(), 0);
        assert_eq!(Clock::new(9, 5, per_second(60)).pictures(), 0);
    }

    /// The samples of the steps follow each other without a gap, and each lies in its step.
    #[test]
    fn a_step_begins_with_its_first_sample() {
        let c = Clock::new(-7, 1 << 40, per_second(60));
        for step in (-7..2000).chain(20_000_000..20_002_000) {
            let first = c.first_sample_of(step);
            assert_eq!(c.sample(first).step, step);
            if first > 0 {
                assert_eq!(c.sample(first - 1).step, step - 1);
            }
        }
        assert_eq!(c.first_sample_of(-100), 0);
    }

    /// Sound and pictures part by half a sample at most, after ten hours as at the start.
    #[test]
    fn sound_keeps_step_with_the_pictures() {
        for rate in [
            per_second(60),
            Ratio {
                num: 30_000,
                den: 1001,
            },
            UPDATES,
        ] {
            let c = Clock::new(0, 1 << 40, rate);
            for n in [0, 1, 7, 599, 18_000, 2_160_000] {
                let (p, s) = (c.picture(n), c.sample(c.sample_at(n)));
                let apart = (p.step - s.step) as f64 + p.part as f64 / p.of as f64
                    - s.part as f64 / s.of as f64;
                let half = UPDATES.as_f64() / f64::from(SAMPLE_RATE) / 2.0;
                assert!(apart.abs() <= half * 1.000_001, "{rate:?} {n}: {apart}");
            }
        }
    }
}
