//! Music for a sound device: a piece at the device's rate. The DS's own mixing is [`tmds_core::sound::Synth`]'s.

use std::sync::Arc;

use tmds_core::sound::{MIXER_HZ, Song, Synth};

use super::mixer::curve;

/// Plays a piece for ever, as the game does. It asks for no memory after [`Stream::new`].
#[derive(Clone, Debug)]
pub struct Stream {
    synth: Synth,
    /// Whether what is too loud is cut off, as the DS does it.
    cuts: bool,
    /// Samples of the DS for each of the device.
    step: f64,
    /// How far it is from the second of the last four to the third.
    part: f64,
    last: [[f32; 2]; 4],
}

impl Stream {
    pub fn new(song: Arc<Song>, device_hz: f64) -> Self {
        Self {
            synth: Synth::new(song),
            cuts: true,
            step: MIXER_HZ / device_hz.max(1000.0),
            part: 0.0,
            last: [[0.0; 2]; 4],
        }
    }

    /// For whoever mixes it with other sounds: the DS cuts off the sum of all, not the music alone.
    pub fn uncut(mut self) -> Self {
        self.cuts = false;
        self
    }

    /// Goes on by so much without a sound, much quicker than by [`Self::next`]: then it is where it would be if it had been heard.
    // For a video, which can begin in the middle of a race.
    pub fn skip(&mut self, seconds: f64) {
        let to = self.part + seconds.max(0.0) * MIXER_HZ;
        self.part = to.fract();
        // The last ones are needed to go on from.
        let made = to.min(self.last.len() as f64) as u64;
        self.synth.skip(to as u64 - made);
        (0..made).for_each(|_| self.take());
    }

    fn take(&mut self) {
        let mut new = self.synth.next_sum();
        if self.cuts {
            new = new.map(|s| s.clamp(i16::MIN.into(), i16::MAX.into()));
        }
        let new = new.map(|s| s as f32 / 32768.0);
        self.last = [self.last[1], self.last[2], self.last[3], new];
    }

    /// The next sample, left and right.
    pub fn next(&mut self) -> [f32; 2] {
        let [a, b, c, d] = self.last;
        let t = self.part as f32;
        let now = [0, 1].map(|i| curve([a[i], b[i], c[i], d[i]], t));
        self.part += self.step;
        while self.part >= 1.0 {
            self.part -= 1.0;
            self.take();
        }
        now
    }

    /// Seconds since the beginning of the piece, however often it has gone back.
    // A browser is handed the samples long before they are heard, so there its clock tells. On Linux nothing is heard yet.
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    pub fn played_s(&self) -> f64 {
        self.synth.played_s()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever comes later hears what whoever has listened all along hears.
    #[test]
    fn skipping_is_listening() {
        for rate in [44_100.0, 48_000.0] {
            let mut heard = Stream::new(Arc::new(Song::made_up()), rate).uncut();
            for seconds in [0.0, 0.00002, 0.5, 7.0, 20.0] {
                let mut skipped = heard.clone();
                let n = (seconds * rate).round();
                for _ in 0..n as usize {
                    heard.next();
                }
                skipped.skip(n / rate);
                assert!((skipped.played_s() - heard.played_s()).abs() < 1e-4);
                for i in 0..500 {
                    let (a, b) = (skipped.next(), heard.next());
                    assert!(
                        (a[0] - b[0]).abs() < 1e-3,
                        "{i} after {seconds} s: {a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn it_fits_the_devices_rate() {
        for rate in [44_100.0, 48_000.0, 192_000.0, 22_050.0] {
            let mut s = Stream::new(Arc::new(Song::made_up()), rate);
            let all: Vec<[f32; 2]> = (0..rate as usize).map(|_| s.next()).collect();
            assert!((s.played_s() - 1.0).abs() < 0.001, "{rate}");
            // The made-up piece is a wave of 100 Hz, as loud on both sides, and has no edges.
            let (mut turns, mut was_low) = (0, false);
            for s in &all {
                turns += usize::from(was_low && s[0] > 0.02);
                was_low = s[0] < -0.02 || was_low && s[0] <= 0.02;
            }
            assert!((97..=100).contains(&turns), "{turns} at {rate}");
            assert!(all.iter().all(|s| s[0] == s[1] && s[0].abs() < 0.2));
            // The DS holds each sample of a recording, so there are steps, here of so much.
            let step = 0.1 * std::f64::consts::TAU * 100.0 / 16_000.0;
            let jump = |w: &[[f32; 2]]| f64::from((w[1][0] - w[0][0]).abs());
            let roughest = all.windows(2).map(jump).fold(0.0, f64::max);
            assert!(roughest < step * 1.3, "{roughest} at {rate}");
        }
    }
}
