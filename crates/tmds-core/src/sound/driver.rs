//! What the game's sound driver makes of a piece of music, 192 times a second: which channel plays what, how high, how loud and
//! where (`docs/formats/sound.md` 5.3 to 5.5). Whole numbers, as on the DS. No samples are made here: that is [`super::synth`].
//!
//! Its tables are worked out by their formulas. That they are the driver's to the last number, and that every channel gets the same values
//! in every period, is checked with the driver's own machine code (`docs/oracle.md`).

use std::sync::LazyLock;

use super::music::Song;
use super::sequence::{DEPTH, Event, TRACKS};

pub(super) const CHANNELS: usize = 16;
/// Silence, in tenths of a decibel.
const SILENT: i32 = -723;
/// The lowest a volume is counted.
const LOWEST: i32 = -0x8000;
/// What the counter of the tempo has to reach for a tick.
const TICK: u32 = 240;
/// The game sets its music to 126 of 127 (`SoundSystem::applyVolume`), a tenth of a decibel.
const GAME_VOLUME: i32 = -1;
/// The priority of a note that fades.
const FADING: u8 = 1;
/// The order in which channels are looked at for a new note.
const ORDER: [usize; CHANNELS] = [4, 5, 6, 7, 2, 0, 3, 1, 8, 9, 10, 11, 14, 12, 15, 13];
/// By how many bits each of the four dividers makes a sample smaller.
pub(super) const DIVIDERS: [u8; 4] = [0, 1, 2, 4];
/// Commands of one track in one tick. More would be a circle without a rest.
const MOST_COMMANDS: usize = 4096;

/// Steps of an octave in the pitch table: 64 for each semitone.
const OCTAVE: i32 = 768;

struct Tables {
    /// By how much a timer is longer, in 65536ths, for each step down.
    pitch: [u16; OCTAVE as usize],
    /// The square of a volume of 0 to 127, in tenths of a decibel.
    decibel: [i32; 128],
    /// The register's volume for [`SILENT`] to 0.
    volume: [Volume; (1 - SILENT) as usize],
}

/// As in a channel's register: 0 to 127, and which of the [`DIVIDERS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Volume {
    pub factor: u8,
    pub divider: u8,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    pitch: std::array::from_fn(|i| {
        let longer = (i as f64 / f64::from(OCTAVE)).exp2() - 1.0;
        (longer * 65536.0).round() as u16
    }),
    decibel: std::array::from_fn(|v| match v {
        0 => LOWEST,
        v => ((400.0 * (v as f64 / 127.0).log10()).round() as i32).max(SILENT + 1),
    }),
    volume: std::array::from_fn(|i| {
        let tenths = i as i32 + SILENT;
        // The quieter it is, the smaller the samples are made first, so that the factor keeps its precision.
        let divider = match tenths {
            ..-240 => 3,
            -240..-120 => 2,
            -120..-60 => 1,
            _ => 0,
        };
        let height = 10f64.powf(f64::from(tenths) / 200.0);
        let whole = f64::from(128 << DIVIDERS[usize::from(divider)]);
        // The hardware takes 127 for 128, so there is no 127.
        let factor = match (height * whole).round() as u8 {
            _ if tenths == SILENT => 0,
            f @ 127..=128 => f - 1,
            f => f,
        };
        Volume { factor, divider }
    }),
});

impl Volume {
    /// For tenths of a decibel (`SND_CalcChannelVolume`).
    fn of(tenths: i32) -> Self {
        TABLES.volume[(tenths.clamp(SILENT, 0) - SILENT) as usize]
    }

    /// To compare two of them.
    fn height(self) -> u32 {
        (u32::from(self.factor) << 4) >> DIVIDERS[usize::from(self.divider)]
    }
}

/// The timer of a recording that is played so much higher, in 64ths of a semitone (`SND_CalcTimer`).
fn timer(recorded: u16, pitch: i32) -> u16 {
    let down = -pitch;
    let longer = 0x1_0000 + u64::from(TABLES.pitch[down.rem_euclid(OCTAVE) as usize]);
    let timer = u64::from(recorded) * longer;
    let octaves = down.div_euclid(OCTAVE);
    let timer = match 16 - octaves {
        right @ 0.. => timer >> right.min(63),
        // At least 65536 before: more than any timer.
        _ => u64::MAX,
    };
    timer.clamp(0x10, 0xFFFF) as u16
}

/// What an instrument's release takes away in each period, in 128ths of a tenth of a decibel.
pub(super) fn release_rate(release: u8) -> i32 {
    match release {
        127.. => 0xFFFF,
        126 => 0x3C00,
        50.. => 0x1E00 / (126 - i32::from(release)),
        _ => i32::from(release) * 2 + 1,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    /// A note's first period. The attack of all instruments is the fastest there is, so it is over after it.
    #[default]
    Begins,
    /// Decay and sustain are at their highest: nothing changes.
    Holds,
    Fades,
}

/// The driver's own notes on a channel.
#[derive(Debug, Clone, Copy)]
struct Channel {
    is_active: bool,
    track: u8,
    priority: u8,
    instrument: u8,
    key: u8,
    velocity: u8,
    /// Ticks to its end.
    length: u32,
    stage: Stage,
    /// In 128ths of a tenth of a decibel.
    envelope: i32,
    /// From its track: tenths of a decibel, 64ths of a semitone, -64 to 63.
    track_volume: i32,
    track_pitch: i32,
    track_pan: i32,
    volume: Volume,
    timer: u16,
    pan: u8,
    /// For the registers, with the next period.
    stops: bool,
    starts: bool,
    changes: bool,
}

impl Channel {
    const IDLE: Self = Self {
        is_active: false,
        track: 0,
        priority: 0,
        instrument: 0,
        key: 60,
        velocity: 127,
        length: 0,
        stage: Stage::Begins,
        envelope: SILENT * 128,
        track_volume: 0,
        track_pitch: 0,
        track_pan: 0,
        volume: Volume {
            factor: 0,
            divider: 0,
        },
        timer: 0,
        pan: 0,
        stops: false,
        starts: false,
        changes: false,
    };
}

#[derive(Debug, Clone, Copy)]
struct Track {
    is_open: bool,
    /// The number of the next event.
    at: usize,
    /// Ticks before it.
    rest: u32,
    calls: [usize; DEPTH],
    depth: usize,
    note_wait: bool,
    instrument: u8,
    volume: u8,
    pan: u8,
    bend: i8,
    bend_range: u8,
}

impl Track {
    const NEW: Self = Self {
        is_open: false,
        at: 0,
        rest: 0,
        calls: [0; DEPTH],
        depth: 0,
        note_wait: true,
        instrument: 0,
        volume: 127,
        pan: 64,
        bend: 0,
        bend_range: 2,
    };
}

/// Where a track stands: everything that decides which events come next.
pub(super) type Place = (bool, usize, u32, [usize; DEPTH], usize, bool);

/// The channels as their registers are set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Write {
    /// The channel falls silent at once.
    Stop,
    /// It plays this instrument from its beginning.
    Start(u8),
    /// It goes on with new values.
    Change,
}

/// The driver with one piece.
#[derive(Debug, Clone)]
pub(super) struct Driver {
    tracks: [Track; TRACKS],
    channels: [Channel; CHANNELS],
    tempo: u16,
    tempo_counter: u32,
    pub ticks: u32,
    /// Commands that have been carried out.
    pub commands: u64,
}

impl Driver {
    pub fn new() -> Self {
        let mut tracks = [Track::NEW; TRACKS];
        tracks[0].is_open = true;
        Self {
            tracks,
            channels: [Channel::IDLE; CHANNELS],
            tempo: 120,
            // The first tick comes at once.
            tempo_counter: TICK,
            ticks: 0,
            commands: 0,
        }
    }

    /// What another piece has left in the channels when it was stopped: the quietest of the free ones gets the next note.
    pub fn leave(&mut self, volumes: [(u8, u8); CHANNELS]) {
        for (c, (factor, divider)) in self.channels.iter_mut().zip(volumes) {
            c.volume = Volume { factor, divider };
        }
    }

    pub fn places(&self) -> [Place; TRACKS] {
        self.tracks
            .map(|t| (t.is_open, t.at, t.rest, t.calls, t.depth, t.note_wait))
    }

    /// The notes that the last period has begun: track, key and length in ticks.
    pub fn new_notes(&self) -> impl Iterator<Item = (u8, u8, u32)> + '_ {
        let new = self.channels.iter().filter(|c| c.starts);
        new.map(|c| (c.track, c.key, c.length))
    }

    /// Tells what the last period has decided for the registers: the channel, what to do, and volume, timer and pan.
    pub fn take_writes(&mut self, mut write: impl FnMut(usize, Write, Volume, u16, u8)) {
        for (i, c) in self.channels.iter_mut().enumerate() {
            let mut tell = |w| write(i, w, c.volume, c.timer, c.pan);
            if std::mem::take(&mut c.stops) {
                tell(Write::Stop);
            }
            if std::mem::take(&mut c.starts) {
                tell(Write::Start(c.instrument));
            } else if c.changes {
                tell(Write::Change);
            }
            c.changes = false;
        }
    }

    /// One period. `is_busy`: whether a channel's recording still plays.
    ///
    /// # Errors
    /// The notes do something that the game's music never does. [`Song::open`] has gone through all of them, so a song that is there has none.
    pub fn period(
        &mut self,
        song: &Song,
        is_busy: impl Fn(usize) -> bool,
    ) -> Result<(), &'static str> {
        while self.tempo_counter >= TICK {
            self.tempo_counter -= TICK;
            self.tick(song)?;
        }
        self.tempo_counter += u32::from(self.tempo);
        for t in 0..TRACKS {
            if self.tracks[t].is_open {
                self.update_track(t);
            }
        }
        self.update_channels(song, is_busy);
        Ok(())
    }

    fn tick(&mut self, song: &Song) -> Result<(), &'static str> {
        self.ticks = self.ticks.wrapping_add(1);
        for t in 0..TRACKS {
            if !self.tracks[t].is_open {
                continue;
            }
            for c in &mut self.channels {
                if c.is_active && usize::from(c.track) == t {
                    c.length = c.length.saturating_sub(1);
                }
            }
            let track = &mut self.tracks[t];
            track.rest = track.rest.saturating_sub(1);
            let mut commands = 0;
            while self.tracks[t].rest == 0 {
                self.command(t, song)?;
                commands += 1;
                self.commands += 1;
                if commands > MOST_COMMANDS {
                    return Err("a track goes in a circle without a rest");
                }
            }
        }
        Ok(())
    }

    fn command(&mut self, t: usize, song: &Song) -> Result<(), &'static str> {
        let track = &mut self.tracks[t];
        let event = song.events.get(track.at).copied();
        track.at += 1;
        match event.ok_or("a track runs out of its notes")? {
            Event::Note {
                key,
                velocity,
                length,
            } => {
                if track.note_wait {
                    track.rest = length;
                }
                let instrument = track.instrument;
                self.note(t, song, (key, velocity, length, instrument));
            }
            Event::Rest(ticks) => track.rest = ticks,
            Event::Instrument(n) => track.instrument = n,
            Event::Open { track: other, to } => {
                let new = &mut self.tracks[usize::from(other)];
                if new.is_open {
                    return Err("a track is opened twice");
                }
                (new.is_open, new.at) = (true, to);
            }
            Event::Jump(to) => track.at = to,
            Event::Call(to) => {
                let slot = track.calls.get_mut(track.depth);
                *slot.ok_or("more than three calls inside of each other")? = track.at;
                track.depth += 1;
                track.at = to;
            }
            Event::Return => {
                track.depth = track
                    .depth
                    .checked_sub(1)
                    .ok_or("a return without a call")?;
                // Nothing is left of it, or two equal places would look different.
                track.at = std::mem::take(&mut track.calls[track.depth]);
            }
            Event::Pan(v) => track.pan = v,
            Event::Volume(v) => track.volume = v,
            Event::Bend(v) => track.bend = v,
            Event::BendRange(v) => track.bend_range = v,
            Event::NoteWait(on) => track.note_wait = on,
            Event::Tempo(v) => self.tempo = v,
        }
        Ok(())
    }

    /// Takes a channel for a note: the one that matters least, and of those the quietest (`SND_AllocExChannel`).
    fn note(
        &mut self,
        t: usize,
        song: &Song,
        (key, velocity, length, instrument): (u8, u8, u32, u8),
    ) {
        let allowed = ORDER.iter().filter(|c| song.channels & 1 << **c != 0);
        let least = allowed.min_by_key(|c| {
            let c = &self.channels[**c];
            (c.priority, c.volume.height())
        });
        let Some(c) = least.map(|c| &mut self.channels[*c]) else {
            return;
        };
        if song.priority < c.priority {
            return;
        }
        *c = Channel {
            is_active: true,
            track: t as u8,
            priority: song.priority,
            instrument,
            key,
            velocity,
            length,
            // What was heard before stops when this one starts.
            stops: true,
            starts: true,
            volume: Volume {
                factor: 127,
                divider: 0,
            },
            timer: c.timer,
            pan: c.pan,
            ..Channel::IDLE
        };
    }

    /// Hands a track's values to its notes, and lets those fade that are at their end.
    fn update_track(&mut self, t: usize) {
        let track = &self.tracks[t];
        let volume = TABLES.decibel[usize::from(track.volume)] + GAME_VOLUME;
        let pitch = (i32::from(track.bend) * (i32::from(track.bend_range) << 6)) >> 7;
        let pan = i32::from(track.pan) - 64;
        for c in &mut self.channels {
            if !c.is_active || usize::from(c.track) != t || c.stage == Stage::Fades {
                continue;
            }
            (c.track_volume, c.track_pitch, c.track_pan) = (volume, pitch, pan);
            if c.length == 0 {
                (c.priority, c.stage) = (FADING, Stage::Fades);
            }
        }
    }

    /// `SND_ExChannelMain`.
    fn update_channels(&mut self, song: &Song, is_busy: impl Fn(usize) -> bool) {
        for (i, c) in self.channels.iter_mut().enumerate() {
            let Some(instrument) = song.instruments.get(usize::from(c.instrument)) else {
                continue;
            };
            if !c.is_active {
                continue;
            }
            let mut is_over = !c.starts && !is_busy(i);
            if !is_over {
                match c.stage {
                    Stage::Begins => (c.envelope, c.stage) = (0, Stage::Holds),
                    Stage::Holds => {}
                    Stage::Fades => c.envelope -= instrument.release,
                }
            }
            let volume = TABLES.decibel[usize::from(c.velocity)] + (c.envelope >> 7);
            let volume = volume + c.track_volume;
            if !is_over && c.stage == Stage::Fades && volume <= SILENT {
                (c.stops, c.starts, c.changes) = (true, false, false);
                is_over = true;
            }
            if is_over {
                (c.is_active, c.priority, c.volume.factor, c.volume.divider) = (false, 0, 0, 0);
                continue;
            }
            let pitch = (i32::from(c.key) - i32::from(instrument.root)) * 64 + c.track_pitch;
            let pan = (i32::from(instrument.pan) + c.track_pan).clamp(0, 127) as u8;
            let now = (Volume::of(volume), timer(instrument.timer, pitch), pan);
            c.changes |= now != (c.volume, c.timer, c.pan);
            (c.volume, c.timer, c.pan) = now;
        }
    }
}

/// What the driver's functions give here, to be compared with its own.
pub struct DriverTables {
    pub decibel_square: [i16; 128],
    /// For tenths of a decibel: the divider in the high byte, the factor in the low one.
    pub volume: fn(i32) -> u16,
    /// For a recording's timer and a pitch.
    pub timer: fn(u16, i32) -> u16,
}

#[doc(hidden)]
pub fn driver_tables() -> DriverTables {
    DriverTables {
        decibel_square: TABLES.decibel.map(|v| v as i16),
        volume: |tenths| {
            let v = Volume::of(tenths);
            u16::from_be_bytes([v.divider, v.factor])
        },
        timer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sum that lies on an edge could be rounded another way in another program. None does.
    #[test]
    fn the_formulas_are_far_from_the_edges() {
        let edge = |v: f64| (v.fract().abs() - 0.5).abs();
        for i in 0..768 {
            assert!(edge(((f64::from(i) / 768.0).exp2() - 1.0) * 65536.0) > 1e-4);
        }
        for v in 1..128 {
            assert!(edge(400.0 * (f64::from(v) / 127.0).log10()) > 1e-4);
        }
        for tenths in SILENT + 1..=0 {
            let height = 10f64.powf(f64::from(tenths) / 200.0) * 2048.0;
            for whole in [1.0, 8.0, 4.0, 16.0] {
                assert!(edge(height / whole) > 1e-5, "{tenths}");
            }
        }
    }

    #[test]
    fn volumes_and_timers() {
        let of = |tenths| {
            let v = Volume::of(tenths);
            (v.factor, v.divider)
        };
        assert_eq!((of(0), of(50), of(-1)), ((127, 0), (127, 0), (126, 0)));
        assert_eq!((of(-60), of(-61)), ((64, 0), (126, 1)), "half as high");
        assert_eq!((of(-723), of(-9999)), ((0, 3), (0, 3)));
        assert_eq!(timer(1000, 0), 1000);
        assert_eq!((timer(1000, 768), timer(1000, -768)), (500, 2000));
        assert_eq!((timer(1000, 9999), timer(1000, -9999)), (16, 0xFFFF));
        assert_eq!((timer(1, i32::MAX), timer(1, -i32::MAX)), (16, 0xFFFF));
        // A semitone is a twelfth of an octave.
        assert_eq!(timer(10_000, 64), 9438);
        assert_eq!(
            [0, 49, 50, 123, 126, 127].map(release_rate),
            [1, 99, 101, 2560, 0x3C00, 0xFFFF]
        );
    }
}
