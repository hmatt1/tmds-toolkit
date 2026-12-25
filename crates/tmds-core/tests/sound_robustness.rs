//! The sound archive on made-up files (no ROM data): samples worked out by hand, and hostile input.

mod common;

use common::Rng;
use std::sync::Arc;

use tmds_core::sound::{
    MAX_LIST, MAX_SAMPLES, MIXER_HZ, OUTPUT_EFFECT, Playback, Song, SoundArchive, SoundError,
    SoundGroup, SoundLibrary, Synth, Wave, WaveFormat, horn_for_skin, listening_copy,
};

// ---- A made-up archive: one set of two effects, their bank and waves, one piece of music, one player. ----

fn words(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A wave: format, loop flag, timer, loop start and rest in words, data.
fn wave(format: u8, looped: u8, timer: u16, loop_start: u16, data: &[u8]) -> Vec<u8> {
    let mut v = vec![format, looped];
    v.extend(1000u16.to_le_bytes());
    v.extend(timer.to_le_bytes());
    v.extend(loop_start.to_le_bytes());
    v.extend((data.len() as u32 / 4 - u32::from(loop_start)).to_le_bytes());
    v.extend(data);
    v
}

/// A file inside the archive, padded to 32 bytes like the ROM's.
fn file(magic: &[u8; 4], body: &[u8]) -> (Vec<u8>, usize) {
    let size = 24 + body.len();
    let mut v = magic.to_vec();
    v.extend([0xFF, 0xFE, 0, 1]);
    v.extend(words(&[size as u32]));
    v.extend([16, 0, 1, 0]);
    v.extend(b"DATA");
    v.extend(words(&[size as u32 - 16]));
    v.extend(body);
    v.resize(size.next_multiple_of(32), 0);
    (v, size)
}

/// The parts one may want to break.
#[derive(Clone)]
struct Spec {
    set: &'static str,
    names: [&'static str; 2],
    commands: [[u8; 8]; 2],
    volume: u8,
    /// Root, attack, decay, sustain, release, pan.
    instrument: [u8; 6],
    waves: [Vec<u8>; 2],
    notes: Vec<u8>,
    /// The piece's volume.
    piece_volume: u8,
}

impl Default for Spec {
    fn default() -> Self {
        let play = |instrument| [0x81, instrument, 60, 127, 0, 0xC6, 64, 0xFF];
        Self {
            set: "SEQARC_DRIVING",
            names: ["COUNTDOWN_1", "SKID_DIRT"],
            commands: [play(0), play(1)],
            volume: 127,
            instrument: [60, 127, 127, 127, 123, 64],
            waves: [
                wave(2, 0, 1519, 0, &[0, 0, 0, 0, 0xF7, 0x80, 0, 0]),
                wave(1, 1, 759, 1, &[1, 0, 2, 0, 3, 0, 0, 0x80]),
            ],
            notes: vec![0xFE, 1, 0, 0xFF],
            piece_volume: 127,
        }
    }
}

impl Spec {
    fn build(&self) -> Vec<u8> {
        let mut ssar = words(&[0x20 + 24, 2]);
        for i in 0..2 {
            ssar.extend(words(&[8 * i]));
            ssar.extend([0, 0, self.volume, 64, 64, 1, 0, 0]);
        }
        ssar.extend(self.commands.concat());
        ssar.push(0xFF);
        let mut bank = vec![0; 32];
        bank.extend(words(&[2, 0x44 << 8 | 1, 0x4E << 8 | 1]));
        for i in 0..2 {
            bank.extend([i, 0, 0, 0]);
            bank.extend(self.instrument);
        }
        let mut swar = vec![0; 32];
        let second = 0x44 + self.waves[0].len() as u32;
        swar.extend(words(&[2, 0x44, second]));
        swar.extend(self.waves.concat());
        let mut sseq = words(&[0x1C]);
        sseq.extend(&self.notes);
        let files = [
            file(b"SSEQ", &sseq),
            file(b"SSAR", &ssar),
            file(b"SBNK", &bank),
            file(b"SWAR", &swar),
        ];

        // SYMB: the 8 lists, then the effects' list, then the names.
        let mut lists: Vec<u32> = Vec::new();
        let mut names: Vec<u8> = Vec::new();
        let at = |k: usize| 0x28 + 4 * k as u32;
        let name = |n: &str, names: &mut Vec<u8>| {
            let here = at(18) + names.len() as u32;
            names.extend(n.bytes());
            names.push(0);
            here
        };
        // Sequences 0, sets 2, banks 5, wave archives 7, players 9, three empty 11-13, effects 14, spare 17.
        lists.extend([1, name("SEQARC_DesertMusic", &mut names)]);
        lists.extend([1, name(self.set, &mut names), at(14)]);
        lists.extend([1, name("BNK", &mut names)]);
        lists.extend([1, name("WAVARC", &mut names)]);
        lists.extend([1, name("PLAYER", &mut names)]);
        lists.extend([0, 0, 0]);
        lists.extend([2, name(self.names[0], &mut names)]);
        lists.extend([name(self.names[1], &mut names), 0]);
        let mut symb = b"SYMB\0\0\0\0".to_vec();
        symb.extend(words(&[0, 2, 5, 7, 9, 11, 12, 13].map(at)));
        symb.extend(words(&lists));
        symb.extend(names);
        let symb_size = symb.len();
        symb.resize(symb_size.next_multiple_of(4), 0);
        let own = symb.len() as u32;
        symb[4..8].copy_from_slice(&own.to_le_bytes());

        // INFO: lists of one record each, then the records.
        let mut info = b"INFO\0\0\0\0".to_vec();
        let r = 0x28 + 4 * 13;
        info.extend(words(&[0, 2, 4, 6, 8, 10, 11, 12].map(at)));
        for (count, record) in [(1, r), (1, r + 12), (1, r + 16), (1, r + 28), (1, r + 32)] {
            info.extend(words(&[count, record]));
        }
        info.extend(words(&[0, 0, 0]));
        info.extend(words(&[
            0,
            0x4000_0000 | u32::from(self.piece_volume) << 16,
            64,
        ]));
        info.extend(words(&[1]));
        info.extend(words(&[2, 0xFFFF_0000, 0xFFFF_FFFF]));
        info.extend(words(&[3]));
        info.extend(words(&[1, 0]));
        let info_size = info.len();
        info[4..8].copy_from_slice(&(info_size as u32).to_le_bytes());

        let fat_size = 12 + 16 * files.len();
        let starts = [0x40, 0x40 + symb.len(), 0x40 + symb.len() + info_size];
        let data_at = starts[2] + fat_size;
        let first = (data_at + 12).next_multiple_of(32);
        let mut fat = b"FAT ".to_vec();
        fat.extend(words(&[fat_size as u32, files.len() as u32]));
        let mut data = b"FILE\0\0\0\0".to_vec();
        data.extend(words(&[files.len() as u32]));
        data.resize(first - data_at, 0);
        for (bytes, _) in &files {
            fat.extend(words(&[
                (data_at + data.len()) as u32,
                bytes.len() as u32,
                0,
                0,
            ]));
            data.extend(bytes);
        }
        let data_size = data.len();
        data[4..8].copy_from_slice(&(data_size as u32).to_le_bytes());

        let mut out = b"SDAT".to_vec();
        out.extend([0xFF, 0xFE, 0, 1]);
        out.extend(words(&[(data_at + data_size) as u32]));
        out.extend([0x40, 0, 4, 0]);
        for (at, size) in [
            (starts[0], symb_size),
            (starts[1], info_size),
            (starts[2], fat_size),
            (data_at, data_size),
        ] {
            out.extend(words(&[at as u32, size as u32]));
        }
        out.extend([0; 16]);
        for part in [symb, info, fat, data] {
            out.extend(part);
        }
        out
    }
}

#[test]
fn a_made_up_archive_reads() {
    let bytes = Spec::default().build();
    let a = SoundArchive::parse(&bytes).unwrap();
    assert_eq!(a.sequences[0].name, "SEQARC_DesertMusic");
    assert_eq!(a.effect_archives[0].name, "SEQARC_DRIVING");
    assert_eq!(a.banks[0].wave_archives, [0, 0xFFFF, 0xFFFF, 0xFFFF]);
    assert_eq!(a.players, ["PLAYER"]);
    // Only padding is not read, and the end command after the last effect.
    for (at, len) in a.unread() {
        let gap = &bytes[at..at + len];
        assert!(
            gap.strip_prefix(&[0xFF])
                .unwrap_or(gap)
                .iter()
                .all(|b| *b == 0)
        );
    }

    let l = SoundLibrary::parse(&bytes).unwrap();
    assert_eq!((l.effects.len(), l.music.len()), (2, 1));
    assert_eq!(l.music[0].title, "Desert race music");
    let e = l.effect("Driving/Countdown_1").unwrap();
    assert_eq!((e.title.as_str(), e.group), ("Countdown", SoundGroup::Race));
    assert_eq!(e.playback, Playback::AsRecorded);
    assert!(e.playback.is_used() && !e.playback.changes_while_driving());
    let pcm = e.decode(&bytes).unwrap();
    assert_eq!(pcm.samples(), HAND);
    assert_eq!(pcm.loop_start(), None);
    assert_eq!(pcm.rate_hz().round(), 11032.0);

    let e = l.effect("driving/skid_dirt").unwrap();
    assert!(e.playback.changes_while_driving());
    let pcm = e.decode(&bytes).unwrap();
    assert_eq!(pcm.samples(), [1, 2, 3, -0x8000]);
    // One word of two samples.
    assert_eq!(pcm.loop_start(), Some(2));
    assert!((pcm.duration_s() - 4.0 * 759.0 / 16_756_991.0).abs() < 1e-12);

    // Other bytes than the ones the library was read from.
    assert!(e.decode(&bytes[..bytes.len() / 2]).is_err());
}

/// Worked out by hand from the rules of 4.3: the bytes 0xF7, 0x80, 0, 0 from sample 0 and index 0.
const HAND: [i16; 8] = [11, -19, -15, -18, -15, -12, -10, -8];

#[test]
fn samples_worked_out_by_hand() {
    let decode = |w: Vec<u8>| {
        let parsed = Wave::parse(&w, 0).unwrap();
        assert_eq!(parsed.len_bytes(), w.len());
        parsed.decode(&w).unwrap().into_samples()
    };
    assert_eq!(
        decode(wave(2, 0, 1, 0, &[0, 0, 0, 0, 0xF7, 0x80, 0, 0])),
        HAND
    );
    // The limits: +0x7FFF, then two steps of 61436 down to -0x7FFF.
    let loud = decode(wave(2, 0, 1, 0, &[0xFF, 0x7F, 88, 0, 0xF7, 0x0F, 0, 0]));
    assert_eq!(loud[..3], [0x7FFF, -28669, -0x7FFF]);
    // A start of -0x8000 stays while going up by 0, and becomes -0x7FFF going down.
    let low = decode(wave(2, 0, 1, 0, &[0, 0x80, 0, 0, 0x80, 0, 0, 0]));
    assert_eq!(low[..2], [-0x8000, -0x7FFF]);
    assert_eq!(
        decode(wave(0, 0, 1, 0, &[0, 1, 0x7F, 0x80])),
        [0, 0x100, 0x7F00, -0x8000]
    );
    // Only the starting state: no sound.
    assert_eq!(decode(wave(2, 0, 1, 0, &[1, 0, 0, 0])), [0i16; 0]);

    // The peaks of a waveform.
    let w = wave(2, 0, 1, 0, &[0, 0, 0, 0, 0xF7, 0x80, 0, 0]);
    let pcm = Wave::parse(&w, 0).unwrap().decode(&w).unwrap();
    assert_eq!(pcm.peaks(2), [(-19, 11), (-15, -8)]);
    assert_eq!(pcm.peaks(100).len(), 8);
    assert_eq!(pcm.peaks(0), []);
}

#[test]
fn hostile_wave_headers() {
    let data = [0u8; 16];
    let good = wave(2, 1, 759, 1, &data);
    let w = Wave::parse(&good, 0).unwrap();
    assert_eq!(
        (w.format(), w.loop_start()),
        (WaveFormat::ImaAdpcm, Some(0))
    );
    assert_eq!((w.sample_count(), w.stored_rate()), (24, 1000));
    let reason = |w: Vec<u8>| match Wave::parse(&w, 0) {
        Err(SoundError::Wave { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };
    assert!(reason(wave(3, 0, 759, 0, &data)).contains("format"));
    assert!(reason(wave(2, 2, 759, 0, &data)).contains("loop flag"));
    assert!(reason(wave(2, 0, 0, 0, &data)).contains("timer"));
    assert!(reason(wave(2, 0, 759, 0, &[0, 0, 89, 0])).contains("index"));
    assert!(reason(wave(2, 0, 759, 0, &[0, 0, 0, 1])).contains("index"));
    // A loop into the starting state, and one with nothing in it.
    assert!(reason(wave(2, 1, 759, 0, &data)).contains("before the first"));
    assert!(reason(wave(2, 1, 759, 4, &data)).contains("past the end"));
    assert!(reason(wave(0, 1, 759, 4, &data)).contains("past the end"));
    assert!(reason(wave(2, 0, 759, 0, &[])).contains("header"));

    // Lengths far beyond the data.
    for len in [4u32, 0x7FFF_FFFF, u32::MAX] {
        let mut w = good.clone();
        w[8..12].copy_from_slice(&len.to_le_bytes());
        assert!(Wave::parse(&w, 0).is_err(), "{len}");
    }
    for at in [1, good.len(), usize::MAX - 3, usize::MAX] {
        assert!(Wave::parse(&good, at).is_err(), "{at}");
    }
    // More samples than any recording has.
    let long = wave(2, 0, 759, 0, &vec![0; MAX_SAMPLES / 2 + 8]);
    assert!(matches!(
        Wave::parse(&long, 0),
        Err(SoundError::Limit { .. })
    ));
    let longest = wave(2, 0, 759, 0, &vec![0; MAX_SAMPLES / 2 + 4]);
    assert_eq!(
        Wave::parse(&longest, 0).unwrap().sample_count(),
        MAX_SAMPLES
    );
}

/// 4.2: an effect that is not one plain recording is refused, not played wrongly.
#[test]
fn effects_that_need_a_synthesiser() {
    let reason = |change: &dyn Fn(&mut Spec)| {
        let mut s = Spec::default();
        change(&mut s);
        match SoundLibrary::parse(&s.build()) {
            Err(SoundError::NeedsSynthesiser { effect, reason }) => {
                assert_eq!(effect, "driving/countdown_1");
                reason
            }
            other => panic!("{other:?}"),
        }
    };
    assert!(reason(&|s| s.commands[0][0] = 0xC0).contains("commands"));
    assert!(reason(&|s| s.commands[0][5] = 0xC1).contains("commands"));
    // An early end.
    assert!(reason(&|s| s.commands[0][3] = 0xFF).contains("commands"));
    assert!(reason(&|s| s.commands[0][4] = 48).contains("ends before"));
    assert!(reason(&|s| s.commands[0][2] = 61).contains("transposed"));
    assert!(reason(&|s| s.instrument[0] = 59).contains("transposed"));
    assert!(reason(&|s| s.commands[0][3] = 100).contains("volume"));
    assert!(reason(&|s| s.volume = 100).contains("volume"));
    assert!(reason(&|s| s.instrument[3] = 90).contains("volume"));
    assert!(reason(&|s| s.instrument[5] = 0).contains("pan"));

    let mut s = Spec::default();
    s.commands[1][1] = 2;
    assert_eq!(
        SoundLibrary::parse(&s.build()),
        Err(SoundError::Missing {
            what: "instrument",
            number: 2,
            count: 2
        })
    );
}

#[test]
fn unknown_names_are_kept() {
    let names = |set: &'static str, names: [&'static str; 2]| {
        let s = Spec {
            set,
            names,
            ..Spec::default()
        };
        let l = SoundLibrary::parse(&s.build()).unwrap();
        l.effects
            .into_iter()
            .map(|e| (e.id, e.title, e.group))
            .collect::<Vec<_>>()
    };
    let v = names("SEQARC_HORN_07", ["HORN", "WHAT"]);
    assert_eq!(
        v[0],
        (horn_for_skin(15), "Horn 8".into(), SoundGroup::Horns)
    );
    let v = names("OTHER", ["ONE", "TWO"]);
    assert_eq!(
        v[1],
        ("other/two".into(), "other: two".into(), SoundGroup::Other)
    );
    let v = names("SEQARC_HORN_99", ["HORN", "HORN"]);
    assert_eq!(v[0].2, SoundGroup::Other);
    // What the game does with an unknown effect is not known, also in a set that is.
    for set in [
        "OTHER",
        "SEQARC_HORN_01",
        "SEQARC_CAR_RALLY",
        "SEQARC_AMB_DESERT",
        "SEQARC_RALLY",
    ] {
        let s = Spec {
            set,
            ..Spec::default()
        };
        for e in SoundLibrary::parse(&s.build()).unwrap().effects {
            assert_eq!(
                (e.group, e.playback),
                (SoundGroup::Other, Playback::Unknown)
            );
            assert!(!e.playback.is_used() && !e.playback.changes_while_driving());
            assert_eq!(e.playback.label(), "unknown");
        }
    }

    let long: &'static str = Box::leak("X".repeat(65).into_boxed_str());
    for bad in [long, "TWO WORDS", "\u{e9}"] {
        let s = Spec {
            set: bad,
            ..Spec::default()
        };
        let e = SoundArchive::parse(&s.build()).unwrap_err();
        assert!(matches!(e, SoundError::Name { .. }), "{e}");
    }
}

// ---- Music (5) ----

const JUMP: u8 = 0x94;

/// A piece on the made-up instruments, whose second one is a steady tone: a square wave of 16 samples that repeats, 4096 high.
fn piece(notes: &[u8]) -> Spec {
    let square: Vec<u8> = (0..16)
        .flat_map(|i| (if i < 8 { 4096i16 } else { -4096 }).to_le_bytes())
        .collect();
    let mut s = Spec::default();
    s.waves[1] = wave(1, 1, 1000, 0, &square);
    s.notes = notes.to_vec();
    s
}

fn open(s: &Spec) -> Result<Song, SoundError> {
    let bytes = s.build();
    let archive = SoundArchive::parse(&bytes).unwrap();
    Song::open(&bytes, &archive, "seqarc_desertmusic", OUTPUT_EFFECT)
}

/// The loudest sample of each side in each tick of 240 beats per minute.
fn loudest(song: Song, ticks: usize) -> Vec<[i16; 2]> {
    let mut synth = Synth::new(Arc::new(song));
    let mut all = Vec::new();
    for _ in 0..ticks {
        let mut most = [0; 2];
        // A period has 170.5 samples, and with this tempo is a tick.
        for _ in 0..170 + all.len() % 2 {
            let s = synth.next_sample();
            most = [0, 1].map(|i| i16::max(most[i], s[i]));
        }
        all.push(most);
    }
    all
}

/// One track, by hand: a rest of 2 ticks, a note of 4 with the instrument at its own height, then a rest, and again.
#[test]
fn a_made_up_piece_plays() {
    let notes = [
        &[0xFE, 1, 0, 0xE1, 240, 0, 0xC7, 0, 0x81, 1][..],
        // At offset 10: a rest, half volume by the driver's table, to the right.
        &[0x80, 2, 0xC1, 90, 0xC0, 127, 60, 127, 4],
        &[0x80, 60, JUMP, 10, 0, 0],
    ];
    let mut s = piece(&notes.concat());
    // The fastest release.
    s.instrument[4] = 127;
    let song = open(&s).unwrap();
    assert_eq!((song.tempo(), song.counts()), (240, [1, 1, 2]));
    // 62 ticks round and round, from the beginning on.
    let tick = 87_296.0 / 16_756_991.0;
    assert!((song.duration_s() - 62.0 * tick).abs() < 1e-9);
    assert_eq!(song.loop_start_s(), 0.0);
    assert!((song.place_s(song.duration_s() * 3.0 + 0.1) - 0.1).abs() < 1e-9);
    assert_eq!(song.channels(), 14, "all but the two of the output effect");

    let heard = loudest(song, 130);
    // Nothing on the left, and on the right from the tick after the rest on, for as long as the note is. Both begin a period later, when the
    // driver writes the registers.
    assert!(heard.iter().all(|s| s[0] == 0));
    let sounds = |i: &usize| heard[*i][1] > 0;
    let first: Vec<usize> = (0..62).filter(sounds).collect();
    assert_eq!(first, [3, 4, 5, 6, 7]);
    let second: Vec<usize> = (62..124).filter(sounds).collect();
    assert_eq!(second, [65, 66, 67, 68, 69]);
    // Even the fastest release takes two periods, but is 51 dB down after the first.
    assert!(heard[7][1] * 300 < heard[6][1], "{:?}", &heard[..9]);
    // 90 of 127 is -6 dB in the driver's square law: 400 log10 (90 / 127) = -60 tenths, and one more for the game's volume.
    assert_eq!(heard[4][1], (4096 * 126 / 128 / 2) as i16);
}

/// Pitch: an octave up is twice as fast, by the note as well as by a bend.
#[test]
fn a_piece_is_as_high_as_its_notes() {
    let turns = |key: u8, bend: u8| {
        let head = [0xFE, 1, 0, 0xC7, 0, 0x81, 1, 0xC5, 12, 0xC4, bend];
        // At offset 11 a very long note.
        let notes = [&head[..], &[key, 127, 0x81, 0, 0x80, 127, JUMP, 11, 0, 0]].concat();
        let mut synth = Synth::new(Arc::new(open(&piece(&notes)).unwrap()));
        let all: Vec<i16> = (0..MIXER_HZ as usize / 2)
            .map(|_| synth.next_sample()[0])
            .collect();
        all.windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count() as f64 * 2.0
    };
    let recorded = 16_756_991.0 / 1000.0 / 16.0;
    let near = |a: f64, b: f64| assert!((a - b).abs() < b * 0.015, "{a} {b}");
    near(turns(60, 0), recorded);
    near(turns(72, 0), 2.0 * recorded);
    near(turns(48, 0), recorded / 2.0);
    near(turns(60, 64), 2.0f64.powf(0.5) * recorded);
    near(turns(60, 128), recorded / 2.0);
}

/// More notes than channels, tracks that call and are opened, and a file of it.
#[test]
fn a_full_piece_never_stops() {
    let mut notes = vec![0xFE, 3, 0, 0x93, 1, 22, 0, 0, 0xC7, 0, 0x81, 1];
    // At 12.
    notes.extend([0x95, 36, 0, 0, 0x80, 10, JUMP, 12, 0, 0]);
    assert_eq!(notes.len(), 22);
    notes.extend([0xC7, 0, 0x95, 36, 0, 0, 0x81, 0, 0x80, 10, JUMP, 22, 0, 0]);
    assert_eq!(notes.len(), 36);
    for key in 40..56 {
        notes.extend([key, 127, 100]);
    }
    notes.push(0xFD);
    let song = Arc::new(open(&piece(&notes)).unwrap());
    assert_eq!(song.counts(), [2, 16, 2]);
    let mut synth = Synth::new(Arc::clone(&song));
    let mut busy = 0;
    for _ in 0..200_000 {
        synth.next_sample();
        busy = busy.max(synth.registers().iter().filter(|r| r.is_busy).count());
    }
    assert_eq!(busy, 14);
    let whole = (song.duration_s() * MIXER_HZ) as usize + (10.0 * MIXER_HZ) as usize;
    let copy = listening_copy(&song);
    assert_eq!(copy.len(), 2 * whole);
    assert!(copy[..5000].iter().any(|s| s.abs() > 1000));
    assert!(
        copy[copy.len() - 200..].iter().all(|s| s.abs() < 3),
        "it has faded"
    );
}

/// Somebody who comes later hears the same as whoever has listened all along.
#[test]
fn skipping_is_playing_in_silence() {
    let notes = [
        &[0xFE, 1, 0, 0xE1, 200, 0, 0xC7, 0][..],
        &[0x81, 1, 60, 127, 30, 0x81, 0, 70, 90, 20, 0x80, 7],
        &[0x81, 1, 0xC4, 30, 67, 100, 9, 0x80, 11, JUMP, 8, 0, 0],
    ];
    let song = Arc::new(open(&piece(&notes.concat())).unwrap());
    let mut played = Synth::new(Arc::clone(&song));
    for skip in [1u64, 170, 171, 5000, 1, 99_999, 341] {
        let mut skipped = played.clone();
        for _ in 0..skip {
            played.next_sample();
        }
        skipped.skip(skip);
        assert_eq!(skipped.played_s(), played.played_s());
        for i in 0..2000 {
            assert_eq!(skipped.next_sum(), played.next_sum(), "{i} after {skip}");
            assert_eq!(skipped.registers(), played.registers());
        }
    }
}

/// Made to keep us busy: many commands in every tick, and tracks that hardly ever stand together where they have stood before.
#[test]
fn a_piece_without_an_end_is_refused_soon() {
    let mut notes = vec![0xFE, 7, 0, 0xE1, 0xFF, 3];
    let place = |at: usize| [at as u8, (at >> 8) as u8, 0];
    // Two others, which rest for so many ticks each time.
    let others = notes.len() + 2 * 5 + 200 + 2 + 4;
    for i in 0..2 {
        notes.extend([0x93, i + 1]);
        notes.extend(place(others + 7 * usize::from(i)));
    }
    let begin = notes.len();
    notes.extend([0xC1, 100].repeat(100));
    notes.extend([0x80, 1, JUMP]);
    notes.extend(place(begin));
    assert_eq!(notes.len(), others);
    for rest in [8191u16, 8179] {
        let begin = notes.len();
        notes.extend([0x80, (rest >> 7) as u8 | 0x80, rest as u8 & 0x7F, JUMP]);
        notes.extend(place(begin));
    }
    let e = open(&piece(&notes)).unwrap_err().to_string();
    assert!(e.contains("too many commands"), "{e}");
}

/// What the game's music does not have is refused, by name and place, and never played wrongly.
#[test]
fn pieces_that_are_refused() {
    let of = |notes: &[u8]| {
        let e = open(&piece(notes)).unwrap_err();
        e.to_string()
    };
    let after = |command: &[u8]| {
        let mut n = vec![0xFE, 1, 0];
        n.extend(command);
        n.extend([0x80, 1, JUMP, 3, 0, 0]);
        of(&n)
    };
    for (command, said) in [
        (&[0xC8, 1][..], "0xc8 (ties)"),
        (&[0xC9, 60], "portamento"),
        (&[0xCA, 1], "modulation"),
        (&[0xD0, 1], "envelope"),
        (&[0xD4, 2], "counted loop"),
        (&[0xD5, 2], "second volume"),
        (&[0xE3, 0, 0], "sweep"),
        (&[0xA0, 60], "chance"),
        (&[0xB0, 0, 0, 0], "variables"),
        (&[0x85], "not a command"),
        (&[0xFF], "end of a track"),
        (&[0xFE, 1, 0], "in the middle"),
        (&[60, 127, 0], "without a length"),
        (&[60, 128, 1], "too high"),
        (&[0xC0, 200], "too high"),
        (&[0xE1, 0, 0], "tempo"),
        (&[0xE1, 0, 4], "tempo"),
        (&[0x80, 0xFF, 0xFF, 0xFF, 0xFF, 1], "too long"),
        (&[0x81, 2], "instrument 2"),
        (&[0x81, 0x83, 0], "number is too high"),
        (&[0x93, 1, 3, 0, 0], "not on its list"),
        (&[0x93, 0, 3, 0, 0], "not on its list"),
        (&[0xFD], "return without a call"),
        // It calls itself.
        (&[0x95, 3, 0, 0], "three calls"),
    ] {
        let e = after(command);
        assert!(e.contains(said), "{command:02X?}: {e}");
    }
    assert!(of(&[0xFF]).contains("list of tracks"));
    assert!(of(&[0xFE, 1, 0, 60]).contains("cut off"));
    assert!(of(&[0xFE, 1, 0, JUMP, 3, 0, 0]).contains("without a rest"));
    assert!(of(&[0xFE, 1, 0, JUMP, 0xFF, 0xFF, 0xFF]).contains("cut off"));
    // Into the middle of a note.
    assert!(
        of(&[
            0xFE, 1, 0, 60, 61, 62, JUMP, 4, 0, 0, 5, 0x80, 1, JUMP, 3, 0, 0
        ])
        .contains("over each other")
    );
    // The same track once more each time round.
    let twice = [0xFE, 3, 0, 0x93, 1, 14, 0, 0, 0x80, 1, JUMP, 3, 0, 0];
    let twice = [&twice[..], &[0x80, 9, JUMP, 14, 0, 0]].concat();
    assert!(of(&twice).contains("opened twice"));
    // Two tracks that meet only after hours.
    let long = [
        0xFE, 3, 0, 0x93, 1, 15, 0, 0, 0x80, 0xFE, 0x7F, JUMP, 8, 0, 0,
    ];
    let long = [&long[..], &[0x80, 0xFE, 0x7D, JUMP, 15, 0, 0]].concat();
    assert!(of(&long).contains("does not repeat"));

    let good = [0xFE, 1, 0, 0x80, 1, JUMP, 3, 0, 0];
    assert!(open(&piece(&good)).is_ok());
    let change = |f: &dyn Fn(&mut Spec)| {
        let mut s = piece(&good);
        f(&mut s);
        open(&s).unwrap_err().to_string()
    };
    assert!(change(&|s| s.instrument[1] = 100).contains("attack"));
    assert!(change(&|s| s.instrument[3] = 0).contains("sustain"));
    assert!(change(&|s| s.instrument[4] = 255).contains("above 127"));
    assert!(change(&|s| s.piece_volume = 100).contains("volume"));
    let bytes = piece(&good).build();
    let archive = SoundArchive::parse(&bytes).unwrap();
    assert!(Song::open(&bytes, &archive, "OTHER", 0).is_err());
    assert!(Song::open(&bytes[..90], &archive, "SEQARC_DesertMusic", 0).is_err());
}

/// Notes of any bytes, and good ones with some of them changed: an error or a piece, never a panic.
#[test]
fn hostile_notes_never_panic() {
    let mut rng = Rng::new(0xD5);
    let good = [
        &[
            0xFE, 3, 0, 0x93, 1, 27, 0, 0, 0xC7, 0, 0xE1, 200, 0, 0x81, 1,
        ][..],
        &[0x95, 41, 0, 0, 0x80, 24, JUMP, 15, 0, 0, 0, 0],
        &[0xC7, 1, 0xC5, 12, 0xC4, 200, 62, 99, 24, 0x94, 27, 0, 0, 0],
        &[60, 127, 48, 0xC1, 90, 0xC0, 20, 64, 100, 7, 0xFD],
    ]
    .concat();
    assert!(open(&piece(&good)).is_ok());
    let mut played = 0;
    for round in 0..4000 {
        let mut n = good.clone();
        if round % 4 == 0 {
            n.truncate(3 + rng.below(n.len() - 3));
        }
        for _ in 0..=rng.below(4) {
            let at = rng.below(n.len());
            n[at] = rng.next_u64() as u8;
        }
        if let Ok(song) = open(&piece(&n)) {
            let mut synth = Synth::new(Arc::new(song));
            for _ in 0..3000 {
                synth.next_sample();
            }
            played += 1;
        }
    }
    assert!(played > 100, "{played}");
}

/// Everything a viewer would do.
fn use_archive(bytes: &[u8]) -> bool {
    if let Ok(a) = SoundArchive::parse(bytes) {
        let _ = a.unread();
        for w in a.wave_archives.iter().flat_map(|w| &w.waves) {
            w.decode(bytes).unwrap();
        }
    }
    match SoundLibrary::parse(bytes) {
        Ok(l) => {
            for e in &l.effects {
                e.decode(bytes).unwrap();
            }
            for m in &l.music {
                let _ = m.open(bytes);
            }
            true
        }
        Err(_) => false,
    }
}

#[test]
fn hostile_archives_never_panic() {
    let good = Spec::default().build();
    assert!(use_archive(&good));
    for len in 0..good.len() {
        assert!(!use_archive(&good[..len]), "{len}");
    }
    let mut decoded = 0;
    // Every word as a huge number, a small one, and one around the size of the file.
    for at in 0..good.len() - 3 {
        for v in [
            u32::MAX,
            0x7FFF_FFFF,
            0x8000_0000,
            0xFFFF,
            good.len() as u32,
            1,
            0,
        ] {
            let mut b = good.clone();
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            decoded += usize::from(use_archive(&b));
        }
    }
    let mut rng = Rng::new(0x5D);
    for _ in 0..20_000 {
        let mut b = good.clone();
        for _ in 0..=rng.below(4) {
            let at = rng.below(b.len());
            b[at] = rng.next_u64() as u8;
        }
        decoded += usize::from(use_archive(&b));
    }
    // Samples can be anything.
    assert!(decoded > 1000, "{decoded}");
}

/// A count of a list is refused before anything is made for it.
#[test]
fn lists_are_limited() {
    let good = Spec::default().build();
    // The FAT's and the FILE block's count of files.
    let fat = u32::from_le_bytes(good[32..36].try_into().unwrap()) as usize;
    let data = u32::from_le_bytes(good[40..44].try_into().unwrap()) as usize;
    let mut b = good.clone();
    for at in [fat, data] {
        b[at + 8..at + 12].copy_from_slice(&(MAX_LIST as u32 + 1).to_le_bytes());
    }
    assert_eq!(
        SoundArchive::parse(&b),
        Err(SoundError::Limit {
            what: "files",
            found: MAX_LIST as u64 + 1,
            limit: MAX_LIST as u64
        })
    );
    // The list of sequences.
    let mut b = good;
    b[0x40 + 0x28..0x40 + 0x2C].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        SoundArchive::parse(&b),
        Err(SoundError::Limit { .. })
    ));
}
