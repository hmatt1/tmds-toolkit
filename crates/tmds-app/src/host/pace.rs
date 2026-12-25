//! Even time out of measured time. A screen shows its pictures at even distances, but the moments at which the app is asked for them tremble by
//! up to some milliseconds. Going by those, a race of 59.83 updates per second on a screen with 60 pictures has now and then no update in a
//! picture and two in the next, which looks like a stumble. So each picture gets the screen's own distance, and what that is off from the real
//! time is made good a little at a time. No time is lost or added.

/// Longer than this is no distance between two pictures: a hidden window, a computer that slept.
const GAP: f64 = 0.1;
/// Pictures over which the distance is averaged.
const AVERAGE: f64 = 64.0;
/// The part of what is off that is made good with each picture.
const SHARE: f64 = 1.0 / 64.0;
/// As far off as this, in pictures, it is made good at once.
const FAR: f64 = 1.5;

/// Nearer to the last one than this part of the distance, it is the same picture again.
const SAME: f64 = 0.25;

#[derive(Default)]
pub struct Pace {
    /// The distance between two pictures, in seconds.
    period: f64,
    /// Pictures it is averaged over so far.
    seen: f64,
    /// Real time that has not been given yet; below 0 if too much has.
    owed: f64,
    /// Since the last new picture.
    since: f64,
}

impl Pace {
    /// The time for this picture, after `passed` seconds of real time.
    pub fn next(&mut self, passed: f64) -> f64 {
        if !(0.0..GAP).contains(&passed) {
            let all = (passed + self.owed).max(0.0);
            *self = Self::default();
            return all;
        }
        if self.seen == 0.0 {
            // Without a distance there is none to go by yet.
            (self.period, self.seen) = (passed, f64::from(u8::from(passed > 0.0)));
            return passed;
        }
        self.owed += passed;
        self.since += passed;
        if self.since < self.period * SAME {
            // The app was drawn twice for one picture. What little has passed comes with the next one.
            return 0.0;
        }
        let passed = std::mem::take(&mut self.since);
        // More than one if a picture was left out: that time is over, too.
        let pictures = (passed / self.period).round().clamp(1.0, 8.0);
        let one = passed / pictures;
        self.seen = (self.seen + 1.0).min(AVERAGE);
        self.period += (one.clamp(self.period * 0.5, self.period * 2.0) - self.period) / self.seen;
        let even = self.period * pictures;
        let off = self.owed - even;
        let far = off.abs() > self.period * FAR;
        let out = (even + if far { off } else { off * SHARE }).max(0.0);
        self.owed -= out;
        out
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    const UPDATES: f64 = tmds_sim::driver::UPDATES as f64 / tmds_sim::driver::IN_SECONDS as f64;

    /// Something like dice, the same each time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// The moments of pictures: `rate` a second, each asked for up to `late` seconds after its time, a few much later.
    fn moments(rate: f64, late: f64, seconds: f64) -> Vec<f64> {
        let mut dice = Dice(0x1234_5678_9ABC_DEF1);
        let at = |i: usize| i as f64 / rate;
        let all = 0..(rate * seconds) as usize;
        all.map(|i| {
            let rare = if dice.roll() < 0.01 { 2.0 } else { 1.0 };
            at(i) + dice.roll() * late * rare
        })
        .collect()
    }

    /// How many updates each picture gets.
    fn updates(moments: &[f64], mut time: impl FnMut(f64) -> f64) -> Vec<usize> {
        let mut owed = 0.0;
        let mut one = |w: &[f64]| {
            owed += time(w[1] - w[0]) * UPDATES;
            let n = f64::floor(owed);
            owed -= n;
            n as usize
        };
        moments.windows(2).map(&mut one).collect()
    }

    /// When each update is shown, and how many pictures were painted for it. `rests`: none is painted before something can have moved, as on phones
    /// (`Host::goes_on`).
    fn shown(rate: f64, late: f64, rests: bool) -> (Vec<f64>, usize) {
        let early = crate::host::EARLY.as_secs_f64();
        let (mut p, mut owed, mut all, mut pictures) = (Pace::default(), 0.0, Vec::new(), 0);
        let (mut last, mut wakes) = (0.0, 0.0);
        for t in moments(rate, late, 60.0) {
            if rests && t < wakes {
                continue;
            }
            pictures += 1;
            owed += p.next(t - last) * UPDATES;
            last = t;
            while owed >= 1.0 {
                owed -= 1.0;
                all.push(t);
            }
            wakes = t + (1.0 - owed) / UPDATES - early;
        }
        (all, pictures)
    }

    /// Resting between two updates spares pictures, and shows none of them later.
    #[test]
    fn a_rest_makes_nothing_late() {
        for (rate, most) in [(60.0, 60.5), (90.0, 78.0), (120.0, 72.0), (144.0, 84.0)] {
            for late in [0.0, 0.002] {
                let (before, _) = shown(rate, late, false);
                let (now, pictures) = shown(rate, late, true);
                let each = pictures as f64 / 60.0;
                assert!(each < most, "{rate} {late}: {each}");
                assert!(before.len().abs_diff(now.len()) <= 1, "no time is lost");
                // Now and then one waits for the screen's next picture, as each of them may.
                let later = before.iter().zip(&now).skip(120);
                let later = later
                    .filter(|(a, b)| **b - **a > 1.0 / UPDATES + 2.0 * late)
                    .count();
                assert!(later * 200 < now.len(), "{rate} {late}: {later}");
                // From one update to the next, as even as before.
                let uneven = |all: &[f64]| {
                    let each = all.windows(2).skip(120).map(|w| w[1] - w[0]);
                    each.filter(|d| *d > 1.0 / UPDATES + 1.2 / rate + late)
                        .count()
                };
                let (a, b) = (uneven(&before), uneven(&now));
                assert!(b <= a + now.len() / 200, "{rate} {late}: {a} {b}");
            }
        }
    }

    /// Pictures whose motion stumbles: at 60 a second those without exactly one update, faster ones where one update is shown for a picture
    /// more or fewer than the two numbers that cannot be avoided.
    fn stumbles(rate: f64, all: &[usize]) -> usize {
        if rate < 61.0 {
            return all.iter().filter(|n| **n != 1).count();
        }
        let usual = rate / UPDATES;
        let mut runs = Vec::new();
        let mut run = 0;
        for n in all {
            if *n > 0 {
                runs.push(run);
                run = 0;
            }
            run += 1;
        }
        let ok = |r: &usize| (*r as f64 - usual).abs() < 1.0;
        runs.iter().skip(1).filter(|r| !ok(r)).count() + all.iter().filter(|n| **n > 1).count()
    }

    /// The motion is as even as the screen allows, and no time is lost.
    #[test]
    fn pictures_get_even_time() {
        for (rate, late) in [
            (60.0, 0.0002),
            (60.0, 0.001),
            (60.0, 0.003),
            (59.94, 0.001),
            (120.0, 0.001),
            (144.0, 0.0002),
            (144.0, 0.001),
            (144.0, 0.002),
            (240.0, 0.001),
        ] {
            let at = moments(rate, late, 60.0);
            let before = stumbles(rate, &updates(&at, |t| t));
            let mut p = Pace::default();
            let mut given = 0.0;
            let paced = updates(&at, |t| {
                let t = p.next(t);
                given += t;
                t
            });
            let after = stumbles(rate, &paced);
            // One picture without an update each time the race falls a whole one behind the screen.
            let must = if rate < 61.0 {
                (rate - UPDATES).abs() * 60.0
            } else {
                0.0
            };
            println!(
                "{rate} pictures a second, up to {:.1} ms late: {before} stumbles in a minute, now {after}; {must:.0} cannot be avoided",
                late * 1e3
            );
            assert!(
                after as f64 <= must + 4.0 && after <= before.max(12),
                "{rate} {late}: {after}"
            );
            let real = at[at.len() - 1] - at[0];
            assert!((given - real).abs() < 0.03, "{given} of {real}");
        }
    }

    /// The same with moments that were measured somewhere, one per line in milliseconds, in the file `TMDS_FRAME_TIMES`.
    #[test]
    #[ignore = "needs TMDS_FRAME_TIMES, prints numbers"]
    fn measured_moments() {
        let Some(path) = std::env::var_os("TMDS_FRAME_TIMES") else {
            return println!("TMDS_FRAME_TIMES is not set: nothing was measured");
        };
        let text = std::fs::read_to_string(path).expect("reads");
        let at: Vec<f64> = text
            .lines()
            .map(|l| l.trim().parse::<f64>().expect("a number") / 1e3)
            .collect();
        let seconds = at[at.len() - 1] - at[0];
        let rate = (at.len() - 1) as f64 / seconds;
        let before = stumbles(rate, &updates(&at, |t| t));
        let mut p = Pace::default();
        let after = stumbles(rate, &updates(&at, |t| p.next(t)));
        println!("{rate:.2} pictures a second for {seconds:.0} s: {before} stumbles, now {after}");
    }

    /// Left out pictures are time that has passed, and after a long gap everything begins anew.
    #[test]
    fn what_is_missing_is_made_good() {
        let mut p = Pace::default();
        for _ in 0..200 {
            p.next(1.0 / 60.0);
        }
        assert!((p.next(2.0 / 60.0) - 2.0 / 60.0).abs() < 1e-3);
        assert_eq!(p.next(5.0), 5.0);
        assert_eq!(p.next(0.02), 0.02);
        // Drawn twice for some pictures.
        let mut p = Pace::default();
        for _ in 0..200 {
            p.next(1.0 / 60.0);
        }
        for i in 0..120 {
            let again = if i % 3 == 0 { 0.001 } else { 0.0 };
            assert_eq!(p.next(again), 0.0);
            let next = p.next(1.0 / 60.0 - again);
            assert!((next - 1.0 / 60.0).abs() < 1e-4, "{i}: {next}");
        }
        // Another screen: soon at its rate.
        let mut p = Pace::default();
        for _ in 0..200 {
            p.next(1.0 / 60.0);
        }
        let there: f64 = (0..144).map(|_| p.next(1.0 / 144.0)).sum();
        assert!((there - 1.0).abs() < 0.04, "{there}");
        for bad in [-1.0, f64::NAN] {
            assert!(p.next(bad).max(0.0) < 0.1);
        }
    }
}
