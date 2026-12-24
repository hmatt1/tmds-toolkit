//! Plays a [`Song`]: the driver's periods, and what the DS's sixteen sound channels and its mixer make of them (`docs/formats/sound.md` 5.6).

use std::sync::Arc;

use super::BASE_CLOCK_HZ;
use super::driver::{CHANNELS, DIVIDERS, Driver, Write};
use super::music::{PERIOD, Song};

/// Ticks of the sound's clock for each sample of the mixer.
const SAMPLE: u32 = 512;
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
    /// So many ticks later.
    fn go_on(&mut self, song: &Song) {
        let Some(i) = song.instruments.get(usize::from(self.set.instrument)) else {
            return;
        };
        let len = i.samples.len() as i64;
        self.left -= i64::from(SAMPLE);
        while self.is_on && self.left <= 0 {
            self.left += i64::from(self.set.timer.max(1));
            self.at += 1;
            match i.loop_start {
                Some(start) if self.at >= len => self.at = start as i64,
                Some(_) => {}
                // It says so one sample early.
                None => {
                    self.set.is_busy = self.at < len - 1;
                    self.is_on = self.at < len;
                }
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

/// See the module's text. It asks for no memory while it plays.
#[derive(Debug, Clone)]
pub struct Synth {
    song: Arc<Song>,
    driver: Driver,
    voices: [Voice; CHANNELS],
    /// Ticks of the clock to the driver's next period.
    left: i64,
    played: u64,
}

impl Synth {
    /// At the beginning of the piece.
    pub fn new(song: Arc<Song>) -> Self {
        Self {
            song,
            driver: Driver::new(),
            voices: [Voice::default(); CHANNELS],
            left: 0,
            played: 0,
        }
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
        self.voices.map(|v| v.set)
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

    /// The registers get what the last period has decided, and the driver decides on the next one: in this order, as on the DS.
    fn period(&mut self) {
        let voices = &mut self.voices;
        self.driver.take_writes(|c, write, volume, timer, pan| {
            let v = &mut voices[c];
            match write {
                Write::Stop => {
                    (v.is_on, v.set.is_busy) = (false, false);
                    return;
                }
                Write::Start(instrument) => {
                    let delay = self.song.instruments.get(usize::from(instrument));
                    v.at = -delay.map_or(0, |i| i64::from(i.delay));
                    v.left = timer.into();
                    (v.is_on, v.set.is_busy) = (true, true);
                    v.set.instrument = instrument;
                    v.set.starts = v.set.starts.wrapping_add(1);
                }
                Write::Change => {}
            }
            (v.set.factor, v.set.divider) = (volume.factor, volume.divider);
            (v.set.timer, v.set.pan) = (timer, pan);
        });
        let busy = self.voices.map(|v| v.set.is_busy);
        let went_on = self.driver.period(&self.song, |c| busy[c]);
        debug_assert_eq!(went_on, Ok(()), "`Song::open` has gone through all of it");
    }

    /// The next sample at [`MIXER_HZ`], left and right. It never ends.
    pub fn next_sample(&mut self) -> [i16; 2] {
        self.turn();
        self.left -= i64::from(SAMPLE);
        self.played += 1;
        let mut sum = [0; 2];
        for v in self.voices.iter_mut().filter(|v| v.is_on) {
            v.go_on(&self.song);
            let s = v.sample(&self.song);
            (sum[0], sum[1]) = (sum[0] + s[0], sum[1] + s[1]);
        }
        // Too loud is cut off, as the DS does it.
        sum.map(|s| (s >> 8).clamp(-0x8000, 0x7FFF) as i16)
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
