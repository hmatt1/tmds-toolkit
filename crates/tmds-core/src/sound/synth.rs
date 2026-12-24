//! Plays a [`Song`]: the driver's periods, and what the DS's sixteen sound channels and its mixer make of them (`docs/formats/sound.md` 5.6).

use std::sync::Arc;

use super::BASE_CLOCK_HZ;
use super::driver::{CHANNELS, DIVIDERS, Driver, Write};
use super::music::{PERIOD, Song};

/// Ticks of the sound's clock for each sample of the mixer.
const SAMPLE: u32 = 512;
/// So many samples after the driver has written the registers it looks which recordings have ended: the ARM7 reads the notes in between.
/// From recordings of the game in an emulator, where it is not always the same: 5 to 9 (`docs/formats/sound.md` 5.6).
#[doc(hidden)]
pub const LOOKS_LATER: u32 = 8;
/// The rate at which the DS mixes, not a whole number.
pub const MIXER_HZ: f64 = BASE_CLOCK_HZ as f64 / SAMPLE as f64;

/// What a sound channel's registers say, and whether it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Registers {
    /// The register's highest bit. The hardware clears it when a recording is over that does not repeat.
    pub is_busy: bool,
    /// 0 to 127.
    pub factor: u8,
    /// 0 to 3, for 1, 2, 4 and 16.
    pub divider: u8,
    /// 0 to 127; 64 is the middle.
    pub pan: u8,
    /// Ticks of the clock for each sample of the recording. The register holds 65536 less that.
    pub timer: u16,
    /// Which instrument of the piece's bank it plays, or has played.
    pub instrument: u8,
    /// How often it has been started.
    pub starts: u32,
}

/// A sound channel.
#[derive(Debug, Clone, Copy, Default)]
struct Voice {
    set: Registers,
    is_on: bool,
    /// The recording's sample; below 0 it has not begun.
    at: i64,
    /// Ticks to the next one.
    left: i64,
}

impl Voice {
    /// So many samples of the mixer later.
    fn go_on(&mut self, song: &Song, samples: u32) {
        let Some(i) = song.instruments.get(usize::from(self.set.instrument)) else {
            return;
        };
        self.left -= i64::from(SAMPLE) * i64::from(samples);
        if self.left > 0 {
            return;
        }
        let timer = i64::from(self.set.timer.max(1));
        let steps = -self.left / timer + 1;
        self.left += steps * timer;
        self.at += steps;
        let len = i.samples.len() as i64;
        match i.loop_start.map(|s| s as i64) {
            Some(start) if self.at >= len => self.at = start + (self.at - len) % (len - start),
            Some(_) => {}
            None => {
                self.is_on = self.at < len;
                self.set.is_busy = self.is_on;
            }
        }
    }

    /// Left and right, with 8 bits after the point.
    fn sample(&self, song: &Song) -> [i64; 2] {
        let i = song.instruments.get(usize::from(self.set.instrument));
        let at = usize::try_from(self.at).ok().filter(|_| self.is_on);
        let Some(s) = i.zip(at).and_then(|(i, at)| i.samples.get(at)) else {
            return [0; 2];
        };
        // 127 is taken for 128.
        let whole = |v: u8| i64::from(if v == 127 { 128 } else { v });
        let divided = (i64::from(*s) << 4) >> DIVIDERS[usize::from(self.set.divider & 3)];
        let s = divided * whole(self.set.factor);
        let right = whole(self.set.pan);
        [(s * (128 - right)) >> 10, (s * right) >> 10]
    }
}

/// The sixteen channels and the mixer, without the driver.
#[derive(Debug, Clone)]
pub struct Hardware {
    song: Arc<Song>,
    voices: [Voice; CHANNELS],
}

impl Hardware {
    pub fn new(song: Arc<Song>) -> Self {
        Self {
            song,
            voices: [Voice::default(); CHANNELS],
        }
    }

    pub fn registers(&self) -> [Registers; CHANNELS] {
        self.voices.map(|v| v.set)
    }

    /// A channel falls silent at once.
    pub fn stop(&mut self, channel: usize) {
        let v = &mut self.voices[channel];
        (v.is_on, v.set.is_busy) = (false, false);
    }

    /// Volume (factor and divider), timer and pan. What plays takes them over with the next sample.
    pub fn set(&mut self, channel: usize, (factor, divider): (u8, u8), timer: u16, pan: u8) {
        let set = &mut self.voices[channel].set;
        (set.factor, set.divider) = (factor, divider);
        (set.timer, set.pan) = (timer, pan);
    }

    /// Plays an instrument's recording from its beginning, with what is set.
    pub fn start(&mut self, channel: usize, instrument: u8) {
        let v = &mut self.voices[channel];
        let delay = self.song.instruments.get(usize::from(instrument));
        v.at = -delay.map_or(0, |i| i64::from(i.delay));
        v.left = v.set.timer.into();
        (v.is_on, v.set.is_busy) = (true, true);
        v.set.instrument = instrument;
        v.set.starts = v.set.starts.wrapping_add(1);
    }

    /// The next sample at [`MIXER_HZ`], left and right, before anything is cut off.
    pub fn next_sum(&mut self) -> [i32; 2] {
        let mut sum = [0; 2];
        for v in self.voices.iter_mut().filter(|v| v.is_on) {
            v.go_on(&self.song, 1);
            let s = v.sample(&self.song);
            (sum[0], sum[1]) = (sum[0] + s[0], sum[1] + s[1]);
        }
        // 16 channels at their loudest are 20 bits.
        sum.map(|s| (s >> 8) as i32)
    }

    fn skip(&mut self, samples: u32) {
        for v in self.voices.iter_mut().filter(|v| v.is_on) {
            v.go_on(&self.song, samples);
        }
    }
}

/// See the module's text. It asks for no memory while it plays.
#[derive(Debug, Clone)]
pub struct Synth {
    song: Arc<Song>,
    driver: Driver,
    hardware: Hardware,
    /// Ticks of the clock to the driver's next period.
    left: i64,
    /// Samples until the driver decides on the next period, if it has not yet.
    decides: Option<u32>,
    looks_later: u32,
    played: u64,
}

impl Synth {
    /// At the beginning of the piece.
    pub fn new(song: Arc<Song>) -> Self {
        Self {
            hardware: Hardware::new(Arc::clone(&song)),
            song,
            driver: Driver::new(),
            left: 0,
            decides: None,
            looks_later: LOOKS_LATER,
            played: 0,
        }
    }

    /// Another sound was there before: the volumes that it has left in the channels, as factor and divider.
    #[doc(hidden)]
    pub fn after(mut self, volumes: [(u8, u8); CHANNELS]) -> Self {
        self.driver.leave(volumes);
        self
    }

    /// From the next period on the driver looks so many samples later which recordings have ended.
    #[doc(hidden)]
    pub fn look_later(&mut self, samples: u32) {
        self.looks_later = samples;
    }

    pub fn song(&self) -> &Arc<Song> {
        &self.song
    }

    /// Seconds that have been played, however often it has gone back. [`Song::place_s`] tells the place.
    pub fn played_s(&self) -> f64 {
        self.played as f64 / MIXER_HZ
    }

    /// The channels as they are set now, to be compared with the DS's.
    pub fn registers(&self) -> [Registers; CHANNELS] {
        self.hardware.registers()
    }

    /// Gives the driver its turn, if it is due before the next sample. Whether it was. [`Self::next_sample`] does that by itself; between the two
    /// the registers are as the DS's are after the driver's work.
    pub fn turn(&mut self) -> bool {
        let is_due = self.left <= 0;
        if is_due {
            self.left += i64::from(PERIOD);
            self.period();
        }
        is_due
    }

    /// The registers get what the last period has decided. A little later the driver decides on the next one: in this order, as on the DS.
    fn period(&mut self) {
        let hardware = &mut self.hardware;
        self.driver
            .take_writes(|c, write, volume, timer, pan| match write {
                Write::Stop => hardware.stop(c),
                Write::Start(instrument) => {
                    hardware.set(c, (volume.factor, volume.divider), timer, pan);
                    hardware.start(c, instrument);
                }
                Write::Change => hardware.set(c, (volume.factor, volume.divider), timer, pan),
            });
        // Always before the next period.
        self.decides = Some(self.looks_later.min(100));
    }

    fn decide(&mut self) {
        let busy = self.hardware.registers().map(|r| r.is_busy);
        let went_on = self.driver.period(&self.song, |c| busy[c]);
        debug_assert_eq!(went_on, Ok(()), "`Song::open` has gone through all of it");
    }

    /// The next sample at [`MIXER_HZ`], left and right. It never ends. Too loud is cut off, as the DS does it.
    pub fn next_sample(&mut self) -> [i16; 2] {
        self.next_sum()
            .map(|s| s.clamp(i16::MIN.into(), i16::MAX.into()) as i16)
    }

    /// The same as [`Self::next_sample`] before anything is cut off, for whoever mixes it with other sounds: the DS cuts off the sum of all.
    pub fn next_sum(&mut self) -> [i32; 2] {
        self.work();
        self.go_on(1);
        self.hardware.next_sum()
    }

    /// Goes on by so many samples without making them, much quicker: everything is then as if they had been played.
    pub fn skip(&mut self, mut samples: u64) {
        while samples > 0 {
            self.work();
            // To whatever the driver does next: at most a period.
            let to_the_turn = (self.left as u64).div_ceil(SAMPLE.into());
            let next = self.decides.map_or(to_the_turn, u64::from);
            let now = next.min(to_the_turn).min(samples) as u32;
            self.go_on(now);
            self.hardware.skip(now);
            samples -= u64::from(now);
        }
    }

    /// What the driver has to do before the next sample.
    fn work(&mut self) {
        self.turn();
        if self.decides == Some(0) {
            self.decides = None;
            self.decide();
        }
    }

    fn go_on(&mut self, samples: u32) {
        self.decides = self.decides.map(|d| d - samples);
        self.left -= i64::from(SAMPLE) * i64::from(samples);
        self.played += u64::from(samples);
    }
}

/// How long a piece fades out in [`listening_copy`].
pub const FADE_S: f64 = 10.0;

/// A piece for a file, which has to end somewhere: all of it, then it goes back as in the game, and fades out over [`FADE_S`].
/// Left and right in turns, at [`MIXER_HZ`].
pub fn listening_copy(song: &Arc<Song>) -> Vec<i16> {
    let mut synth = Synth::new(Arc::clone(song));
    let whole = (song.duration_s() * MIXER_HZ) as usize;
    let fade = (FADE_S * MIXER_HZ) as usize;
    let mut out = Vec::with_capacity(2 * (whole + fade));
    for _ in 0..whole {
        out.extend(synth.next_sample());
    }
    for i in 0..fade {
        let left = (fade - i) as f64 / fade as f64;
        // Straight in decibels sounds too quick, straight in height too late.
        out.extend(
            synth
                .next_sample()
                .map(|s| (f64::from(s) * left * left) as i16),
        );
    }
    out
}
