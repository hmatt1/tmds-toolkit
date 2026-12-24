//! The music as tmds-core plays it against the game's own sound driver, the ARM7 machine code of the ROM (`docs/oracle.md`): in every period
//! every register of every sound channel. Needs `--features unicorn`, `TMDS_ROM` and `TMDS_DECOMP_DIR`; ignored by default.
#![cfg(feature = "unicorn")]

mod common;

use std::sync::Arc;

use common::{rom_bytes, u16_at, u32_at};
use tmds_core::sound::{
    LOOKS_LATER, OUTPUT_EFFECT, SOUND_DATA_PATH, Song, SoundArchive, SoundLibrary, Synth, Wave,
};
use tmds_oracle::rom_sound::{ARCHIVE, BiosTables, RomSound, SoundChannel};

const WHY: &str = "the driver runs";
/// 126 of 127, which is what the game sets.
const GAME_VOLUME: i16 = -1;

/// The tables of the BIOS, out of the SDK's source.
fn tables() -> BiosTables {
    let dir = std::env::var_os("TMDS_DECOMP_DIR").filter(|p| !p.is_empty());
    let dir = dir.expect("TMDS_DECOMP_DIR is not set: the BIOS's tables come from it");
    let path = "src/vendor/NitroSDK/src/snd/common/src/snd_util.c";
    let text = std::fs::read(std::path::Path::new(&dir).join(path)).expect("snd_util.c");
    let text = String::from_utf8_lossy(&text);
    let numbers = |name: &str| -> Vec<u16> {
        let (_, rest) = text.split_once(name).expect("the table");
        let (_, rest) = rest.split_once('{').expect("its beginning");
        let (table, _) = rest.split_once("};").expect("its end");
        let lines = table.lines().filter_map(|l| l.split("//").next());
        let all = lines.flat_map(|l| l.split(',')).map(str::trim);
        let all = all.filter_map(|n| n.strip_prefix("0x"));
        all.map(|n| u16::from_str_radix(n, 16).expect("a number"))
            .collect()
    };
    let t = BiosTables {
        pitch: numbers("PitchTable["),
        volume: numbers("VolumeTable[").iter().map(|v| *v as u8).collect(),
    };
    assert_eq!((t.pitch.len(), t.volume.len()), (768, 724));
    t
}

/// Where a piece's parts are, found without tmds-core: its notes, the bank's file, the wave archive's file.
fn parts(sdat: &[u8], number: usize) -> [u32; 3] {
    let (info, fat) = (u32_at(sdat, 0x18) as usize, u32_at(sdat, 0x20) as usize);
    let record = |kind: usize, n: usize| {
        let list = info + u32_at(sdat, info + 8 + 4 * kind) as usize;
        info + u32_at(sdat, list + 4 + 4 * n) as usize
    };
    let file = |n: u32| u32_at(sdat, fat + 12 + 16 * n as usize);
    let piece = record(0, number);
    let notes = file(u32_at(sdat, piece));
    let bank = record(2, u16_at(sdat, piece + 4).into());
    let waves = record(3, u16_at(sdat, bank + 4).into());
    [
        notes + u32_at(sdat, notes as usize + 0x18),
        file(u32_at(sdat, bank)),
        file(u32_at(sdat, waves) & 0xff_ffff),
    ]
}

struct Compared {
    periods: u32,
    /// Notes that were started, and how many of them on a channel that still played.
    starts: u32,
    stolen: u32,
    /// Recordings that came to their end by themselves.
    ended: u32,
    most_at_once: usize,
}

/// Plays both side by side for so many seconds.
fn compare(
    rom: &[u8],
    tables: &BiosTables,
    sdat: &[u8],
    name: &str,
    seconds: f64,
    [locked, volume]: [i16; 2],
) -> Compared {
    let locked = locked as u16;
    let archive = SoundArchive::parse(sdat).unwrap_or_else(|e| panic!("{name}: {e}"));
    let song = Song::open(sdat, &archive, name, locked).unwrap_or_else(|e| panic!("{name}: {e}"));
    let number = archive.sequences.iter().position(|s| s.name == name);
    let number = number.expect("the piece");
    let record = &archive.sequences[number];
    let count = archive.banks[usize::from(record.bank)].instruments.len();
    let waves: Vec<Wave> = (0..count)
        .map(|i| archive.wave(record.bank, i as u8).expect("a wave").1)
        .collect();
    let mut game = RomSound::from_rom(rom, tables.clone()).expect(WHY);
    let start = parts(sdat, number);
    game.play(
        sdat,
        start,
        [record.channels, locked],
        record.priority,
        volume,
    )
    .expect(WHY);

    let mut ours = Synth::new(Arc::new(song));
    let mut c = Compared {
        periods: 0,
        starts: 0,
        stolen: 0,
        ended: 0,
        most_at_once: 0,
    };
    let mut before = ours.registers();
    while ours.played_s() < seconds {
        assert!(ours.turn(), "a period begins");
        game.write().expect(WHY);
        let now = ours.registers();
        for (i, (ours, game)) in now.iter().zip(game.channels().expect(WHY)).enumerate() {
            if locked & 1 << i != 0 {
                assert_eq!((ours.starts, game.starts), (0, 0), "it is locked");
                continue;
            }
            let place = || format!("{name}, period {}, channel {i}", c.periods);
            assert_eq!(ours.starts, game.starts, "{}", place());
            if ours.starts == 0 {
                assert_eq!(game.control, 0, "{}", place());
                continue;
            }
            let w = &waves[usize::from(ours.instrument)];
            let at = w.offset() as u32;
            let data = [6, 8].map(|k| at as usize + k);
            let repeat = if w.loop_start().is_some() { 1 } else { 2 };
            let want = SoundChannel {
                control: u32::from(ours.is_busy) << 31
                    | u32::from(sdat[at as usize]) << 29
                    | repeat << 27
                    | u32::from(ours.pan) << 16
                    | u32::from(ours.divider) << 8
                    | u32::from(ours.factor),
                source: ARCHIVE + at + 12,
                timer: ours.timer.wrapping_neg(),
                loop_start: u16_at(sdat, data[0]),
                length: u32_at(sdat, data[1]),
                starts: ours.starts,
            };
            assert_eq!(want, game, "{}", place());
            let new = ours.starts - before[i].starts;
            c.starts += new;
            c.stolen += u32::from(new > 0 && before[i].is_busy);
        }
        c.most_at_once = c.most_at_once.max(now.iter().filter(|r| r.is_busy).count());
        c.periods += 1;
        // Our hardware goes on and tells the game's driver what has ended: until that looks, and then to the next period.
        before = now;
        for to_the_look in [true, false] {
            if to_the_look {
                for _ in 0..LOOKS_LATER {
                    ours.next_sample();
                }
            } else {
                game.decide().expect(WHY);
                while !is_due(&ours) {
                    ours.next_sample();
                }
            }
            let was = std::mem::replace(&mut before, ours.registers());
            for (i, (was, is)) in was.iter().zip(&before).enumerate() {
                if was.is_busy && !is.is_busy {
                    game.end(i).expect(WHY);
                    c.ended += 1;
                }
            }
        }
    }
    c
}

/// Whether the next thing is the driver's turn.
fn is_due(s: &Synth) -> bool {
    // A copy, since the turn itself is to be compared.
    s.clone().turn()
}

fn sound_data(rom: &[u8]) -> Vec<u8> {
    let rom = tmds_core::rom::Rom::open(rom).expect("the supported ROM");
    rom.file(SOUND_DATA_PATH).expect("the sounds").to_vec()
}

/// All four pieces, from the beginning until they have gone back twice. In a race the output effect has two channels, and in the menus after the first
/// race as well.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR (and --features unicorn)"]
fn the_games_music_is_the_drivers() {
    let rom = rom_bytes();
    let (tables, sdat) = (tables(), sound_data(&rom));
    let library = SoundLibrary::parse(&sdat).expect("the library");
    assert_eq!(library.music.len(), 4);
    let (mut periods, mut starts) = (0, 0);
    for m in &library.music {
        let song = m.open(&sdat).expect("a song");
        let seconds = song.duration_s() * 2.0 - song.loop_start_s() + 5.0;
        let both = [m.locked(), OUTPUT_EFFECT];
        for locked in &both[usize::from(both[0] == both[1])..] {
            let volume = [*locked as i16, GAME_VOLUME];
            let c = compare(&rom, &tables, &sdat, &m.name, seconds, volume);
            eprintln!(
                "{}, {locked:#x} locked: {seconds:.0} s, {} periods, {} notes, {} on a channel that still played, {} recordings ended, {} at once",
                m.name, c.periods, c.starts, c.stolen, c.ended, c.most_at_once
            );
            assert!(c.starts > 1000);
            periods += c.periods;
            starts += c.starts;
        }
    }
    eprintln!("{periods} periods, {starts} notes: no difference");
}

/// The comparison sees a tenth of a decibel.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR (and --features unicorn)"]
#[should_panic(expected = "SEQARC_RallyMusic, period")]
fn a_wrong_volume_is_seen() {
    let rom = rom_bytes();
    let sdat = sound_data(&rom);
    compare(&rom, &tables(), &sdat, "SEQARC_RallyMusic", 5.0, [0xa, 0]);
}

/// The formulas of our tables against the driver's own functions.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR (and --features unicorn)"]
fn the_tables_are_the_drivers() {
    let mut game = RomSound::from_rom(&rom_bytes(), tables()).expect(WHY);
    let ours = tmds_core::sound::driver_tables();
    assert_eq!(ours.decibel_square, game.decibel_square().expect(WHY));
    for tenths in -1000..100 {
        assert_eq!((ours.volume)(tenths), game.volume(tenths).expect(WHY));
    }
    let mut rng = Rng(7);
    for i in 0..20_000 {
        let recorded = rng.below(0xffff) as u16 + 1;
        let pitch = if i < 4000 {
            i - 2000
        } else {
            rng.below(40_000) as i32 - 20_000
        };
        let want = game.timer(recorded, pitch).expect(WHY);
        assert_eq!((ours.timer)(recorded, pitch), want, "{recorded} {pitch}");
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as u32 % n
    }
    fn between(&mut self, low: u32, high: u32) -> u32 {
        low + self.below(high - low + 1)
    }
}

/// Notes that nobody has written: everything the reader takes, in any order, with more notes than there are channels.
fn made_up(rng: &mut Rng, instruments: u32) -> Vec<u8> {
    fn long(out: &mut Vec<u8>, v: u32) {
        if v > 127 {
            out.push((v >> 7) as u8 | 0x80);
        }
        out.push(v as u8 & 0x7f);
    }
    let place = |v: usize| [v as u8, (v >> 8) as u8, (v >> 16) as u8];
    let tracks = rng.between(1, 16) as usize;
    let mut out = vec![0xfe, 0xff, 0xff];
    let speed = [90, 240, 700][rng.below(3) as usize];
    let length = rng.between(500, 4000);
    let (mut calls, mut opening) = (Vec::new(), None::<usize>);
    for t in 0..tracks {
        if let Some(at) = opening.take() {
            let here = place(out.len());
            out[at..at + 3].copy_from_slice(&here);
        }
        if t + 1 < tracks {
            // Each opens the next one, some of them only after a while.
            if rng.below(3) == 0 {
                out.push(0x80);
                long(&mut out, rng.between(1, 200));
            }
            out.extend([0x93, t as u8 + 1]);
            opening = Some(out.len());
            out.extend([0; 3]);
        }
        // From here on it goes round.
        let begin = out.len();
        let mut waits = rng.below(2) == 1;
        out.extend([0xc7, waits.into()]);
        let mut ticks = 0;
        while ticks < length {
            match rng.below(12) {
                0..=4 => {
                    let gate = rng.between(1, 300).min(length - ticks);
                    out.extend([rng.below(128) as u8, rng.below(128) as u8]);
                    long(&mut out, gate);
                    ticks += if waits { gate } else { 0 };
                }
                5 | 6 => {
                    let rest = rng.below(60).min(length - ticks);
                    out.push(0x80);
                    long(&mut out, rest);
                    ticks += rest;
                }
                7 => out.extend([0x81, rng.below(instruments) as u8]),
                8 => out.extend([0xc0, rng.below(128) as u8, 0xc1, rng.below(128) as u8]),
                9 => out.extend([0xc4, rng.below(256) as u8, 0xc5, rng.below(256) as u8]),
                10 if t == 0 => {
                    let tempo = rng.between(1, 3) * speed / 2;
                    out.push(0xe1);
                    out.extend((tempo.min(1023) as u16).to_le_bytes());
                }
                11 => {
                    out.push(0x95);
                    calls.push(out.len());
                    out.extend([0; 3]);
                    // It changes that.
                    waits = false;
                }
                _ => {
                    waits = !waits;
                    out.extend([0xc7, waits.into()]);
                }
            }
        }
        out.push(0x94);
        // All tracks begin in the same way each time round.
        out.extend(place(begin));
    }
    // What is called: a chord and new values, and in it one more call, and in that another one: as many as the driver remembers.
    let innermost = place(out.len());
    out.extend([0xc4, 20, 50, 100, 12, 0xfd]);
    let inner = place(out.len());
    out.extend([0xc0, 30, 0x95]);
    out.extend(innermost);
    out.extend([0xc5, 200, 0xfd]);
    let here = place(out.len());
    out.extend([0xc7, 0, 40, 90, 30, 47, 127, 10, 0xc1, 80, 0x95]);
    out.extend(inner);
    out.push(0xfd);
    for c in calls {
        out[c..c + 3].copy_from_slice(&here);
    }
    out
}

/// The game's pieces are only so many cases. Made-up ones on its instruments, some of which are taken for PCM8 or PCM16, with made-up releases, pans and notes
/// at which they sound as recorded, with other priorities, and with other channels up to all 16.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR (and --features unicorn)"]
fn made_up_pieces_are_the_drivers() {
    let rom = rom_bytes();
    let (tables, original) = (tables(), sound_data(&rom));
    let archive = SoundArchive::parse(&original).expect("the archive");
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut all, mut most) = ([0; 4], 0);
    let mut formats = [0; 3];
    for round in 0..60 {
        let number = round % archive.sequences.len();
        let record = &archive.sequences[number];
        let mut sdat = original.clone();
        let [notes, bank, _] = parts(&sdat, number).map(|p| p as usize);
        let count = u32_at(&sdat, bank + 0x38);
        for i in 0..count as usize {
            let at = bank + (u32_at(&sdat, bank + 0x3c + 4 * i) >> 8) as usize;
            sdat[at + 4] = rng.between(30, 90) as u8;
            sdat[at + 8] = rng.below(128) as u8;
            sdat[at + 9] = rng.below(128) as u8;
            let wave = archive.wave(record.bank, i as u8).expect("a wave").1;
            let format = rng.below(3) as u8;
            formats[usize::from(format)] += 1;
            sdat[wave.offset()] = format;
        }
        let list = |kind: usize, n: usize| {
            let info = u32_at(&sdat, 0x18) as usize;
            let list = info + u32_at(&sdat, info + 8 + 4 * kind) as usize;
            info + u32_at(&sdat, list + 4 + 4 * n) as usize
        };
        let (piece, player) = (list(0, number), list(4, 0));
        sdat[piece + 7] = rng.below(128) as u8;
        // None stands for all.
        let channels = [0x00ff, 0, 0xff00, rng.between(16, 0xffff) as u16][round / 4 % 4];
        sdat[player + 2..player + 4].copy_from_slice(&channels.to_le_bytes());
        let locked = [0, 0xa][round % 2];
        let new = made_up(&mut rng, count);
        let room = record.notes.1;
        assert!(new.len() <= room, "{} of {room}", new.len());
        sdat[notes..notes + new.len()].copy_from_slice(&new);
        let volume = [locked, GAME_VOLUME];
        let c = compare(&rom, &tables, &sdat, &record.name, 40.0, volume);
        for (sum, v) in all.iter_mut().zip([c.periods, c.starts, c.stolen, c.ended]) {
            *sum += v;
        }
        most = most.max(c.most_at_once);
    }
    let [periods, starts, stolen, ended] = all;
    eprintln!(
        "60 made-up pieces, {periods} periods, {starts} notes, {stolen} on a channel that still played, {ended} recordings ended, up to {most} at once, \
         recordings as PCM8, PCM16 and ADPCM: {formats:?}: no difference"
    );
    assert!(stolen > 1000 && ended > 1000 && most == 16);
}
