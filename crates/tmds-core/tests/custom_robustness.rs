//! Packed tracks made in the test (no ROM or save data): every bit of every field, the size rule, names and their ends,
//! bad values named, what a track lacks, and hostile bytes that never panic. Spec: `docs/formats/custom-tracks.md`.

mod common;
#[path = "common/custom.rs"]
mod custom;

use common::Rng;
use custom::{
    CHECKPOINT, FINISH, MULTILAP, Packed, ROAD, START, WIDE, floor, library, name, name_and_tail,
};
use tmds_core::custom::{
    CustomError, CustomTrack, MAX_PACKED_LEN, MIN_PACKED_LEN, Missing, Note, PackedPiece,
    PackedTrack, Problem, TimeGoals, TrackHeader, missing, packed_len,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{
    CustomSource, Difficulty, Medals, PlaceOptions, TimeOfDay, TrackError, TrackKind, TrackLibrary,
};

fn decode(p: &Packed) -> PackedTrack {
    PackedTrack::decode(&p.pack()).expect("decodes")
}

fn load_at(
    lib: &TrackLibrary,
    t: &PackedTrack,
    time: Option<TimeOfDay>,
) -> Result<CustomTrack, CustomError> {
    CustomTrack::load_with(
        lib,
        CustomSource::Slot(12),
        t,
        time,
        PlaceOptions::default(),
        &|_| false,
        &|_| Ok(floor()),
    )
}

fn load(t: &PackedTrack) -> Result<CustomTrack, CustomError> {
    load_at(&library(), t, None)
}

// ---- The size rule (1.3). ----

#[test]
fn every_count_has_its_own_size() {
    assert_eq!((MIN_PACKED_LEN, MAX_PACKED_LEN), (52, 496));
    assert_eq!([0, 11, 126, 127].map(packed_len), [52, 90, 493, 496]);
    for n in 0..=127u8 {
        let unused = packed_len(n) * 8 - 409 - 28 * usize::from(n);
        assert!(unused == 3 || unused == 7, "{n} pieces: {unused}");
        assert!(n == 0 || packed_len(n) > packed_len(n - 1));
    }
}

#[test]
fn only_the_fitting_size_is_accepted() {
    let mut accepted = 0;
    for count in 0..=127u8 {
        let mut bytes = Packed::roads(count).pack();
        assert_eq!(bytes.len(), packed_len(count));
        bytes.resize(600, 0);
        for len in 0..=600 {
            match PackedTrack::decode(&bytes[..len]) {
                Ok(t) => {
                    assert_eq!(len, packed_len(count));
                    assert_eq!(t.pieces.len(), usize::from(count));
                    accepted += 1;
                }
                Err(CustomError::TooShort { len: l }) => assert!(l == len && len < 52),
                Err(CustomError::Size {
                    len: l,
                    pieces,
                    needed,
                }) => {
                    assert_eq!((l, pieces, needed), (len, count, packed_len(count)));
                    assert!(len >= 52 && len != needed);
                }
                Err(e) => panic!("{len} bytes: {e}"),
            }
        }
    }
    assert_eq!(accepted, 128);
}

// ---- Byte accounting (L1): a second reader, which exists only here. ----

/// The header's fields from the table of 1.2: name, first bit, width.
const FIELDS: [(&str, usize, usize); 22] = [
    ("laps", 192, 8),
    ("platform", 200, 1),
    ("author retries", 201, 8),
    ("environment", 209, 2),
    ("time of day", 211, 2),
    ("difficulty", 213, 4),
    ("year", 217, 7),
    ("month", 224, 4),
    ("day", 228, 5),
    ("hour", 233, 5),
    ("minute", 238, 6),
    ("hour again", 244, 6),
    ("author time", 250, 32),
    ("gold time", 282, 32),
    ("silver time", 314, 32),
    ("bronze time", 346, 32),
    ("gold retries", 378, 8),
    ("silver retries", 386, 8),
    ("bronze retries", 394, 8),
    ("count", 402, 7),
    // The first piece's, if there is one.
    ("id", 409, 8),
    ("rotation", 417, 2),
];

fn field(bytes: &[u8], first: usize, width: usize) -> u32 {
    let bit = |n: usize| u32::from(bytes[n >> 3] >> (n & 7) & 1);
    if width == 32 {
        // Four bytes, the highest first.
        return (0..4).fold(0, |v, k| v << 8 | field(bytes, first + 8 * k, 8));
    }
    (0..width).map(|i| bit(first + i) << i).sum()
}

/// What the decoder says about the fields of [`FIELDS`], in their order. Values without a meaning are 3.
fn decoded(t: &PackedTrack) -> Vec<u32> {
    let h = &t.header;
    let d = h.date;
    let mut v = vec![
        u32::from(h.lap_count),
        h.is_platform.into(),
        h.retries.author.into(),
        h.environment.map_or(3, |e| e.index() as u32),
        h.time_of_day.map_or(3, |t| t.index().into()),
        h.difficulty_raw.into(),
    ];
    v.extend([d.year, d.month, d.day, d.hour, d.minute, d.hour_again].map(u32::from));
    v.extend([h.times.author, h.times.gold, h.times.silver, h.times.bronze].map(|t| t as u32));
    v.extend([h.retries.gold, h.retries.silver, h.retries.bronze].map(u32::from));
    v.push(h.piece_count.into());
    if let Some(p) = t.pieces.first() {
        v.extend([p.id, p.rotation].map(u32::from));
    }
    v
}

/// Compares a decoded track with the second reader and returns how many bits both have looked at. Failures name fields
/// and positions, never values of a name.
fn account(bytes: &[u8]) -> usize {
    let t = PackedTrack::decode(bytes).expect("decodes");
    let mut seen = vec![0u8; bytes.len() * 8];
    let mut mark = |first: usize, width: usize| {
        for s in &mut seen[first..first + width] {
            *s += 1;
        }
    };
    let ours = decoded(&t);
    for (&(what, first, width), ours) in FIELDS.iter().zip(&ours) {
        assert!(field(bytes, first, width) == *ours, "{what}");
        if first < 409 {
            mark(first, width);
        }
    }
    for (k, stored) in [&t.header.track_name, &t.header.author_name]
        .into_iter()
        .enumerate()
    {
        let raw: Vec<u32> = (0..12).map(|i| field(bytes, 16 * i + 8 * k, 8)).collect();
        let end = raw[..11].iter().position(|&b| b == 0).unwrap_or(11);
        let text: Vec<char> = stored.text().chars().collect();
        assert!(text.len() == end, "length of name {k}");
        for (i, (&b, &c)) in raw.iter().zip(&text).enumerate() {
            let hidden = b < 0x20 || (0x7F..=0xA0).contains(&b) || b == 0xAD;
            let want = if hidden {
                Some('\u{FFFD}')
            } else {
                char::from_u32(b)
            };
            assert!(want == Some(c), "character {i} of name {k}");
        }
        let leftover = raw[end..].iter().any(|&b| b != 0);
        assert!(
            leftover == stored.has_leftover_bytes(),
            "leftover of name {k}"
        );
        for i in 0..12 {
            mark(16 * i + 8 * k, 8);
        }
    }
    for (i, p) in t.pieces.iter().enumerate() {
        let at = 409 + 28 * i;
        let [x, y, z] = p.cell;
        let parts = [p.id, p.rotation, x, y, z];
        let mut first = at;
        for (v, width) in parts.into_iter().zip([8, 2, 6, 6, 6]) {
            assert!(
                field(bytes, first, width) == u32::from(v),
                "piece {i}, bit {first}"
            );
            mark(first, width);
            first += width;
        }
    }
    let end = 409 + 28 * t.pieces.len();
    let unused = bytes.len() * 8 - end;
    assert!(
        (field(bytes, end, unused) != 0) == t.unused_bits_set,
        "unused bits"
    );
    mark(end, unused);
    assert!(seen.iter().all(|&n| n == 1), "a bit read twice or never");
    seen.len()
}

#[test]
fn every_bit_is_accounted_for() {
    let mut rng = Rng::new(11);
    let mut bits = 0;
    for round in 0..20u32 {
        for count in 0..=127u8 {
            let mut bytes: Vec<u8> = (0..packed_len(count))
                .map(|_| rng.next_u64() as u8)
                .collect();
            // The count's 7 bits: 402..409.
            bytes[50] = bytes[50] & 0b11 | count << 2;
            bytes[51] = bytes[51] & !1 | count >> 6;
            if round.is_multiple_of(2) {
                // Short names.
                bytes[rng.below(24)] = 0;
                bytes[rng.below(24)] = 0;
            }
            bits += account(&bytes);
        }
    }
    let one_round: usize = (0..=127).map(|n| packed_len(n) * 8).sum();
    assert_eq!(bits, 20 * one_round);
}

#[test]
fn each_header_bit_alone_lands_in_its_field() {
    let mut checked = 0;
    for bit in 192..402 {
        let mut bytes = vec![0u8; 52];
        bytes[bit / 8] = 1 << (bit % 8);
        account(&bytes);
        let t = PackedTrack::decode(&bytes).unwrap();
        let set: Vec<usize> = decoded(&t)
            .iter()
            .enumerate()
            .filter(|(_, v)| **v != 0)
            .map(|(i, _)| i)
            .collect();
        let owner = FIELDS
            .iter()
            .position(|&(_, first, width)| (first..first + width).contains(&bit));
        assert_eq!(set, [owner.unwrap()], "bit {bit}");
        checked += 1;
    }
    assert_eq!(checked, 210);
}

#[test]
fn the_encoder_and_the_decoder_agree() {
    let p = Packed::race();
    let t = decode(&p);
    let h = &t.header;
    assert!(h.track_name.text() == "INVENTED 1" && h.author_name.text() == "NOBODY");
    assert_eq!((h.lap_count, h.is_platform, h.piece_count), (1, false, 4));
    assert_eq!(h.environment, Some(Environment::Stadium));
    assert_eq!(h.time_of_day, Some(TimeOfDay::Day));
    assert_eq!(h.difficulty(), Some(Difficulty::Medium));
    assert_eq!(h.date.text().as_deref(), Some("2010-05-17 14:03"));
    assert_eq!(
        t.pieces[3],
        PackedPiece {
            id: FINISH,
            rotation: 3,
            cell: [10, 0, 13],
        }
    );
    assert_eq!((t.problems(), t.notes()), (vec![], vec![]));
    // The header alone, from the same bytes.
    assert!(TrackHeader::decode(&p.pack()).as_ref() == Ok(h));
}

// ---- Names (4). ----

#[test]
fn names_are_cut_and_shown_safely() {
    let read = |field: [u8; 12]| {
        let p = Packed {
            track_name: field,
            author_name: field,
            ..Packed::race()
        };
        let h = decode(&p).header;
        assert!(h.track_name == h.author_name);
        h.track_name
    };
    let n = read(name("ELEVEN CHAR"));
    assert_eq!((n.text().len(), n.has_leftover_bytes()), (11, false));
    // The twelfth byte is never part of a name.
    let n = read(*b"ELEVEN CHARX");
    assert_eq!((n.text().len(), n.has_leftover_bytes()), (11, true));
    let n = read(name_and_tail("AB", "OLDNAME"));
    assert!(n.text() == "AB" && n.has_leftover_bytes());
    let n = read([0; 12]);
    assert_eq!(
        (n.text(), n.shown(), n.has_leftover_bytes()),
        ("", "(no name)", false)
    );
    assert_eq!(read(name("   ")).shown(), "(no name)");
    // Latin-1, and a sign for what cannot be seen.
    let n = read([
        0xC9, 0xDF, 0x01, 0x1F, 0x7F, 0x9F, 0xA0, 0xAD, b' ', 0xBF, 0, 0,
    ]);
    assert_eq!(
        n.text(),
        "Éß\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD} ¿"
    );
    for b in 1..=255u8 {
        let mut f = [0; 12];
        f[0] = b;
        let c = read(f).text().chars().next().unwrap();
        assert!(
            !c.is_control() && !matches!(c, '\u{A0}' | '\u{AD}'),
            "{b:#x}"
        );
    }
}

// ---- Bad values (1.4). ----

#[test]
fn bad_values_are_named() {
    let bad = Packed {
        environment: 3,
        time_of_day: 3,
        pieces: vec![
            [START, 0, 1, 0, 1],
            [0, 0, 1, 0, 2],
            [ROAD, 0, 20, 0, 0],
            [ROAD, 0, 19, 19, 19],
            [0, 0, 1, 63, 2],
        ],
        ..Packed::race()
    };
    let t = decode(&bad);
    assert_eq!(
        t.problems(),
        [
            Problem::Environment,
            Problem::TimeOfDay,
            Problem::PieceId { piece: 1 },
            Problem::PieceCell {
                piece: 2,
                id: ROAD,
                cell: [20, 0, 0]
            },
            Problem::PieceId { piece: 4 },
            Problem::PieceCell {
                piece: 4,
                id: 0,
                cell: [1, 63, 2]
            },
        ]
    );
    // The header is still there, and the error counts the rest.
    assert!(!t.header.track_name.text().is_empty());
    let e = load(&t).unwrap_err().to_string();
    assert!(
        e.starts_with("slot 12: its environment") && e.ends_with("(and 5 more)"),
        "{e}"
    );
    // Every value of the cells, on every axis.
    for axis in 0..3 {
        for v in 0..64u8 {
            let mut piece = [ROAD, 0, 5, 5, 5];
            piece[2 + axis] = v;
            let t = decode(&Packed {
                pieces: vec![piece],
                ..Packed::race()
            });
            assert_eq!(t.problems().is_empty(), v < 20, "axis {axis}, {v}");
            if v >= 20 {
                let e = load(&t).unwrap_err().to_string();
                assert!(e.contains("piece 0 (id 1) is at cell ("), "{e}");
            }
        }
    }
}

#[test]
fn a_missing_time_of_day_can_be_picked() {
    let t = decode(&Packed {
        time_of_day: 3,
        ..Packed::race()
    });
    let refused = load(&t).unwrap_err();
    assert!(matches!(
        &refused,
        CustomError::Refused { problems, .. } if problems == &[Problem::TimeOfDay]
    ));
    let lib = library();
    for time in TimeOfDay::ALL {
        let c = load_at(&lib, &t, Some(time)).unwrap();
        assert_eq!(c.track.table.time_of_day, time);
        assert_eq!(c.header.time_of_day, None);
    }
    // It solves nothing else.
    let t = decode(&Packed {
        time_of_day: 3,
        environment: 3,
        ..Packed::race()
    });
    assert!(load_at(&lib, &t, Some(TimeOfDay::Day)).is_err());
}

#[test]
fn the_catalog_names_the_piece_too() {
    let with = |piece: [u8; 5]| {
        let mut p = Packed::race();
        p.pieces.push(piece);
        load(&decode(&p)).unwrap_err()
    };
    let e = with([200, 0, 3, 0, 3]);
    assert!(matches!(
        &e,
        CustomError::Track(TrackError::Placement { piece: 4, .. })
    ));
    let text = e.to_string();
    assert!(
        text.starts_with("slot 12: piece 4 ")
            && text.contains("piece id 200 is not in the Stadium catalog"),
        "{text}"
    );
    // Two cells wide at the edge.
    let text = with([WIDE, 0, 0, 0, 3]).to_string();
    assert!(
        text.contains("piece 4 ") && text.contains("outside the grid"),
        "{text}"
    );
}

// ---- To a track (2, 3, 5). ----

#[test]
fn a_custom_race_becomes_a_track() {
    let c = load(&decode(&Packed::race())).unwrap();
    let t = &c.track;
    assert_eq!(t.source.as_custom(), Some(CustomSource::Slot(12)));
    assert_eq!(
        (t.source.kind, t.path.as_str()),
        (TrackKind::Race, "slot 12")
    );
    assert_eq!(t.table.author_name, None);
    let cells: Vec<[u8; 3]> = t.placement.pieces.iter().map(|p| p.cell).collect();
    assert_eq!(cells, [[10, 0, 10], [10, 0, 11], [10, 0, 12], [10, 0, 13]]);
    assert_eq!(t.placement.pieces[1].position, [10 << 17, 0x59A, 11 << 17]);
    assert_eq!(t.placement.start, Some(0));
    assert!(t.start.as_ref().is_some_and(|s| s.drop.hit.is_some()));
    // The goals as stored: 20, 22, 25, 30 s are not the game's own + 2, + 5, + 10.
    assert_eq!(
        t.medals,
        Medals::Race {
            author: 20 << 12,
            gold: Some(22 << 12),
            silver: Some(25 << 12),
            bronze: Some(30 << 12),
        }
    );
    assert!(c.is_raceable() && c.notes.is_empty());
    assert_eq!(c.laps, 1);
}

#[test]
fn a_custom_platform_track_keeps_its_retries() {
    let p = Packed {
        platform: true,
        retries: [0, 4, 9, 254],
        times: [0; 4],
        ..Packed::race()
    };
    let c = load(&decode(&p)).unwrap();
    assert_eq!(c.track.source.kind, TrackKind::Platform);
    assert_eq!(
        c.track.medals,
        Medals::Platform {
            gold_retries: Some(4),
            silver_retries: Some(9),
            bronze_retries: Some(254),
        }
    );
    // A goal of 0xFF beside real ones is no goal, not 255 retries.
    let odd = decode(&Packed {
        retries: [0, 0, 0xFF, 7],
        ..p.clone()
    });
    assert_eq!(
        odd.header.medals(),
        Medals::Platform {
            gold_retries: Some(0),
            silver_retries: None,
            bronze_retries: Some(7),
        }
    );
    assert_eq!(odd.notes(), [Note::GoalsOutOfOrder]);
    // The author's best, 0 retries, is a run; 0xFF is none.
    assert_eq!(c.header.retries.author, 0);
    assert!(c.is_raceable());
    let none = decode(&Packed {
        retries: [0xFF; 4],
        ..p
    });
    assert_eq!(none.header.medals(), Medals::None);
    // The race times do not count on a platform track.
    let c = load(&none).unwrap();
    assert_eq!(c.missing, [Missing::AuthorRun]);
}

#[test]
fn goals_are_shown_as_stored() {
    let goals = |times: [i32; 4]| {
        let t = decode(&Packed {
            times,
            ..Packed::race()
        });
        (t.header.medals(), t.notes())
    };
    assert_eq!(goals([0; 4]), (Medals::None, vec![]));
    // Goals without an author's time, a goal of 0, goals out of order: shown, with a note.
    let race = |author, gold, silver, bronze| Medals::Race {
        author,
        gold,
        silver,
        bronze,
    };
    let odd = vec![Note::GoalsOutOfOrder];
    assert_eq!(
        goals([0, 5, 6, 7]),
        (race(0, Some(5), Some(6), Some(7)), odd.clone())
    );
    assert_eq!(
        goals([4, 0, 6, 7]),
        (race(4, None, Some(6), Some(7)), odd.clone())
    );
    assert_eq!(goals([4, 7, 6, 5]).1, odd);
    let (medals, notes) = goals([-4, 5, 6, 7]);
    assert_eq!(notes, [Note::NegativeTime]);
    assert_eq!(medals, race(-4, Some(5), Some(6), Some(7)));
    assert_eq!(TimeGoals::shown(0), None);
    assert_eq!(TimeGoals::shown(65 << 12).unwrap().to_string(), "1:05.00");
}

#[test]
fn what_is_missing() {
    let lib = library();
    let check = |pieces: &[u8], laps: u8, want: &[Missing]| {
        let pieces: Vec<[u8; 5]> = pieces
            .iter()
            .enumerate()
            .map(|(i, &id)| [id, 0, 5, 0, i as u8])
            .collect();
        let t = decode(&Packed {
            pieces,
            laps,
            ..Packed::race()
        });
        assert_eq!(missing(&t, &lib.catalog), want, "{:?}", t.pieces);
        // An unfinished track is still placed.
        let c = load_at(&lib, &t, None).unwrap();
        assert_eq!(c.missing, want);
        assert_eq!(c.track.start.is_some(), c.track.placement.start.is_some());
        let multilap = t
            .pieces
            .iter()
            .find(|p| [START, MULTILAP].contains(&p.id))
            .is_some_and(|p| p.id == MULTILAP);
        assert_eq!(c.laps, if multilap { laps } else { 1 });
        // The laps are only called ignored where there is a start that ignores them.
        let ignored = c.notes.contains(&Note::LapsIgnored(laps));
        let plain_start = c.track.start.is_some() && !multilap;
        assert_eq!(ignored, plain_start && laps != 1, "{:?}", t.pieces);
    };
    check(&[], 1, &[Missing::Blocks]);
    check(&[ROAD], 1, &[Missing::Start, Missing::Finish]);
    check(&[START], 1, &[Missing::Finish]);
    check(&[FINISH], 1, &[Missing::Start]);
    check(&[FINISH], 5, &[Missing::Start]);
    check(&[], 5, &[Missing::Blocks]);
    check(&[START, FINISH], 5, &[]);
    // No checkpoint is fine with an ordinary start, and so is more than one finish.
    check(&[START, FINISH], 1, &[]);
    check(&[START, FINISH, FINISH], 1, &[]);
    check(&[START, START, FINISH], 1, &[Missing::SingleStart(2)]);
    check(&[MULTILAP, CHECKPOINT], 3, &[]);
    check(&[MULTILAP, CHECKPOINT], 1, &[]);
    check(&[MULTILAP, CHECKPOINT], 0, &[Missing::Laps]);
    check(&[MULTILAP], 3, &[Missing::Checkpoint]);
    check(
        &[MULTILAP, CHECKPOINT, FINISH],
        3,
        &[Missing::SeparateFinish],
    );
    check(
        &[MULTILAP, FINISH],
        3,
        &[Missing::SeparateFinish, Missing::Checkpoint],
    );
    // The first start decides; a multilap block is a finish, too.
    check(&[START, MULTILAP], 3, &[Missing::SingleStart(2)]);
    check(
        &[MULTILAP, START, FINISH],
        3,
        &[
            Missing::SingleStart(2),
            Missing::SeparateFinish,
            Missing::Checkpoint,
        ],
    );
    // Without an environment nobody knows what the ids mean.
    let t = decode(&Packed {
        environment: 3,
        times: [0; 4],
        ..Packed::race()
    });
    assert_eq!(missing(&t, &lib.catalog), [Missing::AuthorRun]);
}

#[test]
fn oddities_are_noted_and_do_not_refuse() {
    let mut p = Packed {
        laps: 5,
        difficulty: 5,
        date: [10, 2, 30, 14, 3, 14],
        unused_bits: true,
        ..Packed::race()
    };
    p.pieces.push([ROAD, 0, 10, 0, 11]);
    let c = load(&decode(&p)).unwrap();
    assert_eq!(
        c.notes,
        [
            Note::UnknownDifficulty(5),
            Note::DateNotSet,
            Note::UnusedBits,
            Note::LapsIgnored(5),
            Note::SharedCells(1),
        ]
    );
    assert_eq!((c.laps, c.track.table.lap_count), (1, 5));
    assert!(c.is_raceable());
    // Dates: the last days of the months, the hours and minutes.
    let set = |date: [u8; 6]| {
        let t = decode(&Packed {
            date,
            ..Packed::race()
        });
        assert_eq!(t.header.date.text().is_some(), t.header.date.is_set());
        t.header.date.is_set()
    };
    let days: Vec<u8> = (0..16)
        .map(|m| (0..32).filter(|&d| set([11, m, d, 0, 0, 0])).count() as u8)
        .collect();
    assert_eq!(
        days,
        [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31, 0, 0, 0]
    );
    assert!(set([12, 2, 29, 23, 59, 0]) && set([99, 12, 31, 0, 0, 63]));
    assert!(!set([100, 1, 1, 0, 0, 0]));
    assert!(!set([10, 1, 1, 24, 0, 24]) && !set([10, 1, 1, 0, 60, 0]));
}

#[test]
fn hand_changed_tracks_are_checked_again() {
    let good = decode(&Packed::race());
    // More pieces than the format has room for.
    let mut t = good.clone();
    t.pieces = vec![t.pieces[1]; 5000];
    assert!(matches!(
        load(&t),
        Err(CustomError::Track(TrackError::Limit { limit: 127, .. }))
    ));
    // A rotation of more than 2 bits.
    let mut t = good.clone();
    t.pieces[2].rotation = 4;
    assert!(matches!(
        load(&t),
        Err(CustomError::Track(TrackError::Placement { piece: 2, .. }))
    ));
    let mut t = good;
    t.pieces[2].cell[1] = 200;
    assert!(matches!(load(&t), Err(CustomError::Refused { .. })));
}

#[test]
fn hostile_tracks_never_panic() {
    let lib = library();
    let mut rng = Rng::new(5);
    let ids = [ROAD, WIDE, START, FINISH, MULTILAP, CHECKPOINT];
    let (mut placed, mut refused) = (0, 0);
    for round in 0..3000u32 {
        // Mostly good values, so that many get past the checks.
        let mut p = Packed::race();
        p.pieces = (0..rng.below(128))
            .map(|_| {
                let cell = |r: &mut Rng| r.below(20) as u8;
                let id = ids[rng.below(6)];
                [
                    id,
                    rng.below(4) as u8,
                    cell(&mut rng).max(1),
                    cell(&mut rng),
                    cell(&mut rng),
                ]
            })
            .collect();
        p.environment = rng.below(3) as u8;
        p.laps = rng.next_u64() as u8;
        let mut bytes = p.pack();
        for _ in 0..rng.below(4) {
            let at = rng.below(bytes.len());
            bytes[at] = rng.next_u64() as u8;
        }
        if round.is_multiple_of(5) {
            bytes.truncate(rng.below(bytes.len() + 1));
        }
        let Ok(t) = PackedTrack::decode(&bytes) else {
            refused += 1;
            continue;
        };
        let _ = (t.notes(), missing(&t, &lib.catalog), t.header.date.text());
        match load_at(&lib, &t, None) {
            Ok(c) => {
                assert!(t.problems().is_empty());
                assert_eq!(c.track.placement.pieces.len(), t.pieces.len());
                placed += 1;
            }
            Err(e) => {
                assert!(!e.to_string().is_empty());
                refused += 1;
            }
        }
    }
    assert!(
        placed > 500 && refused > 500,
        "{placed} placed, {refused} refused"
    );
}
