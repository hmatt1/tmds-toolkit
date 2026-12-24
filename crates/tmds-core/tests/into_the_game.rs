//! Tracks into a copy of a save, with saves and names invented here (no save data): what is packed and what is refused, the free place, every other
//! byte the same, both kinds of files, damaged and full saves, hostile bytes. The game's own packer and save code are asked in
//! `tmds-oracle/tests/into_the_game.rs`. Nothing here prints a byte or a name of a save.

mod common;
#[path = "common/custom.rs"]
mod custom;

use common::Rng;
use custom::{
    CHECKPOINT, FINISH, IMAGE, Image, MULTILAP, Packed, ROAD, START, TABLES, desmume_footer, flip,
    library, marked, name, slot_at,
};
use tmds_core::custom::{
    GameName, MAX_GAME_PIECES, NO_RETRIES, NameProblem, NewTrack, PackProblem, PackedPiece,
    PackedTrack, RetryGoals, SavedDate, TimeGoals, packed_len,
};
use tmds_core::pieces::Environment;
use tmds_core::save::{Container, CopyError, SaveCopy, SaveError, SaveFile, SaveNote};
use tmds_core::tracks::{Difficulty, TimeOfDay};

const KEYS: &str = "0123456789QWERTYUIOPASDFGHJKL'!ZXCVBNM,.? \u{C1}\u{C0}\u{C2}\u{C4}\u{C9}\u{C8}\u{CA}\u{CB}\u{CD}\u{CC}\u{CE}\u{CF}\u{D3}\u{D2}\u{D4}\u{D6}\u{DA}\u{D9}\u{DB}\u{DC}\u{C7}\u{D1}\u{DF}\u{BF}\u{A1}";

fn next(r: &mut Rng) -> u32 {
    (r.next_u64() >> 32) as u32
}

fn game_name(text: &str) -> GameName {
    GameName::new(text).unwrap_or_else(|e| panic!("{e}"))
}

fn piece(id: u8, rotation: u8, cell: [u8; 3]) -> PackedPiece {
    PackedPiece { id, rotation, cell }
}

/// A finished Stadium race of ours.
fn race(text: &str) -> NewTrack {
    NewTrack {
        name: game_name(text),
        author: Some(game_name("NOBODY")),
        environment: Environment::Stadium,
        time_of_day: TimeOfDay::Day,
        is_platform: false,
        laps: 1,
        difficulty: Difficulty::Easy,
        date: SavedDate {
            year: 26,
            month: 12,
            day: 24,
            hour: 9,
            minute: 41,
            hour_again: 0,
        },
        times: TimeGoals::of_author(20 << 12),
        retries: RetryGoals::NONE,
        pieces: vec![
            piece(START, 0, [10, 0, 10]),
            piece(ROAD, 1, [10, 0, 11]),
            piece(FINISH, 3, [10, 0, 12]),
        ],
    }
}

fn random(r: &mut Rng, text: &str) -> NewTrack {
    let mut n = |max: u32| next(r) % max;
    let environment = Environment::ALL[n(3) as usize];
    let is_platform = n(2) == 1;
    let count = 1 + n(126);
    let author: String = {
        let keys: Vec<char> = KEYS.chars().filter(|c| *c != ' ').collect();
        (0..1 + n(10))
            .map(|_| keys[n(keys.len() as u32) as usize])
            .collect()
    };
    NewTrack {
        name: game_name(text),
        author: (n(4) != 0).then(|| game_name(&author)),
        environment,
        time_of_day: TimeOfDay::ALL[n(3) as usize],
        is_platform,
        laps: 1 + n(50) as u8,
        difficulty: Difficulty::ALL[n(5) as usize],
        date: SavedDate {
            year: n(100) as u8,
            month: 1 + n(12) as u8,
            day: 1 + n(28) as u8,
            hour: n(24) as u8,
            minute: n(60) as u8,
            hour_again: 0,
        },
        times: if n(3) == 0 {
            TimeGoals::NONE
        } else {
            TimeGoals::of_author(1 + n(1 << 24) as i32)
        },
        retries: if n(2) == 0 {
            RetryGoals::NONE
        } else {
            RetryGoals::of_author(n(256) as u8)
        },
        pieces: (0..count)
            .map(|_| {
                let cell = [n(20) as u8, n(20) as u8, n(20) as u8];
                piece(1 + n(255) as u8, n(4) as u8, cell)
            })
            .collect(),
    }
}

/// The same track in the words of the tests' own encoder, which shares nothing with the one that is tested.
fn in_test_words(t: &NewTrack) -> Packed {
    let field = |n: Option<&GameName>| {
        let mut out = [0; 12];
        for (to, c) in out.iter_mut().zip(n.map_or("", GameName::text).chars()) {
            *to = u32::from(c) as u8;
        }
        out
    };
    let d = &t.date;
    let mut pieces: Vec<[u8; 5]> = Vec::new();
    let rally = t.environment == Environment::Rally;
    for first in [true, false] {
        for p in &t.pieces {
            if (rally && p.id == 57) == first {
                let [x, y, z] = p.cell;
                pieces.push([p.id, p.rotation, x, y, z]);
            }
        }
    }
    Packed {
        track_name: field(Some(&t.name)),
        author_name: field(t.author.as_ref()),
        laps: t.laps,
        platform: t.is_platform,
        environment: t.environment.index() as u8,
        time_of_day: t.time_of_day.index(),
        difficulty: t.difficulty.index(),
        date: [d.year, d.month, d.day, d.hour, d.minute, d.hour],
        times: [t.times.author, t.times.gold, t.times.silver, t.times.bronze],
        retries: [
            t.retries.author,
            t.retries.gold,
            t.retries.silver,
            t.retries.bronze,
        ],
        pieces,
        count: None,
        unused_bits: false,
    }
}

/// Three tracks with a gap before and between them.
fn three() -> Vec<u8> {
    let mut i = Image::default();
    for (slot, text) in [(1, "ONE"), (2, "TWO"), (59, "LAST")] {
        let track = Packed {
            track_name: name(text),
            ..Packed::roads(slot as u8 * 2)
        };
        i.save(slot, &track.pack());
    }
    i.build()
}

fn copy_of(file: &[u8]) -> SaveCopy {
    SaveCopy::open(file).unwrap_or_else(|e| panic!("{e}"))
}

fn refusal(file: &[u8]) -> CopyError {
    SaveCopy::open(file).expect_err("it should be refused")
}

// ---- Names. ----

#[test]
fn names_are_those_of_the_games_keyboard() {
    for c in KEYS.chars().filter(|c| *c != ' ') {
        assert_eq!(game_name(&c.to_string()).text(), c.to_string());
    }
    assert_eq!(game_name("MY TRACK 1").text().len(), 10);
    let no = |t: &str| GameName::new(t).expect_err("no name");
    assert_eq!(no(""), NameProblem::Empty);
    assert_eq!(no("   "), NameProblem::Empty);
    assert_eq!(no("ELEVEN CHAR"), NameProblem::TooLong(11));
    assert_eq!(no("MY track"), NameProblem::Character(4));
    assert_eq!(no("A-B"), NameProblem::Character(2));
    assert_eq!(no("A\u{0}"), NameProblem::Character(2));
    assert_eq!(no(" A"), NameProblem::OuterSpace);
    assert_eq!(no("A "), NameProblem::OuterSpace);
    // Every character there is: it is a key, or it is refused.
    let taken = (0..=0x10_FFFF)
        .filter_map(char::from_u32)
        .filter(|c| GameName::new(&c.to_string()).is_ok());
    assert_eq!(taken.count(), KEYS.chars().count() - 1);
}

#[test]
fn any_text_gives_a_name_or_none() {
    let made = |t: &str| GameName::suggest(t).map(|n| n.text().to_owned());
    for (text, want) in [
        ("My first track", "MY FIRST T"),
        ("Stra\u{DF}e_\u{FC}ber-Berg", "STRA\u{DF}E \u{DC}BE"),
        ("  a   b  ", "A B"),
        ("123456789 x", "123456789"),
        ("\u{E5}\u{E6}\u{F8}\u{153}", "AAEOOE"),
        ("it\u{2019}s", "IT'S"),
        ("\u{65E5}\u{672C}", ""),
        ("---", ""),
        ("", ""),
    ] {
        assert_eq!(made(text).unwrap_or_default(), want, "{text}");
    }
    let mut r = Rng::new(3);
    for _ in 0..5000 {
        let text: String = (0..next(&mut r) % 20)
            .filter_map(|_| char::from_u32(next(&mut r) % 0x2FF))
            .collect();
        // `suggest` gives nothing that `new` refuses.
        if let Some(n) = GameName::suggest(&text) {
            assert_eq!(GameName::new(n.text()), Ok(n));
        }
    }
    for (text, number, want) in [
        ("SHORT", 2, "SHORT 2"),
        ("TEN LETTER", 2, "TEN LETT 2"),
        ("TEN LETTER", 60, "TEN LET 60"),
        ("ABCDEFG HI", 2, "ABCDEFG 2"),
    ] {
        let n = game_name(text).numbered(number);
        assert_eq!(n.text(), want);
        assert_eq!(GameName::new(n.text()), Ok(n.clone()));
    }
}

#[test]
fn debug_texts_have_no_names() {
    let t = race("ZQXJV");
    let mut c = copy_of(&three());
    let _ = c.add(&t);
    let all = format!("{t:?} {c:?} {:?}", refusal(b"nothing"));
    assert!(!all.contains("ZQXJV") && !all.contains("NOBODY") && !all.contains("ONE"));
}

// ---- Packing. ----

#[test]
fn packed_as_another_encoder_does() {
    let mut r = Rng::new(11);
    let mut sizes = std::collections::BTreeSet::new();
    for _ in 0..4000 {
        let t = random(&mut r, "MADE UP");
        let bytes = t.pack().expect("a good track");
        assert!(bytes == in_test_words(&t).pack(), "other bytes");
        assert_eq!(bytes.len(), packed_len(t.pieces.len() as u8));
        sizes.insert(bytes.len());
        let back = PackedTrack::decode(&bytes).expect("our reader takes it");
        assert!(t.is_stored_as(&back));
        assert!(back.problems().is_empty() && back.notes().is_empty());
    }
    assert_eq!(sizes.len(), MAX_GAME_PIECES);
}

#[test]
fn every_field_is_compared() {
    let t = race("MADE UP");
    let good = PackedTrack::decode(&t.pack().unwrap()).unwrap();
    assert!(t.is_stored_as(&good));
    let mut changed = 0;
    let bytes = t.pack().unwrap();
    // One bit more or less anywhere is another track, or none at all.
    for bit in 0..bytes.len() * 8 {
        let mut b = bytes.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        if let Ok(other) = PackedTrack::decode(&b) {
            assert!(!t.is_stored_as(&other), "bit {bit}");
            changed += 1;
        }
    }
    // Only the seven bits of the number of pieces give another size.
    assert_eq!(changed, bytes.len() * 8 - 7);
}

#[test]
fn what_the_editor_could_not_have_saved_is_refused() {
    let t = race("MADE UP");
    let with = |change: &dyn Fn(&mut NewTrack)| {
        let mut t = t.clone();
        change(&mut t);
        t.pack().expect_err("it should be refused")
    };
    let road = piece(ROAD, 0, [0, 0, 0]);
    assert_eq!(with(&|t| t.pieces.clear()), [PackProblem::NoPieces]);
    assert_eq!(
        with(&|t| t.pieces = vec![road; 127]),
        [PackProblem::TooManyPieces(127)]
    );
    assert_eq!(
        with(&|t| t.pieces = vec![road; 1000]),
        [PackProblem::TooManyPieces(1000)]
    );
    assert_eq!(with(&|t| t.pieces[1].id = 0), [PackProblem::PieceId(1)]);
    assert_eq!(
        with(&|t| t.pieces[2].rotation = 4),
        [PackProblem::PieceRotation(2)]
    );
    for axis in 0..3 {
        assert_eq!(
            with(&|t| t.pieces[0].cell[axis] = 20),
            [PackProblem::PieceCell(0)]
        );
    }
    assert_eq!(with(&|t| t.laps = 0), [PackProblem::Laps(0)]);
    assert_eq!(with(&|t| t.laps = 51), [PackProblem::Laps(51)]);
    assert_eq!(
        with(&|t| t.difficulty = Difficulty::Bonus),
        [PackProblem::Difficulty]
    );
    assert_eq!(with(&|t| t.date.month = 0), [PackProblem::Date]);
    assert_eq!(with(&|t| t.times.author = -5), [PackProblem::Times]);
    assert_eq!(with(&|t| t.times.gold = 1), [PackProblem::Times]);
    // So late that bronze is beyond what the field holds.
    let late = TimeGoals::of_author(i32::MAX - 5);
    assert_eq!(with(&|t| t.times = late), [PackProblem::Times]);
    assert_eq!(with(&|t| t.retries.gold = 3), [PackProblem::Retries]);
    assert_eq!(with(&|t| (t.laps, t.pieces[0].id) = (0, 0)).len(), 2);
}

#[test]
fn goals_as_the_game_makes_them() {
    let of = |n| {
        let g = RetryGoals::of_author(n);
        [g.author, g.gold, g.silver, g.bronze]
    };
    assert_eq!(of(0), [0, 1, 2, 3]);
    assert_eq!(of(250), [250, 251, 252, 253]);
    assert_eq!(of(251), [250, 251, 252, 253]);
    assert_eq!(of(NO_RETRIES), [NO_RETRIES; 4]);
    let t = TimeGoals::of_author(4096);
    let all = [t.author, t.gold, t.silver, t.bronze];
    assert_eq!(all, [4096, 3 * 4096, 6 * 4096, 11 * 4096]);
    assert_eq!(TimeGoals::of_author(0), TimeGoals::NONE);
}

#[test]
fn dates_of_a_clock() {
    let text = |s| SavedDate::at(s).and_then(|d| d.text());
    for (seconds, want) in [
        (946_684_799, None),
        (946_684_800, Some("2000-01-01 00:00")),
        (951_782_400, Some("2000-02-29 00:00")),
        (951_868_800, Some("2000-03-01 00:00")),
        (978_307_199, Some("2000-12-31 23:59")),
        (978_307_200, Some("2001-01-01 00:00")),
        (1_798_110_300, Some("2026-12-24 11:05")),
        (4_102_444_799, Some("2099-12-31 23:59")),
        (4_102_444_800, None),
        (i64::MIN, None),
        (i64::MAX, None),
    ] {
        assert_eq!(text(seconds).as_deref(), want, "{seconds}");
    }
    // Every day of the hundred years is the next one, and is read again.
    let mut before = String::new();
    for day in 0..36_525 {
        let d = SavedDate::at(946_684_800 + day * 86_400 + 40_000).expect("a date");
        let t = d.text().expect("a date");
        assert!(t > before);
        assert_eq!(SavedDate::parse(&t), Some(d));
        before = t;
    }
    for no in [
        "",
        "2026-12-24",
        "2026-12-24 11:5",
        "2026-13-24 11:05",
        "2026-02-29 11:05",
        "1999-12-24 11:05",
        "2100-01-01 00:00",
        "2026-12-24T11:05",
        "2026-12-24 24:00",
        "+026-12-24 11:05",
        "2026-12-24 11:0\u{E4}",
    ] {
        assert_eq!(SavedDate::parse(no), None, "{no}");
    }
}

#[test]
fn a_track_that_was_read_is_packed_again() {
    let lib = library();
    let date = race("X").date;
    let of = |p: &Packed| {
        let t = PackedTrack::decode(&p.pack()).unwrap();
        NewTrack::of_packed(&t, &lib.catalog, game_name("NEW NAME"), None, date)
    };
    let whole = Packed::race();
    let t = of(&whole).unwrap();
    assert!(t.is_driven() && t.pack().is_ok());
    assert_eq!((t.times.author, t.times.bronze), (20 << 12, 30 << 12));
    assert_eq!((t.name.text(), &t.author), ("NEW NAME", &None));
    assert_eq!((t.retries, t.date), (RetryGoals::NONE, date));
    // The game takes a time for somebody who has reached the finish.
    let without = |id: u8| Packed {
        pieces: whole
            .pieces
            .iter()
            .filter(|p| p[0] != id)
            .copied()
            .collect(),
        ..whole.clone()
    };
    for id in [START, FINISH] {
        let t = of(&without(id)).unwrap();
        assert!(!t.is_driven() && t.times == TimeGoals::NONE, "without {id}");
    }
    assert!(of(&without(CHECKPOINT)).unwrap().is_driven());
    let platform = Packed {
        platform: true,
        retries: [2, 3, 4, 5],
        ..whole.clone()
    };
    let t = of(&platform).unwrap();
    assert!(t.is_driven());
    assert_eq!((t.retries.author, t.retries.bronze), (2, 5));
    // The game keeps the times of a track that was a race before, and the other way round.
    assert_eq!((t.times.author, t.times.bronze), (20 << 12, 30 << 12));
    let both = Packed {
        retries: [2, 3, 4, 5],
        ..whole.clone()
    };
    let t = of(&both).unwrap();
    assert_eq!((t.retries.author, t.times.author), (2, 20 << 12));
    // If they are in no order the game could not have made them. Those that do not count are left out, the others are refused.
    let odd = Packed {
        retries: [5, 4, 3, 2],
        ..whole.clone()
    };
    let t = of(&odd).unwrap();
    assert!(t.retries == RetryGoals::NONE && t.is_driven() && t.pack().is_ok());
    let odd = Packed {
        platform: true,
        ..odd
    };
    assert_eq!(of(&odd).unwrap().pack(), Err(vec![PackProblem::Retries]));
    // Laps are a matter of the start.
    let laps = |start, laps| {
        let mut pieces = vec![[start, 0, 10, 0, 10], [CHECKPOINT, 0, 10, 0, 12]];
        if start == START {
            pieces.push([FINISH, 0, 10, 0, 14]);
        }
        let p = Packed {
            laps,
            pieces,
            ..whole.clone()
        };
        of(&p).unwrap().laps
    };
    assert_eq!((laps(START, 9), laps(START, 0)), (1, 1));
    assert_eq!((laps(MULTILAP, 9), laps(MULTILAP, 0)), (9, 0));
    // No environment, no time of day.
    for (environment, time_of_day) in [(3, 1), (0, 3)] {
        let p = Packed {
            environment,
            time_of_day,
            ..whole.clone()
        };
        assert_eq!(of(&p).err(), Some(PackProblem::NoEnvironment));
    }
    // A number that the catalog has not, behind one it has.
    let mut p = whole.clone();
    p.pieces.push([250, 0, 1, 0, 1]);
    let last = p.pieces.len() - 1;
    assert_eq!(of(&p).err(), Some(PackProblem::NotInEditor(last)));
}

// ---- The copy. ----

/// How many bytes differ, and whether all of them are at the list or in these places.
fn differ_only_at(a: &[u8], b: &[u8], places: &[u8]) -> bool {
    let list = TABLES[9]..TABLES[10];
    a.len() == b.len()
        && (0..a.len()).filter(|i| a[*i] != b[*i]).all(|i| {
            list.contains(&i)
                || places.iter().any(|p| {
                    [1, 2]
                        .map(|c| slot_at(usize::from(*p), c))
                        .iter()
                        .any(|at| (*at..*at + 0x1FC).contains(&i))
                })
        })
}

#[test]
fn a_track_goes_into_the_first_free_place() {
    let file = three();
    let mut c = copy_of(&file);
    assert_eq!(c.free_places(), 57);
    assert_eq!(c.finish().as_deref(), Ok(&file[..]), "nothing done");
    let (a, b) = (race("NEW ONE"), random(&mut Rng::new(5), "NEW TWO"));
    assert_eq!(c.add(&a), Ok(0));
    assert_eq!(c.add(&b), Ok(3));
    assert_eq!(c.free_places(), 55);
    assert_eq!(c.place_of("NEW TWO"), Some(3));
    let out = c.finish().unwrap();
    assert!(differ_only_at(&file, &out, &[0, 3]));
    let (before, after) = (
        SaveFile::parse(&file).unwrap(),
        SaveFile::parse(&out).unwrap(),
    );
    assert!(a.is_stored_as(after.track(0).unwrap()));
    assert!(b.is_stored_as(after.track(3).unwrap()));
    for slot in [1, 2, 59] {
        assert!(before.track(slot) == after.track(slot));
    }
    assert_eq!(after.used_slots().count(), 5);
    // The file it began with is what it was, and a second copy is the same one.
    assert!(file == three() && c.finish().unwrap() == out);
}

#[test]
fn a_name_is_there_only_once() {
    let mut c = copy_of(&three());
    assert_eq!(c.add(&race("TWO")), Err(CopyError::NameTaken(2)));
    assert_eq!(c.add(&race("NEW")), Ok(0));
    assert_eq!(c.add(&race("NEW")), Err(CopyError::NameTaken(0)));
    assert_eq!(c.replace(1, &race("LAST")), Err(CopyError::NameTaken(59)));
    // Its own name it may keep, and one that is gone is free.
    assert_eq!(c.replace(1, &race("ONE")), Ok(()));
    assert_eq!(c.remove(59), Ok(()));
    assert_eq!(c.replace(2, &race("LAST")), Ok(()));
}

#[test]
fn taken_out_replaced_and_added_again() {
    let file = three();
    let mut c = copy_of(&file);
    assert_eq!(c.remove(0), Err(CopyError::Free(0)));
    assert_eq!(c.remove(60), Err(CopyError::NoSuchSlot));
    assert_eq!(c.replace(3, &race("X")), Err(CopyError::Free(3)));
    assert_eq!(c.remove(1), Ok(()));
    let out = c.finish().unwrap();
    // Only the list: the track's bytes stay, as when the game deletes one.
    assert!(differ_only_at(&file, &out, &[]));
    assert!(SaveFile::parse(&out).unwrap().slots()[1].is_free());
    let t = race("INSTEAD");
    c.replace(2, &t).unwrap();
    let out = c.finish().unwrap();
    assert!(differ_only_at(&file, &out, &[2]));
    assert!(t.is_stored_as(SaveFile::parse(&out).unwrap().track(2).unwrap()));
    // Added and taken out again: the list is as it was.
    let mut c = copy_of(&file);
    let place = c.add(&race("GONE")).unwrap();
    c.remove(place).unwrap();
    assert!(c.finish().unwrap() == file);
}

/// What a person sees before a track is replaced: as the copy has it by now.
#[test]
fn what_is_at_a_place_can_be_shown() {
    let mut i = Image::default();
    let there = Packed {
        track_name: name("THERE"),
        ..Packed::roads(18)
    };
    i.save(4, &there.pack());
    let mut copy = SaveCopy::open(&i.build()).unwrap();
    let at = |c: &SaveCopy, place| {
        let t = c.track_at(place)?;
        Some((t.name, t.blocks, t.date.text().is_some()))
    };
    assert_eq!(at(&copy, 4), Some(("THERE".to_owned(), 18, true)));
    assert_eq!(
        (at(&copy, 0), at(&copy, 60), at(&copy, 255)),
        (None, None, None)
    );
    let new = race("NEW");
    copy.replace(4, &new).unwrap();
    assert_eq!(
        at(&copy, 4),
        Some(("NEW".to_owned(), new.pieces.len(), true))
    );
    copy.remove(4).unwrap();
    assert_eq!(at(&copy, 4), None);
}

#[test]
fn a_full_save_stays_as_it_is() {
    let mut c = copy_of(&Image::default().build());
    for n in 0..60 {
        assert_eq!(c.add(&race(&format!("TRACK {n}"))), Ok(n));
    }
    assert_eq!(c.add(&race("ONE MORE")), Err(CopyError::Full));
    let out = c.finish().unwrap();
    assert_eq!(SaveFile::parse(&out).unwrap().used_slots().count(), 60);
    assert_eq!(copy_of(&out).add(&race("ONE MORE")), Err(CopyError::Full));
}

#[test]
fn every_kind_of_file_stays_what_it_is() {
    let t = race("NEW");
    let raw = three();
    let added = |file: &[u8]| {
        let mut c = copy_of(file);
        c.add(&t).unwrap();
        c.finish().unwrap()
    };
    let image = added(&raw);
    // DeSmuME's, whole: its footer is not touched, whatever its first number says.
    for written in [IMAGE as u32, 0x1234] {
        let mut footer = desmume_footer(IMAGE as u32, 0);
        footer[82..86].copy_from_slice(&written.to_le_bytes());
        let out = added(&[&raw[..], &footer[..]].concat());
        assert!(out == [&image[..], &footer[..]].concat());
        assert_eq!(
            SaveFile::parse(&out).unwrap().container(),
            Container::Desmume
        );
    }
    // Of a flash cartridge: what follows stays, whatever it is.
    for rest in [vec![0xFF; 0x70000], raw.clone(), vec![7, 8, 9]] {
        assert!(added(&[&raw[..], &rest[..]].concat()) == [&image[..], &rest[..]].concat());
    }
}

#[test]
fn a_short_file_grows_to_the_whole_chip() {
    let t = race("NEW");
    let whole = Image::default().build();
    let mut c = copy_of(&whole);
    c.add(&t).unwrap();
    let want = c.finish().unwrap();
    for len in [0x2000, 0x8000, 0xC39, 0xD00] {
        let mut c = copy_of(&whole[..len]);
        // Nothing to do: nothing grows.
        assert!(c.finish().unwrap() == whole[..len]);
        assert_eq!(c.add(&t), Ok(0));
        assert!(c.finish().unwrap() == want, "raw, {len}");
        let footer = desmume_footer(len as u32, 0);
        let mut c = copy_of(&[&whole[..len], &footer[..]].concat());
        c.add(&t).unwrap();
        let out = c.finish().unwrap();
        assert!(out[..IMAGE] == want[..], "DeSmuME, {len}");
        assert!(out[IMAGE..IMAGE + 82] == footer[..82]);
        let numbers: Vec<u32> = out[IMAGE + 82..IMAGE + 106]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|n| u32::from_le_bytes(*n))
            .collect();
        assert_eq!(numbers, [0x10000, 0x10000, 3, 2, 0x10000, 0]);
        let s = SaveFile::parse(&out).unwrap();
        assert_eq!((s.container(), s.notes()), (Container::Desmume, &[][..]));
    }
    // An end that is DeSmuME's and does not fit: nobody knows how that would go on.
    let odd = [&whole[..0x2000], &desmume_footer(0x8000, 0)[..]].concat();
    assert_eq!(
        SaveFile::parse(&odd).unwrap().notes()[0],
        SaveNote::OddFooter
    );
    assert_eq!(refusal(&odd), CopyError::OddEnd);
}

#[test]
fn a_damaged_save_is_left_alone() {
    let good = three();
    for (i, at) in TABLES[..10].iter().enumerate() {
        let mut b = good.clone();
        flip(&mut b, at + 5);
        assert_eq!(refusal(&b), CopyError::Damaged, "table {i}");
    }
    // The first copy of a track: the game would repair it, and not always in the right place.
    let mut b = good.clone();
    flip(&mut b, slot_at(2, 1) + 12);
    assert_eq!(refusal(&b), CopyError::DamagedSlot(2));
    flip(&mut b, slot_at(2, 2) + 12);
    assert_eq!(refusal(&b), CopyError::DamagedSlot(2));
    // The second alone: the game never looks at it, and it stays.
    let mut b = good.clone();
    flip(&mut b, slot_at(2, 2) + 12);
    let mut c = copy_of(&b);
    c.add(&race("NEW")).unwrap();
    assert!(differ_only_at(&b, &c.finish().unwrap(), &[0]));
    // Cut off in the last track; no save; an empty one.
    let cut = &good[..slot_at(59, 1) + 30];
    assert_eq!(refusal(cut), CopyError::DamagedSlot(59));
    assert_eq!(refusal(b"no save"), CopyError::Save(SaveError::NotASave));
    assert_eq!(refusal(&[0xFF; IMAGE]), CopyError::Save(SaveError::Empty));
}

#[test]
fn nothing_is_told_about_the_save() {
    // Slot 6 is damaged there, so it is refused; the texts name places only.
    let e = refusal(&marked(&Packed::race()));
    assert_eq!(e, CopyError::DamagedSlot(6));
    for (_, word) in custom::HIDDEN {
        assert!(!format!("{e} {e:?}").contains(word));
    }
}

/// Saves with bytes changed anywhere: refused, or the copy is as good as any. No panic, and never our own alarm.
#[test]
fn hostile_saves() {
    let mut r = Rng::new(77);
    let good = three();
    let t = race("NEW");
    let mut made = 0;
    for round in 0..1500 {
        let mut b = good.clone();
        for _ in 0..1 + next(&mut r) % 3 {
            // Often behind the tables, where a save may stay good.
            let from = if round % 3 == 0 { 0 } else { 0xD00 };
            let at = from + next(&mut r) as usize % (IMAGE - from);
            b[at] = next(&mut r) as u8;
        }
        if next(&mut r).is_multiple_of(4) {
            b.truncate(next(&mut r) as usize % IMAGE);
        }
        let Ok(mut c) = SaveCopy::open(&b) else {
            continue;
        };
        c.add(&t).unwrap();
        c.remove(1).unwrap();
        let out = c.finish().unwrap();
        let after = SaveFile::parse(&out).unwrap();
        assert!(!after.is_damaged() && t.is_stored_as(after.track(0).unwrap()));
        made += 1;
    }
    assert!(made > 500, "{made}");
    for len in 0..300 {
        let b: Vec<u8> = (0..len).map(|_| next(&mut r) as u8).collect();
        assert!(SaveCopy::open(&b).is_err());
    }
}
