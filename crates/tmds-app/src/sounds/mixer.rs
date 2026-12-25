//! The one mixer of the app (R2.17): makes samples of what [`tmds_session::heard`] says is heard, for the loudspeaker and later for video.
//!
//! It gets one step of the race and gives the stereo samples of just that step. It knows no device, no clock and no chance: the same steps
//! give the same samples.
//!
//! How loud and how high a number of the game is: `docs/formats/race-sound.md` 7. Within a step volume, side and pitch glide to their new
//! values, where the DS jumps; that is inaudible but for the clicks it saves.

use std::collections::HashMap;
use std::sync::Arc;

use tmds_core::sound::{Song, SoundLibrary};
use tmds_session::heard::{Heard, Sound};

use super::music::Stream;

/// The length of a step of the race: 512 / 30 631 s (`physics.md` 1).
pub const STEP: (f64, f64) = (512.0, 30_631.0);
/// Up to here the sum is left as it is. Above, it is bent so that it never goes over 1.
const CLEAN: f32 = 0.7;
/// Steps a recording may still have to play when it is over by the game's count, without being cut off.
const REST: f64 = 4.0;

/// A recording, ready to be mixed.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// -1 to 1.
    pub samples: Vec<f32>,
    pub rate_hz: f64,
    /// Where it goes on after its end, if it repeats.
    pub loop_start: Option<usize>,
}

/// The recordings of a race, and its music.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bank {
    recordings: HashMap<Sound, Recording>,
    music: Option<Arc<Song>>,
}

impl Bank {
    /// # Errors
    /// A sound is not in the game, or cannot be decoded.
    pub fn new(
        archive: &[u8],
        library: &SoundLibrary,
        sounds: impl IntoIterator<Item = Sound>,
    ) -> Result<Self, String> {
        let mut all = HashMap::new();
        for s in sounds {
            let id = s.id();
            let effect = library
                .effect(&id)
                .ok_or_else(|| format!("the game has no sound {id}"))?;
            let pcm = effect.decode(archive).map_err(|e| format!("{id}: {e}"))?;
            let samples = pcm.samples().iter().map(|v| f32::from(*v) / 32768.0);
            let r = Recording {
                samples: samples.collect(),
                rate_hz: pcm.rate_hz(),
                loop_start: pcm.loop_start().filter(|_| s.is_loop()),
            };
            all.insert(s, r);
        }
        Ok(Self {
            recordings: all,
            music: None,
        })
    }

    /// With the piece for [`Sound::Music`].
    pub fn with_music(mut self, song: Arc<Song>) -> Self {
        self.music = Some(song);
        self
    }

    /// How long one lasts, in seconds.
    pub fn seconds(&self) -> impl Iterator<Item = (Sound, f64)> + '_ {
        let of = |(s, r): (&Sound, &Recording)| (*s, r.samples.len() as f64 / r.rate_hz);
        self.recordings.iter().map(of)
    }

    #[cfg(test)]
    pub fn made_up(all: impl IntoIterator<Item = (Sound, Recording)>) -> Self {
        Self {
            recordings: all.into_iter().collect(),
            music: None,
        }
    }

    /// Every sound of a race, each a soft wave of 100 Hz. All begin and end at 0.
    #[cfg(test)]
    pub fn waves(env: tmds_core::pieces::Environment) -> Self {
        let turn = |i: usize| (i as f32 / 160.0 * std::f32::consts::TAU).sin() * 0.3;
        let all = (0..8).flat_map(|horn| Sound::of_a_race(env, horn));
        let all = all.chain(Sound::of_building(env));
        Self::made_up(all.map(|s| {
            let r = Recording {
                samples: (0..1600).map(turn).collect(),
                rate_hz: 16_000.0,
                loop_start: s.is_loop().then_some(0),
            };
            (s, r)
        }))
        .with_music(Arc::new(Song::made_up()))
    }

    #[cfg(test)]
    pub fn has(&self, s: Sound) -> bool {
        match s {
            Sound::Music(_) => self.music.is_some(),
            s => self.recordings.contains_key(&s),
        }
    }
}

/// The gains of a sound, left and right.
fn gains(h: &Heard) -> [f32; 2] {
    // Both as the sound channels' registers have been measured (`race-sound.md` 7): the volume is a straight line, 64 is the middle, and
    // what is beyond a side is fully there.
    let v = f32::from(h.volume) / 127.0;
    let place = (64 + i16::from(h.pan)).clamp(0, 127);
    let right = if place == 127 {
        1.0
    } else {
        f32::from(place) / 128.0
    };
    [v * (1.0 - right), v * right]
}

/// How much faster than recorded.
fn ratio(h: &Heard) -> f64 {
    (f64::from(h.pitch) / 768.0).exp2()
}

/// Sounds at once. What is heard has fewer; some are still fading.
const VOICES: usize = 96;

/// A sound that plays.
#[derive(Clone, Debug)]
struct Voice {
    play: u32,
    sound: Sound,
    /// In samples of the recording.
    at: f64,
    gains: [f32; 2],
    ratio: f64,
    /// Nobody asks for it any more; it plays its last samples.
    over: bool,
    /// It has played to its end. It stays for as long as it is asked for, or it would begin again.
    done: bool,
}

/// See the module's text.
#[derive(Clone, Debug)]
pub struct Mixer {
    bank: Arc<Bank>,
    rate_hz: f64,
    voices: Vec<Voice>,
    /// It goes on where it was, whatever else begins anew: in the game a race that is started again does not touch it.
    music: Option<Stream>,
    /// How high it stands: 0 while nobody wants it.
    music_gain: f32,
    /// Samples since the start, before rounding: a step is no whole number of them.
    owed: f64,
    volume: f32,
    wanted_volume: f32,
}

impl Mixer {
    /// `volume`: 0 to 1.
    pub fn new(bank: Arc<Bank>, rate_hz: f64, volume: f32) -> Self {
        let rate_hz = if rate_hz.is_finite() {
            rate_hz.clamp(1000.0, 400_000.0)
        } else {
            48_000.0
        };
        let song = bank.music.as_ref();
        Self {
            music: song.map(|s| Stream::new(Arc::clone(s), rate_hz).uncut()),
            music_gain: 0.0,
            bank,
            rate_hz,
            // Room from the start: a sound device's thread must not ask for memory.
            voices: Vec::with_capacity(VOICES),
            owed: 0.0,
            volume,
            wanted_volume: volume,
        }
    }

    /// Forgets what sounds, without a fade: for whoever has faded it already.
    pub fn clear(&mut self) {
        self.voices.clear();
        self.volume = self.wanted_volume;
    }

    /// After a gap in which nothing was heard: what plays on is where it was, and the rest is gone.
    pub fn resume(&mut self, heard: &[Heard]) {
        self.voices
            .retain(|v| heard.iter().any(|h| h.play == v.play));
        self.volume = self.wanted_volume;
    }

    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// The music goes on by so many steps that nobody hears. For whoever begins in the middle of a race, as a video can: then the piece is where it
    /// is if it has played since the start.
    pub fn skip_music(&mut self, steps: f64) {
        if let Some(music) = &mut self.music {
            music.skip(steps * STEP.0 / STEP.1);
        }
    }

    /// From the next step on.
    pub fn set_volume(&mut self, volume: f32) {
        self.wanted_volume = volume;
    }

    /// The room that it has for sounds, and where that is.
    #[cfg(test)]
    pub fn room(&self) -> (usize, usize) {
        (self.voices.capacity(), self.voices.as_ptr().addr())
    }

    /// Adds the samples of one step to the end of `out`: left, right, left, right.
    pub fn step(&mut self, heard: &[Heard], out: &mut Vec<f32>) {
        let exact = self.owed + self.rate_hz * STEP.0 / STEP.1;
        let frames = exact.floor();
        self.owed = exact - frames;
        self.step_of(heard, frames as usize, out);
    }

    /// The same with so many samples on each side: a film has a clock of its own, which says how many a step has.
    pub fn step_of(&mut self, heard: &[Heard], frames: usize, out: &mut Vec<f32>) {
        let begin = out.len();
        out.resize(begin + 2 * frames, 0.0);
        let out = &mut out[begin..];

        for h in heard {
            let is_new = self.voices.iter().all(|v| v.play != h.play);
            let has_room = self.voices.len() < VOICES;
            if is_new && has_room && self.bank.recordings.contains_key(&h.sound) {
                self.voices.push(Voice {
                    play: h.play,
                    sound: h.sound,
                    at: 0.0,
                    // A recording that ends begins with its own first sample. One that repeats can begin anywhere in its wave.
                    gains: if h.sound.is_loop() {
                        [0.0; 2]
                    } else {
                        gains(h)
                    },
                    ratio: ratio(h),
                    over: false,
                    done: false,
                });
            }
        }
        let bank = Arc::clone(&self.bank);
        let (rate_hz, steps) = (self.rate_hz, frames.max(1) as f32);
        self.voices.retain_mut(|v| {
            let Some(r) = bank.recordings.get(&v.sound) else {
                return false;
            };
            let speed = r.rate_hz / rate_hz;
            let now = heard.iter().find(|h| h.play == v.play);
            if v.done {
                return now.is_some();
            }
            let rest = (r.samples.len() as f64 - v.at) / (speed * v.ratio * frames.max(1) as f64);
            let (to, to_ratio) = match now {
                Some(h) => (gains(h), ratio(h)),
                None if r.loop_start.is_none() && (v.over || rest < REST) => {
                    v.over = true;
                    (v.gains, v.ratio)
                }
                None => ([0.0; 2], v.ratio),
            };
            let by: [f32; 2] = std::array::from_fn(|i| (to[i] - v.gains[i]) / steps);
            let ratio_by = (to_ratio - v.ratio) / f64::from(steps);
            for frame in out.as_chunks_mut::<2>().0 {
                let Some(s) = r.at(&mut v.at) else {
                    v.done = true;
                    break;
                };
                for i in 0..2 {
                    v.gains[i] += by[i];
                    frame[i] += s * v.gains[i];
                }
                v.ratio += ratio_by;
                v.at += speed * v.ratio;
            }
            // Without the errors that add up on the way.
            (v.gains, v.ratio) = (to, to_ratio);
            now.is_some() || v.over && !v.done
        });

        let wants_music = heard.iter().any(|h| matches!(h.sound, Sound::Music(_)));
        let to = if wants_music { 1.0 } else { 0.0 };
        if let Some(music) = self.music.as_mut().filter(|_| to + self.music_gain > 0.0) {
            let by = (to - self.music_gain) / steps;
            for frame in out.as_chunks_mut::<2>().0 {
                self.music_gain += by;
                let now = music.next();
                for (s, m) in frame.iter_mut().zip(now) {
                    *s += m * self.music_gain;
                }
            }
            self.music_gain = to;
        }

        let by = (self.wanted_volume - self.volume) / steps;
        for frame in out.as_chunks_mut::<2>().0 {
            self.volume += by;
            for s in frame {
                *s = bend(*s * self.volume);
            }
        }
        self.volume = self.wanted_volume;
    }
}

impl Recording {
    /// The sample at a place, which is brought back into the loop first. `None` after the end.
    fn at(&self, at: &mut f64) -> Option<f32> {
        let len = self.samples.len();
        if *at >= len as f64 {
            let start = self.loop_start.filter(|s| *s < len)? as f64;
            *at = start + (*at - start) % (len as f64 - start);
        }
        let i = *at as usize;
        let t = at.fract() as f32;
        let sample = |k: usize| match (self.samples.get(k), self.loop_start) {
            (Some(s), _) => *s,
            (None, Some(start)) if start < len => self.samples[start + (k - len) % (len - start)],
            _ => 0.0,
        };
        let (a, b, c, d) = (
            i.checked_sub(1).map_or(0.0, sample),
            sample(i),
            sample(i + 1),
            sample(i + 2),
        );
        Some(curve([a, b, c, d], t))
    }
}

/// Between the second and the third of four samples, `t` of the way: a curve through all of them (Catmull and Rom). Straight lines would dull the
/// engines.
pub(super) fn curve([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let bent = (3.0 * (b - c) + d - a) * t + 2.0 * a - 5.0 * b + 4.0 * c - d;
    b + 0.5 * t * (c - a + t * bent)
}

/// Keeps the sum of many sounds below 1 without a hard edge.
pub(super) fn bend(s: f32) -> f32 {
    let over = s.abs() - CLEAN;
    if over <= 0.0 {
        return s;
    }
    let room = 1.0 - CLEAN;
    s.signum() * (CLEAN + room * (over / room).tanh())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use tmds_core::pieces::Environment;

    pub const ENGINE: Sound = Sound::Engine(Environment::Stadium, 0);
    pub const RATE: f64 = 48_000.0;

    pub fn heard(play: u32, sound: Sound, volume: u8, pan: i8, pitch: i16) -> Heard {
        Heard {
            play,
            sound,
            volume,
            pan,
            pitch,
        }
    }

    /// A steady wave of 100 Hz that repeats, and a short one that ends.
    pub fn bank() -> Arc<Bank> {
        let wave = |n: usize| -> Vec<f32> {
            let turn = |i: usize| (i as f32 / 160.0 * std::f32::consts::TAU).sin();
            (0..n).map(turn).collect()
        };
        let of = |samples, loop_start| Recording {
            samples,
            rate_hz: 16_000.0,
            loop_start,
        };
        Arc::new(Bank::made_up([
            (ENGINE, of(wave(480), Some(160))),
            (Sound::Crash(0), of(wave(1600), None)),
        ]))
    }

    fn mix(steps: &[Vec<Heard>]) -> Vec<f32> {
        let mut m = Mixer::new(bank(), RATE, 1.0);
        let mut out = Vec::new();
        for s in steps {
            m.step(s, &mut out);
        }
        out
    }

    fn side(all: &[f32], i: usize) -> Vec<f32> {
        all.iter().skip(i).step_by(2).copied().collect()
    }

    /// The greatest jump between two samples.
    fn roughest(all: &[f32]) -> f32 {
        let jump = |w: &[f32]| (w[1] - w[0]).abs();
        all.windows(2).map(jump).fold(0.0, f32::max)
    }

    fn turns_up(all: &[f32]) -> usize {
        all.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
    }

    #[test]
    fn a_step_is_as_long_as_in_the_game() {
        // 10 seconds of the game, but for less than a sample.
        let out = mix(&vec![vec![]; 30_631 * 10 / 512]);
        let want = (30_631 * 10 / 512) as f64 * 512.0 / 30_631.0 * RATE;
        assert!((out.len() as f64 / 2.0 - want).abs() <= 1.0);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn the_same_steps_give_the_same_samples() {
        let steps: Vec<Vec<Heard>> = (0..100)
            .map(|i| {
                let mut all = vec![heard(0, ENGINE, 90, -30, i * 7)];
                if (20..40).contains(&i) {
                    all.push(heard(1, Sound::Crash(0), 120, 60, 0));
                }
                all
            })
            .collect();
        assert_eq!(mix(&steps), mix(&steps));
    }

    #[test]
    fn loops_have_no_seam_and_pitch_no_click() {
        let steady = mix(&vec![vec![heard(0, ENGINE, 127, 0, 0)]; 120]);
        let left = side(&steady, 0);
        // A sine of 100 Hz and this height rises by so much from sample to sample, and never by more.
        let steepest = 0.5 * std::f32::consts::TAU * 100.0 / RATE as f32;
        assert!(roughest(&left) < steepest * 1.05, "{}", roughest(&left));
        let seconds = left.len() as f64 / RATE;
        assert!((turns_up(&left) as f64 - 100.0 * seconds).abs() <= 1.0);
        // An octave is 768; up and down again, with a new volume each time.
        let restless = |i: i16| heard(0, ENGINE, 60 + (i % 7) as u8 * 9, 0, (i % 12) * 64);
        let out = mix(&(0..120).map(|i| vec![restless(i)]).collect::<Vec<_>>());
        assert!(roughest(&side(&out, 0)) < steepest * 2.1);
        let octave = mix(&vec![vec![heard(0, ENGINE, 127, 0, 768)]; 120]);
        let n = turns_up(&side(&octave, 0)) as f64;
        assert!((n - 200.0 * seconds).abs() <= 2.0, "{n}");
    }

    #[test]
    fn volume_and_side() {
        let loudest = |h: Heard| {
            let out = mix(&vec![vec![h]; 30]);
            [0, 1].map(|i| {
                let one = side(&out, i);
                let after_the_start = one.len() / 2;
                one[after_the_start..].iter().copied().fold(0.0, f32::max)
            })
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.004, "{a} {b}");
        let [l, r] = loudest(heard(0, ENGINE, 127, 0, 0));
        near(l, 0.5);
        near(r, 0.5);
        // Half the number is half the height.
        let [l, _] = loudest(heard(0, ENGINE, 64, 0, 0));
        near(l, 0.252);
        for pan in [64, 124] {
            let [l, r] = loudest(heard(0, ENGINE, 100, -pan, 0));
            assert!(l > 0.6 && r == 0.0, "{l} {r}");
            let [l, r] = loudest(heard(0, ENGINE, 100, pan, 0));
            assert!(r > 0.6 && l < 0.01, "{l} {r}");
        }
        let [l, r] = loudest(heard(0, ENGINE, 100, 32, 0));
        near(l * 3.0, r);
    }

    #[test]
    fn what_ends_fades_and_what_is_short_plays_out() {
        let mut steps = vec![vec![heard(0, ENGINE, 127, 0, 0)]; 10];
        steps.extend(vec![vec![]; 3]);
        let left = side(&mix(&steps), 0);
        let step = left.len() / 13;
        assert!(roughest(&left) < 0.01, "no click at the end");
        assert!(left[11 * step + 20..].iter().all(|s| *s == 0.0));
        // 0.1 s long, which is 6 steps; the game's count ends one early.
        let mut steps = vec![vec![heard(1, Sound::Crash(0), 127, 0, 0)]; 5];
        steps.extend(vec![vec![]; 5]);
        let left = side(&mix(&steps), 0);
        let last = left.iter().rposition(|s| *s != 0.0).expect("a sound");
        assert!((last as f64 / RATE - 0.1).abs() < 0.001, "{last}");
        // The game's count may also end late. The recording does not begin again.
        let steps = vec![vec![heard(1, Sound::Crash(0), 127, 0, 0)]; 12];
        let left = side(&mix(&steps), 0);
        let last = left.iter().rposition(|s| *s != 0.0).expect("a sound");
        assert!((last as f64 / RATE - 0.1).abs() < 0.001, "{last}");
        // Stopped at its beginning it is gone at once.
        let left = side(&mix(&[vec![steps[0][0]], vec![], vec![], vec![]]), 0);
        assert!(left[left.len() / 2 + 20..].iter().all(|s| *s == 0.0));
    }

    /// The music goes on where it was when it is switched off and on, and when everything else begins anew.
    #[test]
    fn music_has_a_place_of_its_own() {
        let env = Environment::Stadium;
        let bank = Arc::new(Bank::waves(env));
        let mut m = Mixer::new(bank, RATE, 1.0);
        let mut mix = |steps: usize, on: bool, clear: bool| {
            if clear {
                m.clear();
            }
            let music = heard(0, Sound::Music(env), 126, 0, 0);
            let now = if on { vec![music] } else { Vec::new() };
            let mut out = Vec::new();
            (0..steps).for_each(|_| m.step(&now, &mut out));
            (out, m.music.as_ref().expect("a piece").played_s())
        };
        let (silent, at) = mix(10, false, false);
        assert!(at == 0.0 && silent.iter().all(|s| *s == 0.0));
        let (first, at) = mix(30, true, false);
        let seconds = 30.0 * STEP.0 / STEP.1;
        assert!((at - seconds).abs() < 0.001, "{at}");
        assert!(first.iter().any(|s| s.abs() > 0.08));
        // Off, it fades within a step and then stands.
        let (off, at) = mix(10, false, false);
        assert!((at - 31.0 * STEP.0 / STEP.1).abs() < 0.001, "{at}");
        assert!(off[off.len() / 2..].iter().all(|s| *s == 0.0));
        let (again, later) = mix(10, true, true);
        assert!((later - at - 10.0 * STEP.0 / STEP.1).abs() < 0.001);
        let all: Vec<f32> = [first, off, again].concat();
        assert!(roughest(&side(&all, 0)) < 0.01, "no click");
    }

    /// A mix from the middle has the music of the whole mix.
    #[test]
    fn music_from_the_middle() {
        let env = Environment::Stadium;
        let bank = Arc::new(Bank::waves(env));
        let music = [heard(0, Sound::Music(env), 126, 0, 0)];
        let mix = |m: &mut Mixer, steps: usize| {
            let mut out = Vec::new();
            (0..steps).for_each(|_| m.step(&music, &mut out));
            out
        };
        let mut all = Mixer::new(Arc::clone(&bank), RATE, 1.0);
        mix(&mut all, 420);
        let mut late = Mixer::new(bank, RATE, 1.0);
        late.skip_music(418.0);
        mix(&mut late, 2);
        let (a, b) = (mix(&mut all, 30), mix(&mut late, 30));
        // The two count the parts of a sample on their own, so they are up to one apart.
        let steepest = 0.2 * std::f32::consts::TAU * 100.0 / RATE as f32;
        let apart = |(a, b): (&f32, &f32)| (a - b).abs();
        let apart = a.iter().zip(&b).map(apart).fold(0.0, f32::max);
        assert!(apart < 1.5 * steepest, "{apart}");
    }

    #[test]
    fn many_sounds_do_not_go_over_the_top() {
        let all: Vec<Heard> = (0..32).map(|i| heard(i, ENGINE, 127, 0, 0)).collect();
        let out = mix(&vec![all; 20]);
        let top = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
        assert!(top > 0.95 && top <= 1.0, "{top}");
        for s in [0.0, 0.3, -0.7, 0.7] {
            assert_eq!(bend(s), s);
        }
    }

    #[test]
    fn odd_recordings_do_no_harm() {
        let odd = |samples: Vec<f32>, rate_hz, loop_start| Recording {
            samples,
            rate_hz,
            loop_start,
        };
        for r in [
            odd(vec![], 100.0, None),
            odd(vec![], 100.0, Some(0)),
            odd(vec![0.5], 100.0, Some(0)),
            odd(vec![0.5; 3], 1.0e9, Some(2)),
            odd(vec![0.5; 3], 100.0, Some(9)),
        ] {
            let bank = Arc::new(Bank::made_up([(ENGINE, r)]));
            let mut m = Mixer::new(bank, f64::NAN, 1.0);
            let mut out = Vec::new();
            for _ in 0..5 {
                let unknown = heard(1, Sound::Go, 127, 0, 0);
                m.step(&[heard(0, ENGINE, 127, 0, i16::MAX), unknown], &mut out);
            }
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }
    }
}
