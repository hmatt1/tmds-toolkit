//! A piece of music, ready to be played: its notes, its instruments, and how long it is (`docs/formats/sound.md` 5).

use std::collections::HashMap;
use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};

use super::driver::{Driver, release_rate};
use super::sequence::{self, Event};
use super::{BASE_CLOCK_HZ, SoundArchive, SoundError, WaveFormat};
use crate::bytes;

/// The driver's period, in ticks of the sound's clock ([`BASE_CLOCK_HZ`]): 0xAA8 ticks of the system's clock, which are 64 of the processor's
/// or 32 of these.
pub(super) const PERIOD: u32 = 0xAA8 * 32;
/// The channels that the game's output effect takes away from everybody else, in all three sound modes: it records the sum of the others and plays
/// it through these two (`SoundSystem::setSoundMode`, `NNSi_SndCaptureStart`). It runs in every race.
pub const OUTPUT_EFFECT: u16 = 1 << 1 | 1 << 3;
/// The longest piece that is looked through for its loop: three quarters of an hour. The game's have two minutes.
const MOST_PERIODS: u32 = 1 << 19;
/// Commands in that time, for a piece that somebody has made to keep us busy. The game's need less than 40 000.
const MOST_COMMANDS: u64 = 1 << 23;
/// Samples of all its recordings together: 32 MB. The game's pieces have less than half a million.
const MOST_SAMPLES: usize = 1 << 24;

/// An instrument with its recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Instrument {
    pub samples: Vec<i16>,
    pub loop_start: Option<usize>,
    /// Periods of its timer that go by before its first sample.
    pub delay: u8,
    pub timer: u16,
    /// The note at which it sounds as recorded.
    pub root: u8,
    pub pan: u8,
    pub release: i32,
}

/// A note as it is played, for a picture of the piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    /// From the piece's beginning, in seconds.
    pub start_s: f64,
    /// Without its fading.
    pub length_s: f64,
    /// 60 is the C in the middle, and 1 is a semitone.
    pub key: u8,
    pub track: u8,
}

/// See the module's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub(super) events: Vec<Event>,
    pub(super) instruments: Vec<Instrument>,
    pub(super) priority: u8,
    /// The channels it may use, a bit each.
    pub(super) channels: u16,
    /// Periods to where it goes back to, and to where it does that.
    loop_start: u32,
    end: u32,
}

impl Song {
    /// Reads a piece by its name in the archive (letters in any case), with its bank and all its recordings. `locked`: the channels that it cannot
    /// have although its player may use them, a bit each ([`OUTPUT_EFFECT`]); [`super::Music::open`] knows them for the game's pieces.
    ///
    /// # Errors
    /// There is no such piece, or it needs something that the game's music does not and that is not played here.
    pub fn open(
        bytes: &[u8],
        archive: &SoundArchive,
        name: &str,
        locked: u16,
    ) -> Result<Self, SoundError> {
        let all = archive.sequences.iter();
        let record = all.into_iter().find(|s| s.name.eq_ignore_ascii_case(name));
        let record = record.ok_or_else(|| SoundError::NeedsMore {
            name: name.to_owned(),
            reason: "the archive has no such piece",
        })?;
        let needs = |reason| SoundError::NeedsMore {
            name: record.name.clone(),
            reason,
        };
        if record.volume != 127 {
            return Err(needs("its own volume is not the full one"));
        }
        if record.priority > 127 {
            return Err(needs("its priority is above 127"));
        }
        let (at, len) = record.notes;
        let notes = bytes::slice(bytes, at, len).ok_or(SoundError::OutOfBounds {
            what: "the notes",
            offset: at,
            len,
            size: bytes.len(),
        })?;
        let events = sequence::read(notes)?;
        let bank = archive.banks.get(usize::from(record.bank));
        let count = bank.map_or(0, |b| b.instruments.len());
        for e in &events {
            if let Event::Instrument(n) = *e
                && usize::from(n) >= count
            {
                return Err(SoundError::Missing {
                    what: "instrument",
                    number: n.into(),
                    count,
                });
            }
        }
        if count == 0 {
            return Err(needs("it has no instruments"));
        }
        let mut instruments = Vec::with_capacity(count);
        let mut samples = 0;
        for n in 0..count {
            let n = u8::try_from(n).map_err(|_| needs("it has too many instruments"))?;
            let (i, wave) = archive.wave(record.bank, n)?;
            if [i.attack, i.decay, i.sustain] != [127; 3] {
                return Err(needs("an instrument has an attack, a decay or a sustain"));
            }
            if [i.release, i.pan, i.root_note].iter().any(|v| *v > 127) {
                return Err(needs("an instrument has a value above 127"));
            }
            // Many instruments can have the same recording.
            samples += wave.sample_count();
            if samples > MOST_SAMPLES {
                return Err(needs("its recordings are too long together"));
            }
            instruments.push(Instrument {
                loop_start: wave.loop_start(),
                // Three, and the header of ADPCM is as long as eight samples (GBATEK).
                delay: if wave.format() == WaveFormat::ImaAdpcm {
                    11
                } else {
                    3
                },
                timer: wave.timer(),
                root: i.root_note,
                pan: i.pan,
                release: release_rate(i.release),
                samples: wave.decode(bytes)?.into_samples(),
            });
        }
        let channels = record.channels & !locked;
        if channels == 0 {
            return Err(needs("it may use no sound channel"));
        }
        let mut song = Self {
            events,
            instruments,
            // The player's and the track's, which no piece changes.
            priority: record.priority + 64,
            channels,
            loop_start: 0,
            end: 0,
        };
        (song.loop_start, song.end) = song.find_loop().map_err(needs)?;
        Ok(song)
    }

    /// For tests: a soft wave of 100 Hz, from the beginning on, for ever.
    #[doc(hidden)]
    pub fn made_up() -> Self {
        let turn = |i: usize| (i as f64 / 160.0 * std::f64::consts::TAU).sin();
        let tone = Instrument {
            samples: (0..160).map(|i| (turn(i) * 6000.0) as i16).collect(),
            loop_start: Some(0),
            delay: 3,
            timer: (BASE_CLOCK_HZ / 16_000) as u16,
            root: 60,
            pan: 64,
            release: release_rate(123),
        };
        let mut song = Self {
            events: vec![
                Event::Note {
                    key: 60,
                    velocity: 127,
                    length: 2000,
                },
                Event::Jump(0),
            ],
            instruments: vec![tone],
            priority: 128,
            channels: 0xFF,
            loop_start: 0,
            end: 0,
        };
        let found = song.find_loop();
        debug_assert!(found.is_ok(), "{found:?}");
        (song.loop_start, song.end) = found.unwrap_or_default();
        song
    }

    /// Goes through the notes in silence, until all tracks stand where they have stood before.
    fn find_loop(&self) -> Result<(u32, u32), &'static str> {
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        let mut been = HashMap::new();
        let mut driver = Driver::new();
        let mut ticks = 0;
        for period in 0..MOST_PERIODS {
            driver.period(self, |_| true)?;
            if driver.commands > MOST_COMMANDS {
                return Err("it has too many commands");
            }
            if std::mem::replace(&mut ticks, driver.ticks) == driver.ticks {
                continue;
            }
            // 64 bits tell so few places apart.
            if let Some(before) = been.insert(hasher.hash_one(driver.places()), period) {
                return Ok((before, period));
            }
        }
        Err("it does not repeat within three quarters of an hour")
    }

    /// All notes from its beginning until it goes back, in their order.
    pub fn notes(&self) -> Vec<Note> {
        let mut driver = Driver::new();
        let mut all = Vec::new();
        // A tempo of 0 has no second tick.
        let tick_s = Self::seconds(240) / f64::from(self.tempo().max(1));
        for period in 0..self.end {
            if driver.period(self, |_| true).is_err() {
                break;
            }
            all.extend(driver.new_notes().map(|(track, key, ticks)| Note {
                start_s: Self::seconds(period),
                length_s: f64::from(ticks) * tick_s,
                key,
                track,
            }));
            driver.take_writes(|_, _, _, _, _| {});
        }
        all
    }

    fn seconds(periods: u32) -> f64 {
        f64::from(periods) * f64::from(PERIOD) / f64::from(BASE_CLOCK_HZ)
    }

    /// How long it is until it goes back.
    pub fn duration_s(&self) -> f64 {
        Self::seconds(self.end)
    }

    /// Where it goes back to.
    pub fn loop_start_s(&self) -> f64 {
        Self::seconds(self.loop_start)
    }

    /// Where in the piece it is after so many seconds of playing.
    pub fn place_s(&self, played_s: f64) -> f64 {
        let (start, end) = (self.loop_start_s(), self.duration_s());
        if played_s < end {
            played_s
        } else {
            start + (played_s - start) % (end - start)
        }
    }

    /// Beats per minute at its beginning.
    pub fn tempo(&self) -> u16 {
        let first = self.events.iter().find_map(|e| match e {
            Event::Tempo(t) => Some(*t),
            _ => None,
        });
        first.unwrap_or(120)
    }

    /// Tracks, notes and instruments.
    pub fn counts(&self) -> [usize; 3] {
        let of = |is: fn(&Event) -> bool| self.events.iter().filter(|e| is(e)).count();
        [
            1 + of(|e| matches!(e, Event::Open { .. })),
            of(|e| matches!(e, Event::Note { .. })),
            self.instruments.len(),
        ]
    }

    /// How many notes can sound at once.
    pub fn channels(&self) -> u32 {
        self.channels.count_ones()
    }
}
