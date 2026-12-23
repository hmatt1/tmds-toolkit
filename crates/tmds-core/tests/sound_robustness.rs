//! The sound archive on made-up files (no ROM data): samples worked out by hand, and hostile input.

mod common;

use common::Rng;
use tmds_core::sound::{
    MAX_LIST, MAX_SAMPLES, Playback, SoundArchive, SoundError, SoundGroup, SoundLibrary, Wave,
    WaveFormat, horn_for_skin,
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
        sseq.extend([0xFE, 1, 0, 0xFF]);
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
        info.extend(words(&[0, 0x7F << 16, 0]));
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
    assert_eq!(decode(wave(2, 0, 1, 0, &[1, 0, 0, 0])), []);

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
