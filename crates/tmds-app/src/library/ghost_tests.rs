//! What is taken for a ghost, and above all what is not: it has no mark of its own.

use tmds_core::ghosts::GhostError;
use tmds_core::rom::Rom;
use tmds_session::made_up::{Drive, file};

use super::super::index::GHOST;
use super::super::rules::recognise;
use super::*;
use crate::model_view::synth;
use crate::test_saves::{Image, Packed, desmume_footer};

fn is_ghost(bytes: &[u8]) -> bool {
    matches!(look(bytes), Look::Ghost(_))
}

/// Always the same ones.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }
}

fn header(version: u32, time: u32, size: u32, laps: u32, checkpoints: u32) -> Vec<u8> {
    let words = [version, time, size, laps, checkpoints];
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn with_word(file: &[u8], at: usize, word: u32) -> Vec<u8> {
    let mut file = file.to_vec();
    file[4 * at..4 * at + 4].copy_from_slice(&word.to_le_bytes());
    file
}

#[test]
fn a_ghost_is_told_whatever_follows_it() {
    for drive in [Drive::Straight, Drive::Circle, Drive::Backwards] {
        let good = file(drive, 300);
        let Look::Ghost(facts) = look(&good) else {
            panic!("not told");
        };
        assert_eq!((facts.laps, facts.checkpoints), (2, 2));
        assert_eq!(facts.time, 300 * TICK as u32);
        // 300 ticks, as the game shows them.
        assert_eq!(facts.time_text(), "0:04.98");
        let platform = |retries| Facts {
            retries: Some(retries),
            ..facts.clone()
        };
        assert_eq!(platform(1).time_text(), "1 retry, 0:04.98");
        // Anything else but our own block.
        for behind in [&[0; 5000][..], &[0xFF; 5000], &Dice(1).bytes(5000)] {
            let long = [&good, behind].concat();
            assert_eq!(look(&long), Look::Ghost(facts.clone()));
        }
        // Our mark, and nothing that was written behind it: it is watched, but nobody says on which track it was driven.
        let broken = [&good[..], b"\xFFTMDSg\r\n and more"].concat();
        let Look::Ghost(told) = look(&broken) else {
            panic!("not told");
        };
        assert_eq!(
            (told.time, told.track, told.more.len()),
            (facts.time, None, 1)
        );
        // The same with a whole block of a newer version.
        let mut newer = [
            &good[..],
            b"\xFFTMDSg\r\n\x02\0\0\0",
            &200u32.to_le_bytes(),
            &[1; 164],
        ]
        .concat();
        newer.extend(sha1_smol::Sha1::from(&newer).digest().bytes());
        let Look::Ghost(told) = look(&newer) else {
            panic!("not told");
        };
        assert_eq!((told.track, told.retries), (None, None));
        assert_eq!(told.more.keys().collect::<Vec<_>>(), ["newer"]);
        let kept = recognise("", &good);
        assert_eq!((kept.kind, kept.ghost), (GHOST, Some(facts.clone())));
        // One that has given up.
        let Look::Ghost(facts) = look(&with_word(&good, 1, 0)) else {
            panic!("not told");
        };
        assert_eq!(facts.time_text(), "not finished");
    }
}

/// It ends anywhere: never half a drive that is called a ghost. A byte that is wrong in the middle is another matter. The format has no
/// check value, and about half of such files are ghosts as good as any, with a car that is a little beside its way.
#[test]
fn half_a_ghost_is_none() {
    let good = file(Drive::Circle, 300);
    let mut told = [0; 3];
    for len in 0..good.len() {
        match look(&good[..len]) {
            Look::Ghost(_) => {
                // Behind the finish nothing is missing.
                let short = Ghost::decode(&good[..len]).expect("a ghost");
                assert!(short.records().len() > 300, "cut at {len}");
                told[0] += 1;
            }
            Look::Damaged => told[1] += 1,
            Look::No => told[2] += 1,
        }
    }
    assert!(told.iter().all(|n| *n > 100), "{told:?}");
}

#[test]
fn everything_in_the_header_has_to_fit() {
    let good = file(Drive::Circle, 300);
    let size = u32::from_le_bytes(good[8..12].try_into().expect("four"));
    for (at, word) in [
        (0, 3),
        (0, 5),
        (0, 0),
        // Later than the game's clock can show.
        (1, HUD_MAX_TIME as u32 + 1),
        (1, u32::MAX),
        (2, 0),
        (2, size / 40),
        (3, 0),
        (3, 256),
        (3, u32::MAX),
        (4, 256),
        (4, u32::MAX),
        // A checkpoint.
        (5, u32::MAX),
        (8, HUD_MAX_TIME as u32 + 1),
    ] {
        assert!(!is_ghost(&with_word(&good, at, word)), "{at}: {word:#x}");
    }
}

/// Zeros are valid records in which nothing happens, so a header and zeros pass the game's own check.
#[test]
fn a_header_alone_makes_no_ghost() {
    let mut dice = Dice(3);
    for n in [0u32, 1, 59, 60, 1000, 100_000] {
        for (laps, checkpoints) in [(0, 0), (1, 1), (3, 12)] {
            let start = header(4, 0, n, laps, checkpoints);
            let table = vec![0; (laps * checkpoints * 4) as usize];
            let zeros = [&start[..], &table, &vec![0; n as usize]].concat();
            assert_eq!(look(&zeros), Look::No, "{n} zeros");
            // It decodes: this is what the other checks are there for.
            assert!(n == 0 || Ghost::decode(&zeros).is_ok_and(|g| g.records().len() == n as usize));
            for _ in 0..20 {
                let noise = dice.bytes(n.min(5000) as usize);
                assert_eq!(look(&[&start[..], &table, &noise].concat()), Look::No);
            }
        }
    }
    // Counts that would need more memory than there is.
    for size in [0, u32::MAX] {
        assert_eq!(look(&header(4, 0, size, u32::MAX, u32::MAX)), Look::No);
        assert_eq!(look(&header(4, 0, size, 0, u32::MAX)), Look::No);
    }
}

/// The game counts laps in a byte. And a car that is put on the track and never moves is no drive.
#[test]
fn a_table_that_fits_is_not_enough() {
    let good = file(Drive::Circle, 300);
    let stream = Ghost::decode(&good).expect("a ghost").stream_offset();
    let size = (good.len() - stream) as u32;
    for (laps, is) in [(255, true), (256, false)] {
        let start = header(4, 300 * TICK as u32, size, laps, 1);
        let table = vec![0; laps as usize * 4];
        let made = [&start[..], &table, &good[stream..]].concat();
        assert_eq!(is_ghost(&made), is, "{laps} laps");
    }
    let still = |n: usize| {
        let start = header(4, 0, n as u32 + 200, 1, 1);
        [&start[..], &[0; 4], &good[stream..stream + n], &[0; 200]].concat()
    };
    let one = (1..200).find(|n| {
        let ghost = Ghost::decode(&still(*n)).expect("a header");
        *ghost.end() == StreamEnd::Declared && ghost.records()[0].flags() & flags::MOVED != 0
    });
    let still = still(one.expect("the first record"));
    let ghost = Ghost::decode(&still).expect("a header");
    // More than enough of them: only that nothing happens in them is against it.
    assert!(ghost.records().len() > 2 * MIN_RECORDS && !ghost.end().is_damaged());
    assert_eq!(look(&still), Look::No);
}

/// Somebody gives up right after the start: too little to be told by, but for our own block behind it.
#[test]
fn a_short_drive_is_told_by_our_block() {
    let short = file(Drive::Straight, 0);
    assert_eq!(look(&short), Look::No, "50 records");
    let with_block = |len: u32| {
        let mut all = short.clone();
        all.extend(MARK);
        // A version that nobody knows yet, and what it may bring.
        all.extend([9, 0, 1, 0]);
        all.extend(len.to_le_bytes());
        all.extend(b"later");
        let check = sha1_smol::Sha1::from(&all).digest().bytes();
        all.extend(check);
        all
    };
    let good = with_block(41);
    assert_eq!(good.len(), short.len() + 41);
    let Look::Ghost(facts) = look(&good) else {
        panic!("not told");
    };
    assert_eq!(facts.time_text(), "not finished");
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(look(&bad), Look::No, "byte {at}");
        assert_eq!(look(&good[..at]), Look::No, "cut at {at}");
    }
    assert_eq!(look(&with_block(40)), Look::No, "another length");
    assert_eq!(look(&[&good[..], b"x"].concat()), Look::No);
    // A long one is watched whatever its block is like.
    let long = file(Drive::Straight, 300);
    assert!(is_ghost(&[&long[..], &good[short.len()..]].concat()));
}

/// None of the other files that the toolkit takes, and no others.
#[test]
fn nothing_else_is_taken_for_one() {
    let save = {
        let mut i = Image::default();
        (0..60).for_each(|slot| i.save(slot, &Packed::race().pack()));
        i.build()
    };
    let text = "My diary. 4 of us went to the lake. "
        .repeat(500)
        .into_bytes();
    let mut all = vec![
        ("nothing", Vec::new()),
        ("a save", save.clone()),
        ("an empty save", Image::default().build()),
        ("DeSmuME's", [save, desmume_footer(0x10000, 0)].concat()),
        ("a model", synth::Spec::new(3).with_tex0().build()),
        ("a script", synth::foreign_script("a")),
        ("a text", text.clone()),
        ("four and a text", [&[4, 0, 0, 0], &text[..]].concat()),
        ("zeros", vec![0; 100_000]),
        ("ones", vec![0xFF; 100_000]),
        (
            "numbers",
            (0..50_000u32).flat_map(u32::to_le_bytes).collect(),
        ),
        (
            "numbers from 4",
            (4..50_000u32).flat_map(u32::to_le_bytes).collect(),
        ),
        (
            "small numbers",
            (0..50_000u32)
                .flat_map(|n| (4 - n % 5).to_le_bytes())
                .collect(),
        ),
        (
            "fours",
            vec![4u32; 50_000]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect(),
        ),
    ];
    all.push((
        "our own program",
        std::fs::read(std::env::current_exe().expect("a path")).expect("reads"),
    ));
    for (what, bytes) in &all {
        assert_eq!(look(bytes), Look::No, "{what}");
        // Nor any part of it.
        for start in (0..bytes.len().min(300_000)).step_by(4) {
            assert_eq!(look(&bytes[start..]), Look::No, "{what} from {start}");
        }
    }
    // And a ghost is none of the others.
    let ghost = file(Drive::Straight, 300);
    assert!(tmds_core::save::SaveFile::parse(&ghost).is_err());
    assert!(tmds_core::nsbmd::Nsbmd::parse(&ghost).is_err());
    assert!(tmds_core::lua::Chunk::parse(&ghost).is_err());
    let mut dice = Dice(11);
    for _ in 0..20_000 {
        let n = dice.next() as usize % 600;
        assert_eq!(look(&dice.bytes(n)), Look::No);
        // With a header that is as good as it gets.
        let few = |d: &mut Dice| d.next() as u32 % 4;
        let (laps, checkpoints) = (few(&mut dice), few(&mut dice));
        let start = header(4, few(&mut dice) * 100_000, n as u32, laps, checkpoints);
        let noise = dice.bytes(n + 100);
        assert_eq!(look(&[start, noise].concat()), Look::No);
    }
}

#[test]
fn a_race_is_known_by_its_start() {
    let race = |name: &str, x: i32, laps| {
        let facts = Facts {
            time: 1,
            laps,
            checkpoints: 2,
            start: [x, 0, 0],
            track: None,
            going: None,
            retries: None,
            kind: None,
            own: None,
            more: serde_json::Map::new(),
        };
        (TrackSource::parse(name).expect("a race"), facts)
    };
    let all = [
        race("sta/practice/0", 0, 1),
        race("des/easy/1", 4096, 1),
        race("ral/hard/2", 0, 3),
        race("sta/extreme/3", 9000, 1),
        race("sta/extreme/4", 9000, 1),
    ];
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let counts = std::rc::Rc::clone(&asked);
    // The fingerprint of a race is its number here.
    let print = |t: &TrackSource| Print([t.number + 1; 20]);
    let prints = move |t: &TrackSource| {
        counts.set(counts.get() + 1);
        if t.kind != TrackKind::Race {
            let n = t.progress_index().expect("one of 15");
            let first = if t.kind == TrackKind::Platform {
                100
            } else {
                150
            };
            return Some(Print([first + n; 20]));
        }
        (t.number != 1).then(|| Print([t.number + 1; 20]))
    };
    let races = Races::new(all.to_vec(), Box::new(prints));
    let ghost = |x, laps| race("sta/practice/0", x, laps).1;
    for (ghost, fits) in [
        (ghost(22, 1), "Stadium A1"),
        (ghost(4096 - 200, 1), "Desert B2"),
        (ghost(2048, 1), ""),
        (ghost(0, 3), "Rally D3"),
        (ghost(0, 2), ""),
        (ghost(9000, 1), "Stadium E4 or Stadium E5"),
        (ghost(i32::MIN, 1), ""),
    ] {
        assert_eq!(names(&races.places(&ghost)), fits);
    }
    assert_eq!(asked.get(), 0, "only when it is needed");
    // One with our mark whose block is broken fits none: it may have been driven on that track with other blocks on it.
    let mut broken = ghost(22, 1);
    broken.more.insert("broken".into(), true.into());
    assert!(races.places(&broken).is_empty());
    let mut newer = ghost(22, 1);
    newer.more.insert("newer".into(), true.into());
    assert!(races.places(&newer).is_empty());
    // With a fingerprint there is no doubt, and no other track is taken for it.
    let driven = |x, laps, by: Print| Facts {
        track: Some(by),
        ..ghost(x, laps)
    };
    for _ in 0..3 {
        let on = |i: usize| all[i].0;
        assert_eq!(races.places(&driven(9000, 1, print(&on(4)))), [on(4)]);
        assert_eq!(races.places(&driven(9000, 1, print(&on(3)))), [on(3)]);
        assert!(races.places(&driven(9000, 1, print(&on(2)))).is_empty());
        // One that cannot be placed is nobody's.
        assert!(races.places(&driven(4096, 1, print(&on(1)))).is_empty());
    }
    // The game has no ghosts on its platform tracks: only the fingerprint tells.
    let fifth = TrackSource::parse("pla/easy/1").expect("a track");
    assert_eq!(races.places(&driven(2048, 1, Print([104; 20]))), [fifth]);
    let puzzle = TrackSource::parse("puz/easy/1").expect("a puzzle");
    assert_eq!(races.places(&driven(2048, 1, Print([154; 20]))), [puzzle]);
    assert!(races.places(&ghost(2048, 1)).is_empty());
    assert_eq!(asked.get(), 3 + 15 + 15, "each once");
}

#[test]
fn a_fingerprint_is_forty_digits() {
    let print = Print([0xA7; 20]);
    let text = serde_json::to_string(&print).expect("writes");
    assert_eq!(text, format!("\"{}\"", "a7".repeat(20)));
    assert_eq!(serde_json::from_str::<Print>(&text).ok(), Some(print));
    for bad in ["\"\"", "7", "\"a7\"", &text.to_uppercase()] {
        assert!(serde_json::from_str::<Print>(bad).is_err(), "{bad}");
    }
    assert!(race("sta/extreme/4").is_some());
    assert!(race("pla/easy/1").is_some());
    assert!(race("puz/easy/1").is_some());
    for no_race in [
        "puz/easy/1-Layout",
        "tracks/prebuild0",
        "slot 3",
        "../sta/easy/0",
        "",
    ] {
        assert!(race(no_race).is_none(), "{no_race}");
    }
}

/// All of the game's own ones are told, and each fits its own race; nothing else in the game is taken for one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_ghosts_and_nothing_else_of_it() {
    let path = std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let races = Races::read(&vfs, Box::new(|_| None));
    assert_eq!(races.all.len(), 90);
    let mut medals = std::collections::HashSet::new();
    let (mut two, mut damaged) = (0, Vec::new());
    for g in MedalGhost::all() {
        let path = g.path().expect("a path");
        let file = vfs.read_path(&path).expect("reads");
        medals.insert(vfs.find(&path).expect("it is there"));
        match look(&file) {
            Look::Ghost(facts) => {
                let fits = races.places(&facts);
                assert!(fits.contains(&g.source), "{path}: {fits:?}");
                two += usize::from(fits.len() > 1);
                assert!(fits.len() <= 2 && facts.time > 0, "{path}");
            }
            Look::Damaged => damaged.push(path),
            Look::No => panic!("{path} is not told"),
        }
    }
    assert_eq!(two, 6, "Stadium E4 and E5 begin alike");
    assert_eq!(damaged, ["ghosts/ral/extreme/0/silver.bin"]);

    let mut others = 0;
    for node in vfs.files().filter(|n| !medals.contains(n)) {
        let Ok(file) = vfs.read(node) else { continue };
        others += 1;
        assert_eq!(look(&file), Look::No, "{}", vfs.index().path(node));
    }
    assert!(others > 3000, "{others}");
    // Nor anything in between: only where one of them begins.
    let found = (0..bytes.len() - 20).step_by(4).filter(|at| {
        let rest = &bytes[*at..bytes.len().min(at + MAX_LEN)];
        rest.starts_with(&[4, 0, 0, 0]) && look(rest) != Look::No
    });
    let found = found.count();
    assert!(found <= 270, "{found}");
    assert!(matches!(Ghost::decode(&bytes), Err(GhostError::Version(_))));
}

/// What a newer version has written of a ghost stays, whatever this one does with the list.
#[test]
fn facts_of_a_newer_version_stay() {
    let text = r#"{"time":4096,"laps":1,"checkpoints":2,"start":[1,2,3],"retries":4,"stars":[5,{"a":null}]}"#;
    let facts: Facts = serde_json::from_str(text).expect("reads");
    assert_eq!((facts.retries, facts.more.len()), (Some(4), 1));
    assert_eq!(serde_json::to_string(&facts).expect("writes"), text);
}
