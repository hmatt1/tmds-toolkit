//! L2 for M8: tmds-core's `custom`, and its `place` on custom tracks, against the game's own packer, unpacker, race loader and track
//! check, host-built from the decompilation (`tmds_oracle::tracks`, `tmds_oracle::saves`).
//!
//! The packed tracks are written by the game (`trackLoaderPack`), from the ROM's 123 tables and from made-up pieces; both sides read
//! them. The game's side gets the ROM's files through tmds-core's `Rom` and `Vfs` and reads them on its own. What is compared, and what
//! is not run, is listed in `docs/oracle.md`, "M8". Save chips: `saves_core_vs_game.rs`.
//!
//! **Privacy:** the names are invented, and no assertion prints a name or a byte of a track: it says which field differs.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and where it needs the ROM without `TMDS_ROM`.

mod common;
#[path = "common/packed.rs"]
mod packed;
#[path = "common/placement.rs"]
mod placement;

use std::collections::{BTreeMap, BTreeSet};

use packed::{
    Rng, built, built_in, differences, library, open_tracks, random_info, random_pieces, setup, vfs,
};
use placement::{Compared, same_placement};
use tmds_core::custom::{CustomError, CustomTrack, Missing, PackedTrack, TrackHeader, missing};
use tmds_core::pieces::{Environment, Role};
use tmds_core::tracks::{
    CustomSource, Medals, PlaceOptions, TrackError, TrackKind, custom_medal_times,
};
use tmds_oracle::OracleError;
use tmds_oracle::ghosts::{GameTrack, GhostGame};
use tmds_oracle::saves::{game_author_run, game_parse_info};
use tmds_oracle::tracks::{
    GameTrackInfo, GameTrigger, TrackGame, game_custom_medal, game_unpack_info,
};

// ---- headers ----

/// Both of the game's readers against tmds-core's on these bytes. The fields that differ.
fn header_differences(for_game: &[u8], for_core: &[u8]) -> Vec<&'static str> {
    let core = TrackHeader::decode(for_core).expect("enough bytes");
    let race = game_unpack_info(for_game).unwrap();
    let menu = game_parse_info(for_game).unwrap();
    let mut out = differences(&core, &race, true);
    out.extend(differences(&core, &menu, false));
    // The game's two differ only in the last byte of the names.
    let mut cleared = race;
    (cleared.track_name[11], cleared.author_name[11]) = (0, 0);
    if cleared != menu {
        out.push("the game's two readers");
    }
    out
}

/// `trackLoaderUnpackInfo` and `parseInfo` on random bytes, and on every bit alone.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn headers_of_any_bytes_are_read_the_same() {
    built();
    let mut r = Rng(0xC057_0001);
    let (mut no_environment, mut no_time, mut ended) = (0, 0, 0);
    for i in 0..40_000 {
        let mut b = r.bytes(52);
        // Names that end somewhere, in half of them.
        if i % 2 == 0 {
            b[2 * r.below(12)] = 0;
            b[2 * r.below(12) + 1] = 0;
            ended += 1;
        }
        assert_eq!(header_differences(&b, &b), [""; 0], "bytes {i}");
        let core = TrackHeader::decode(&b).unwrap();
        no_environment += usize::from(core.environment.is_none());
        no_time += usize::from(core.time_of_day.is_none());
    }
    for bit in 0..52 * 8 {
        for base in [0, 0xFF] {
            let mut b = [base; 52];
            b[bit / 8] ^= 1 << (bit % 8);
            assert_eq!(header_differences(&b, &b), [""; 0], "bit {bit}");
        }
    }
    assert_eq!((ended, no_environment, no_time), (20_000, 10_006, 10_004));

    // The comparison notices every bit, but for one more or less among bytes behind a name's end, of which only the presence is told,
    // and the first piece's in the last byte.
    let mut unnoticed = 0;
    let mut b = r.bytes(52);
    b[..24].fill(b'A');
    for bit in 0..52 * 8 {
        let mut other = b.clone();
        other[bit / 8] ^= 1 << (bit % 8);
        if header_differences(&b, &other).is_empty() {
            assert!((176..192).contains(&bit) || bit >= 409, "bit {bit}");
            unnoticed += 1;
        }
    }
    assert_eq!(unnoticed, 16 + 7);
}

/// A header's 52 bytes for goals and a type: input for both sides, everything else 0.
fn header_with(platform: bool, times: [i32; 4], retries: [u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 52];
    let mut put = |at: usize, value: u8| {
        for i in 0..8 {
            b[(at + i) / 8] |= (value >> i & 1) << ((at + i) % 8);
        }
    };
    put(200, platform.into());
    put(201, retries[0]);
    for (k, t) in times.iter().enumerate() {
        for (i, byte) in t.to_be_bytes().into_iter().enumerate() {
            put(250 + 32 * k + 8 * i, byte);
        }
    }
    for (k, v) in retries[1..].iter().enumerate() {
        put(378 + 8 * k, *v);
    }
    b
}

/// The author's run: the goals `setAuthorTime` and `setAuthorRetries` make of it, and `isValidated` against `has_author_run`.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn author_runs_and_their_goals() {
    built();
    let mut r = Rng(0xC057_0002);
    let mut validated = [0; 2];
    let mut times = vec![0, 1, -1, 0x1000, i32::MAX, i32::MIN];
    times.extend((0..250).map(|_| (r.next() >> 30) as i32));
    for (i, time) in times.iter().enumerate() {
        for platform in [false, true] {
            // With 256 times every number of retries comes up.
            let retries = i as u8;
            let (info, valid) = game_author_run(platform, *time, retries).unwrap();
            assert_eq!(info.times[0], *time);
            assert_eq!(info.times[1..], custom_medal_times(*time), "{time}");
            // custom-tracks.md §3, written out here: tmds-core shows the stored goals and has no such function.
            let author = if retries == 255 {
                255
            } else {
                i32::from(retries).min(250)
            };
            let want = [1, 2, 3].map(|k| if retries == 255 { 255 } else { author + k });
            assert_eq!(
                (info.author_retries, info.retries),
                (author, want),
                "{retries}"
            );

            let own = [info.author_retries, want[0], want[1], want[2]].map(|v| v as u8);
            let b = header_with(platform, info.times, own);
            let core = TrackHeader::decode(&b).unwrap();
            let there = game_parse_info(&b).unwrap();
            assert_eq!((there.times, there.retries), (info.times, info.retries));
            assert_eq!(core.has_author_run(), valid, "{platform} {time} {retries}");
            validated[usize::from(platform)] += usize::from(valid);
        }
    }
    assert_eq!(times.len(), 256);
    assert_eq!(validated, [255, 255]);
}

/// Author, gold, silver, bronze, None for no such goal; and whether a run reaches one.
type Goals = (Vec<Option<i32>>, fn(i32, i32) -> bool);

/// The goals tmds-core gives are those the game grades a run by: `getRaceMedal` and `getPlatformMedal` of a custom track, at each goal
/// and one step to either side; on platform tracks also at 255 and 256 retries, around the "none" that is stored as 255.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn stored_goals_are_the_ones_that_count() {
    built();
    let mut r = Rng(0xC057_0003);
    let (mut graded, mut medals) = ([0; 2], BTreeMap::new());
    let mut none = 0;
    for i in 0..3000 {
        // In order, in any order, and with goals that say "none".
        let mut times: [i32; 4] = std::array::from_fn(|_| (r.next() >> 44) as i32);
        let mut retries: [u8; 4] = std::array::from_fn(|_| (r.next() >> 50) as u8);
        if i % 3 != 0 {
            times.sort_unstable();
            retries.sort_unstable();
        }
        if i % 5 == 0 {
            times[r.below(4)] = 0;
            retries[r.below(4)] = 255;
        }
        for platform in [false, true] {
            let b = header_with(platform, times, retries);
            let core = TrackHeader::decode(&b).unwrap().medals();
            // Strictly less for a time, less or equal for retries (§3), the best first.
            let (goals, reach): Goals = match core {
                Medals::Race {
                    author,
                    gold,
                    silver,
                    bronze,
                } => {
                    let raw = |t: Option<u32>| t.map(|t| t as i32);
                    let author = (author != 0).then_some(author);
                    (vec![author, raw(gold), raw(silver), raw(bronze)], |v, g| {
                        v < g
                    })
                }
                Medals::Platform {
                    gold_retries,
                    silver_retries,
                    bronze_retries,
                } => (
                    vec![None, gold_retries, silver_retries, bronze_retries],
                    |v, g| v <= g,
                ),
                other => panic!("{other:?}"),
            };
            let mut values: Vec<i32> = (goals.iter().flatten())
                .flat_map(|goal| [goal - 1, *goal, goal + 1])
                .collect();
            if platform {
                values.retain(|v| *v >= 0);
                values.extend([255, 256]);
            }
            for value in values {
                let game = game_custom_medal(&b, platform, value).unwrap();
                let first = goals.iter().enumerate().position(|(k, g)| match g {
                    Some(g) => reach(value, *g),
                    // **Not tmds-core's matter:** a stored "none" still counts for the game. No time is below 0, but up to 255
                    // retries are not above 255. (The author has no medal on a platform track.)
                    None => platform && k > 0 && value <= 255,
                });
                let want = first.map_or(0, |k| 4 - k as i32);
                assert_eq!(game, want, "{core:?}: {value}");
                *medals.entry((platform, game)).or_insert(0) += 1;
                graded[usize::from(platform)] += 1;
            }
            none += goals[1..].iter().filter(|g| g.is_none()).count();
        }
    }
    assert_eq!((graded, none), ([34_200, 31_506], 937), "{medals:?}");
}

/// The ids with a role that the environment's catalog has: the game's tests for roles also know others.
fn of_role(environment: Environment, role: Role) -> Vec<u8> {
    let e = library().catalog.env(environment);
    let ids = e.roles.get(role).iter();
    ids.copied()
        .filter(|id| e.pieces.contains_key(id))
        .collect()
}

// ---- pieces and placement ----

/// What a comparison of a whole packed track met.
#[derive(Debug, Default, PartialEq, Eq)]
struct Tracks {
    placed: usize,
    /// A piece covers a cell outside the grid: tmds-core refuses the track, and the glue stops the game, which would write next to its grid.
    outside: usize,
    /// Without a start: the game's race loads them, but its start cannot be made.
    no_start: usize,
}

/// A packed track the game wrote, through both: `trackLoaderUnpack` against `PackedTrack::decode`, then `raceTrackLoad` as a saved track
/// against `CustomTrack::load`: placement, triggers, start and laps.
fn compare(
    g: &mut TrackGame<'_>,
    what: &str,
    bytes: &[u8],
    tracks: &mut Tracks,
    n: &mut Compared,
) -> PackedTrack {
    let core = PackedTrack::decode(bytes).unwrap_or_else(|e| panic!("{what}: {e}"));
    let h = &core.header;
    let environment = h.environment.expect("a real one");
    let time_of_day = i32::from(h.time_of_day.expect("a real one").index());
    let race = setup(
        environment.index() as i32,
        time_of_day,
        if h.is_platform { 8 } else { 1 },
    );
    g.begin(race).unwrap_or_else(|e| panic!("{what}: {e}"));

    // The unpacker alone.
    let (info, rows) = g.unpack(bytes).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(differences(h, &info, true), [""; 0], "{what}");
    assert_eq!(rows.len(), core.pieces.len(), "{what}: pieces");
    let y_offset = library().code.y_offset[environment.index()];
    for (i, (a, b)) in rows.iter().zip(&core.pieces).enumerate() {
        let [x, y, z] = b.cell.map(i32::from);
        // Cells of 32 x 8 x 32 units (custom-tracks.md §2.2); `place` works it out by itself below.
        let position = [x * 0x20000, y * 0x8000 + 0x59A + y_offset, z * 0x20000];
        assert_eq!(
            (a.id, a.rotation, a.position),
            (i32::from(b.id), i32::from(b.rotation), position),
            "{what}: piece {i}"
        );
    }

    let placed = CustomTrack::load(
        library(),
        vfs(),
        CustomSource::Slot(0),
        &core,
        None,
        PlaceOptions::default(),
    );
    match (placed, g.load_custom(bytes)) {
        (Ok(c), Ok(())) => {
            let s = g.state().unwrap();
            let laps = i32::from(h.lap_count);
            assert_eq!((s.lap_count, s.multilap), (laps, laps != 1), "{what}: laps");
            let t = &h.times;
            assert_eq!(
                (s.info_author_time, s.info_medals),
                (t.author, [t.gold, t.silver, t.bronze]),
                "{what}: the race's goals"
            );
            let p = &c.track.placement;
            if p.start.is_none() {
                assert_eq!((s.start_piece, s.starts), (-1, 0), "{what}: start");
                assert!(c.track.start.is_none());
                let pieces = g.pieces().unwrap();
                assert_eq!(pieces.len(), p.pieces.len());
                for (a, b) in pieces.iter().zip(&p.pieces) {
                    assert_eq!(
                        (a.id, a.position, a.matrix, a.dup_index),
                        (b.id.into(), b.position, b.matrix.m, b.dup.index.into()),
                        "{what}"
                    );
                }
                assert!(g.grid().unwrap() == p.grid.cells, "{what}: grid");
                tracks.no_start += 1;
                return core;
            }
            g.restart().unwrap_or_else(|e| panic!("{what}: {e}"));
            same_placement(what, g, p, n);
            let start = c.track.start.as_ref().expect("a start");
            let there = g.start().unwrap();
            assert_eq!(there.matrix, start.matrix.m, "{what}: start matrix");
            assert_eq!(there.respawn_position, start.point.point, "{what}: start");
            tracks.placed += 1;
        }
        (
            Err(CustomError::Track(TrackError::Placement { reason, .. })),
            Err(OracleError::TracksFault(why)),
        ) if reason.contains("outside the grid") && why.contains("outside the 20 x 20 x 20") => {
            tracks.outside += 1;
        }
        (core, game) => panic!(
            "{what}: tmds-core {:?}, the game {game:?}",
            core.map(|c| c.track.placement.pieces.len())
        ),
    }
    core
}

/// The header as the packer writes it: the hour again in the second's place.
fn as_packed(mut info: GameTrackInfo) -> GameTrackInfo {
    info.date[5] = info.date[3];
    info
}

/// All 123 tables, packed by the game as the editor saves them, and once more in the loader's order: then the custom track is placed
/// exactly as the built-in one.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn packed_tables_are_read_and_placed_the_same() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0xC057_0004);
    let (mut saved, mut plain) = (Tracks::default(), Tracks::default());
    let (mut n, mut m, mut same) = (
        Compared::default(),
        Compared::default(),
        Compared::default(),
    );
    let (mut pieces, mut moved, mut no_laps) = (0, 0, 0);
    for t in built_in() {
        let name = t.source.name();
        let environment = t.table.environment;
        let editor = setup(environment.index() as i32, 1, 6);
        let mut info = random_info(&mut r, environment);
        info.is_platform = i32::from(t.source.kind == TrackKind::Platform);

        g.begin(editor).unwrap();
        let (bytes, packed) = g.pack_script(&name, &info, true).unwrap();
        let core = compare(&mut g, &name, &bytes, &mut saved, &mut n);
        // The header is what the game was given, and the table's own part of it.
        let wrong = differences(&core.header, &as_packed(packed), true);
        assert_eq!(wrong, [""; 0], "{name}");
        let table = &t.table;
        assert_eq!(core.header.environment, Some(environment));
        assert_eq!(core.header.time_of_day, Some(table.time_of_day), "{name}");
        // One table has no row for the laps; then the header keeps its own.
        let laps = if table.has_lap_count_row {
            i32::from(table.lap_count)
        } else {
            no_laps += 1;
            info.lap_count
        };
        assert_eq!(i32::from(core.header.lap_count), laps, "{name}");
        // Through the editor's grid Rally's pieces 57 come first (custom-tracks.md §7).
        let rows: Vec<[u8; 5]> = (table.pieces.iter())
            .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
            .collect();
        let first = |p: &&[u8; 5]| environment == Environment::Rally && p[0] == 57;
        let mut order: Vec<[u8; 5]> = rows.iter().filter(first).copied().collect();
        order.extend(rows.iter().filter(|p| !first(p)));
        let got = |t: &PackedTrack| -> Vec<[u8; 5]> {
            (t.pieces.iter())
                .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
                .collect()
        };
        assert_eq!(got(&core), order, "{name}");
        moved += usize::from(order != rows);
        pieces += rows.len();
        assert!(!core.unused_bits_set, "{name}");

        g.begin(editor).unwrap();
        let (bytes, _) = g.pack_script(&name, &info, false).unwrap();
        let core = compare(&mut g, &name, &bytes, &mut plain, &mut m);
        assert_eq!(got(&core), rows, "{name}: the loader's order");
        // The game's custom track against tmds-core's built-in one.
        same_placement(&name, &g, &t.placement, &mut same);
    }
    assert_eq!((pieces, moved, no_laps), (6478, 6, 1));
    let whole = Tracks {
        placed: 123,
        ..Tracks::default()
    };
    assert_eq!((&saved, &plain), (&whole, &whole));
    assert_eq!(m, same);
    assert_eq!((n.pieces, n.checkpoints, n.finish_lines), (6478, 502, 126));
    assert_eq!((n.dup_nonzero, m.dup_nonzero), (1430, 1430));
}

/// Made-up tracks the game packs: every number of pieces, any id, rotation and cell, any header.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn made_up_tracks_are_read_and_placed_the_same() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0xC057_0005);
    let mut tracks = Tracks::default();
    let mut n = Compared::default();
    let mut ids = [[false; 256]; 3];
    for i in 0..900 {
        // Every number of pieces three times, then mostly few, which are more often wholly inside the grid.
        let count = if i < 384 { i % 128 } else { 1 + i % 9 };
        let environment = Environment::ALL[i % 3];
        let mut pieces = random_pieces(&mut r, environment, count);
        if i % 2 == 0 {
            // Away from the borders.
            for p in &mut pieces {
                p[2..].iter_mut().for_each(|c| *c = 4 + *c / 2);
                p[3] /= 2;
            }
            if let Some(p) = pieces.first_mut() {
                p[0] = of_role(environment, Role::Start)[0];
            }
        }
        for p in &pieces {
            ids[i % 3][usize::from(p[0])] = true;
        }
        let info = random_info(&mut r, environment);
        g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
        let (bytes, packed) = g.pack_pieces(&pieces, &info, false).unwrap();
        let core = compare(&mut g, &format!("track {i}"), &bytes, &mut tracks, &mut n);
        let wrong = differences(&core.header, &as_packed(packed), true);
        assert_eq!(wrong, [""; 0], "track {i}");
        let got = core.pieces.iter().map(|p| {
            let [x, y, z] = p.cell;
            [p.id, p.rotation, x, y, z]
        });
        assert!(got.eq(pieces.iter().copied()), "track {i}: other pieces");
        assert_eq!(usize::from(core.header.piece_count), count);
    }
    let known: usize = Environment::ALL
        .iter()
        .map(|e| library().catalog.env(*e).pieces.len())
        .sum();
    let used: usize = ids.iter().flatten().filter(|u| **u).count();
    assert_eq!((used, known), (402, 402), "every id of every catalog");
    assert_eq!(
        tracks,
        Tracks {
            placed: 453,
            outside: 308,
            no_start: 139,
        }
    );
    assert_eq!(
        n,
        Compared {
            tracks: 453,
            pieces: 12_889,
            raised: 8205,
            low_models: 11_770,
            pillar_parts: 1064,
            dup_nonzero: 174,
            phantom_reads: 1_750_373,
            checkpoints: 722,
            finish_lines: 289,
        }
    );
}

/// Every bit of every field alone, written by the game's packer: the field's place, and nothing else.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_bit_of_the_header_has_its_place() {
    built();
    let mut g = open_tracks();
    g.begin(setup(0, 1, 6)).unwrap();
    let mut cases: Vec<GameTrackInfo> = Vec::new();
    let mut add = |bits: usize, set: &dyn Fn(&mut GameTrackInfo, i32)| {
        for bit in 0..bits {
            let mut info = GameTrackInfo::default();
            set(&mut info, (1u32 << bit) as i32);
            cases.push(info);
        }
    };
    for k in 0..12 {
        add(8, &|i, v| i.track_name[k] = v as u8);
        add(8, &|i, v| i.author_name[k] = v as u8);
    }
    add(8, &|i, v| i.lap_count = v);
    add(1, &|i, v| i.is_platform = v);
    add(8, &|i, v| i.author_retries = v);
    add(2, &|i, v| i.environment = v);
    add(2, &|i, v| i.time_of_day = v);
    add(4, &|i, v| i.difficulty = v);
    for (k, bits) in [7, 4, 5, 5, 6, 6].into_iter().enumerate() {
        add(bits, &|i, v| i.date[k] = v);
    }
    for k in 0..4 {
        add(32, &|i, v| i.times[k] = v);
    }
    for k in 0..3 {
        add(8, &|i, v| i.retries[k] = v);
    }
    assert_eq!(cases.len(), 402, "every bit before the number of pieces");
    let mut set = [false; 402];
    for (i, info) in cases.iter().enumerate() {
        let (bytes, _) = g.pack_pieces(&[], info, false).unwrap();
        assert_eq!(bytes.len(), 52);
        let core = PackedTrack::decode(&bytes).unwrap();
        let wrong = differences(&core.header, &as_packed(*info), true);
        assert_eq!(wrong, [""; 0], "case {i}");
        let ones = (0..416).filter(|b| bytes[b / 8] >> (b % 8) & 1 == 1);
        ones.for_each(|b| set[b] = true);
    }
    // The second's six bits hold the hour, of which the sixth is always 0.
    let never: Vec<usize> = (0..402).filter(|b| !set[*b]).collect();
    assert_eq!(never, [249]);
}

/// `trackLoaderUnpack` where `place` has nothing to say: cells 20 to 63, for which tmds-core names the piece.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn cells_outside_the_grid_are_unpacked_the_same() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0xC057_0006);
    let mut outside = 0;
    for i in 0..300 {
        let environment = Environment::ALL[i % 3];
        g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
        let mut pieces = random_pieces(&mut r, environment, 1 + i % 20);
        let info = random_info(&mut r, environment);
        let (mut bytes, _) = g.pack_pieces(&pieces, &info, false).unwrap();
        // The packer is given cells of the grid; the higher ones are put into its bytes here.
        for (k, p) in pieces.iter_mut().enumerate() {
            for (axis, c) in p[2..].iter_mut().enumerate() {
                *c = r.below(64) as u8;
                let at = 409 + 28 * k + 10 + 6 * axis;
                for bit in 0..6 {
                    let (byte, mask) = ((at + bit) / 8, 1 << ((at + bit) % 8));
                    bytes[byte] &= !mask;
                    bytes[byte] |= if *c >> bit & 1 == 1 { mask } else { 0 };
                }
            }
        }
        let core = PackedTrack::decode(&bytes).unwrap();
        let (_, rows) = g.unpack(&bytes).unwrap();
        let y_offset = library().code.y_offset[environment.index()];
        for ((a, b), p) in rows.iter().zip(&core.pieces).zip(&pieces) {
            assert_eq!([b.id, b.rotation, b.cell[0], b.cell[1], b.cell[2]], *p);
            let [x, y, z] = b.cell.map(i32::from);
            let position = [x * 0x20000, y * 0x8000 + 0x59A + y_offset, z * 0x20000];
            assert_eq!((a.id, a.position), (i32::from(b.id), position));
            outside += usize::from(b.cell.iter().any(|c| *c > 19));
        }
        let far = pieces.iter().filter(|p| p[2..].iter().any(|c| *c > 19));
        assert_eq!(core.problems().len(), far.count());
    }
    assert_eq!(outside, 3054);
}

/// The comparison notices every bit of a piece: tmds-core gets another track than the game.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn wrong_pieces_are_noticed() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0xC057_0008);
    let environment = Environment::Desert;
    g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
    let pieces = random_pieces(&mut r, environment, 9);
    let info = random_info(&mut r, environment);
    let (bytes, _) = g.pack_pieces(&pieces, &info, false).unwrap();
    let (_, game) = g.unpack(&bytes).unwrap();
    let y_offset = library().code.y_offset[environment.index()];
    let same = |bytes: &[u8]| {
        let core = PackedTrack::decode(bytes).unwrap();
        game.iter().zip(&core.pieces).all(|(a, b)| {
            let [x, y, z] = b.cell.map(i32::from);
            let position = [x * 0x20000, y * 0x8000 + 0x59A + y_offset, z * 0x20000];
            (a.id, a.rotation, a.position) == (b.id.into(), b.rotation.into(), position)
        })
    };
    assert!(same(&bytes));
    let end = 409 + 28 * pieces.len();
    for bit in 409..8 * bytes.len() {
        let mut other = bytes.clone();
        other[bit / 8] ^= 1 << (bit % 8);
        // The unused bits belong to no piece; tmds-core has a note for them.
        assert_eq!(same(&other), bit >= end, "bit {bit}");
        let unused = PackedTrack::decode(&other).unwrap().unused_bits_set;
        assert_eq!(unused, bit >= end);
    }
}

/// Tracks the game cannot take never reach it: it would read past the data or a table, or follow a null pointer.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn what_the_game_cannot_take_is_refused() {
    built();
    fn refused<T>(r: Result<T, OracleError>, what: &str) {
        match r {
            Err(OracleError::TracksRejected(why)) => assert!(why.contains(what), "{what}: {why}"),
            Err(e) => panic!("{what}: {e}"),
            Ok(_) => panic!("{what}: not refused"),
        }
    }
    refused(game_unpack_info(&[0; 51]), "fewer bytes");
    refused(game_custom_medal(&[0; 51], false, 0), "fewer bytes");
    refused(game_custom_medal(&[0; 52], true, -1), "-1 retries");
    let mut g = open_tracks();
    let info = GameTrackInfo::default();
    refused(g.unpack(&[0; 52]), "called at stage Idle");
    refused(g.check_track(), "called at stage Idle");
    g.begin(setup(0, 1, 1)).unwrap();
    refused(g.pack_pieces(&[[255, 0, 9, 0, 9]], &info, false), "id 255");
    refused(
        g.pack_pieces(&[[1, 4, 9, 0, 9]], &info, false),
        "rotation 4",
    );
    refused(g.pack_pieces(&[[1, 0, 20, 0, 9]], &info, false), "cell [20");
    refused(
        g.pack_pieces(&[[1, 0, 9, 0, 9]; 127], &info, true),
        "127 pieces",
    );
    refused(g.load_race(), "no script");
    let (good, _) = g.pack_pieces(&[[1, 0, 9, 0, 9]], &info, false).unwrap();
    assert!(g.unpack(&good).is_ok());
    // Another size; a piece more or fewer in the count; another or no environment; no time of day.
    refused(g.unpack(&good[..54]), "which need 55");
    refused(g.unpack(&[&good[..], &[0]].concat()), "which need 55");
    let with = |bit: usize| {
        let mut b = good.clone();
        b[bit / 8] ^= 1 << (bit % 8);
        b
    };
    refused(g.unpack(&with(402)), "55 bytes for 0 pieces");
    refused(g.unpack(&with(403)), "55 bytes for 3 pieces");
    refused(g.unpack(&with(209)), "of environment 1, the run of 0");
    let mut both = with(209);
    both[210 / 8] ^= 1 << (210 % 8);
    refused(g.unpack(&both), "environment 3");
    let mut both = with(211);
    both[212 / 8] ^= 1 << (212 % 8);
    refused(g.unpack(&both), "time of day 3");
    // Id 1 without its bit is 0; the cell's fifth bit makes 9 a 25, which only the unpacker takes.
    refused(g.unpack(&with(409)), "piece id 0 is not in the catalog");
    assert!(g.unpack(&with(409 + 10 + 4)).is_ok());
    refused(g.load_custom(&with(409 + 10 + 4)), "in cell 25");
    refused(g.load_custom_editor(&good), "not the editor's mode");
    g.begin(setup(0, 1, 6)).unwrap();
    refused(g.load_custom(&good), "not the setup of a custom track");
    let (full, _) = g
        .pack_pieces(&[[1, 0, 9, 0, 9]; 127], &info, false)
        .unwrap();
    refused(g.load_custom_editor(&full), "more pieces than");
}

// ---- the game's check ----

/// `TrackEditor::checkTrack` and `TrackCheckScreen::enter` against `custom::missing`: every mix of none, one and two start, multilap,
/// finish and checkpoint blocks, with 0 to 3 laps, in all environments; and the 123 tables.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_games_check_misses_the_same() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0xC057_0007);
    let catalog = &library().catalog;
    let mut results = BTreeMap::new();
    let mut zero_laps = 0;
    let mut check = |g: &mut TrackGame<'_>, what: &str, bytes: &[u8]| {
        let core = PackedTrack::decode(bytes).unwrap();
        let environment = core.header.environment.unwrap().index() as i32;
        g.begin(setup(environment, 1, 6)).unwrap();
        g.load_custom_editor(bytes)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        let game = g.check_track().unwrap();
        let mut lacks = missing(&core, catalog);
        // Not part of the check: the author's run, and 0 laps, which it sets to 2.
        lacks.retain(|m| *m != Missing::AuthorRun);
        let no_laps = lacks.contains(&Missing::Laps);
        lacks.retain(|m| *m != Missing::Laps);
        // The game finds one thing, tmds-core all of them.
        let has = |f: fn(&Missing) -> bool| lacks.iter().any(f);
        let want = if has(|m| matches!(m, Missing::Blocks | Missing::Start)) {
            2
        } else if has(|m| matches!(m, Missing::SingleStart(_))) {
            3
        } else if has(|m| *m == Missing::Checkpoint) {
            6
        } else if has(|m| *m == Missing::SeparateFinish) {
            5
        } else if has(|m| *m == Missing::Finish) {
            4
        } else {
            1
        };
        assert_eq!(game.result, want, "{what}: {lacks:?}");
        assert_eq!(game.valid, lacks.is_empty(), "{what}");
        if no_laps && game.valid {
            assert_eq!(game.laps, 2, "{what}");
            zero_laps += 1;
        }
        *results.entry(want).or_insert(0) += 1;
    };
    for environment in Environment::ALL {
        let roles = &catalog.env(environment).roles;
        let kinds = [Role::Start, Role::Multilap, Role::Finish, Role::Checkpoint];
        let of_role = kinds.map(|k| self::of_role(environment, k));
        let plain = (catalog.env(environment).pieces.keys())
            .find(|id| kinds.iter().all(|k| !roles.get(*k).contains(id)))
            .unwrap();
        for mix in 0..81usize {
            for laps in 0..4 {
                let mut ids = vec![*plain; mix % 2];
                for (k, ids_of) in of_role.iter().enumerate() {
                    for _ in 0..mix / 3usize.pow(k as u32) % 3 {
                        ids.push(ids_of[r.below(ids_of.len())]);
                    }
                }
                // In any order, each in a place of its own.
                for i in (1..ids.len()).rev() {
                    ids.swap(i, r.below(i + 1));
                }
                let pieces: Vec<[u8; 5]> = (ids.iter().enumerate())
                    .map(|(i, id)| {
                        let (x, z) = (4 + 5 * (i % 3) as u8, 4 + 5 * (i / 3) as u8);
                        [*id, r.below(4) as u8, x, 0, z]
                    })
                    .collect();
                let mut info = random_info(&mut r, environment);
                info.lap_count = laps;
                g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
                let (bytes, _) = g.pack_pieces(&pieces, &info, true).unwrap();
                let what = format!("{} {mix} {laps}", environment.name());
                check(&mut g, &what, &bytes);
            }
        }
    }
    for t in built_in() {
        let name = t.source.name();
        let environment = t.table.environment;
        g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
        let info = random_info(&mut r, environment);
        let (bytes, _) = g.pack_script(&name, &info, true).unwrap();
        check(&mut g, &name, &bytes);
    }
    // By the check's result: 1 nothing missing, 2 no start, 3 more than one, 4 no finish, 5 a finish too many, 6 no checkpoint.
    let expected = [(1, 219), (2, 108), (3, 648), (4, 36), (5, 48), (6, 36)];
    assert_eq!(results, BTreeMap::from(expected));
    assert_eq!(zero_laps, 6);
}

// ---- triggers near the start, and planes that coincide (custom-tracks.md §2.6) ----

type Rows = [[i32; 3]; 4];

fn moved(m: &Rows, by: [i32; 3]) -> Rows {
    let mut m = *m;
    for (v, d) in m[3].iter_mut().zip(by) {
        *v += d;
    }
    m
}

/// One block alone, as the game loads it in the column [`PLACE`] and this row: its trigger, the cells it and its pillars fill (x and z
/// from its column), and the start matrix if it is a start. A raised block has another model, with another trigger, than one on the ground.
struct Block {
    id: u8,
    rotation: u8,
    row: i32,
    trigger: Option<Rows>,
    cells: Vec<[i32; 3]>,
    start: Option<Rows>,
}

/// Where the blocks are looked at: x and z.
const PLACE: [u8; 2] = [9, 9];
/// The rows they are looked at in: all of the grid's.
const ROWS: std::ops::Range<u8> = 0..20;
/// The rows of the starts and finishes the others are put around: on the ground, raised, and higher than 15, where the game makes no
/// pillars; seen from 14 only the blocks above are that high.
const LOOKED_FROM: [i32; 4] = [0, 5, 14, 16];

/// `None` where the block would stand out at the top of the grid.
fn block(
    g: &mut TrackGame<'_>,
    environment: Environment,
    id: u8,
    rotation: u8,
    row: u8,
) -> Option<Block> {
    let e = environment.index() as i32;
    let is_start = [Role::Start, Role::Multilap]
        .iter()
        .any(|r| of_role(environment, *r).contains(&id));
    let [x, z] = PLACE;
    let mut pieces = vec![[id, rotation, x, row, z]];
    // Triggers are made at a race's start, so there has to be one: far away, without a trigger of its own.
    if !is_start {
        pieces.push([of_role(environment, Role::Start)[0], 0, 2, 0, 2]);
    }
    g.begin(setup(e, 1, 6)).unwrap();
    let (bytes, _) = g
        .pack_pieces(
            &pieces,
            &GameTrackInfo {
                environment: e,
                lap_count: 1,
                ..GameTrackInfo::default()
            },
            false,
        )
        .unwrap();
    g.begin(setup(e, 1, 1)).unwrap_or_else(|e| panic!("{e}"));
    if let Err(e) = g.load_custom(&bytes) {
        let high = row >= 16 && e.to_string().contains("outside the 20 x 20 x 20 grid");
        assert!(high, "{id} in row {row}: {e}");
        return None;
    }
    g.restart().unwrap();
    let grid = g.grid().unwrap();
    let at = |i: usize| [i / 20 % 20, i / 400, i % 20].map(|v| v as i32);
    let own = (0..8000).filter(|i| grid[*i] == 0).map(|i| {
        let c = at(i);
        [c[0] - i32::from(x), c[1], c[2] - i32::from(z)]
    });
    let triggers = g.triggers().unwrap();
    assert!(triggers.len() <= 1, "{id}: {} triggers", triggers.len());
    Some(Block {
        id,
        rotation,
        row: row.into(),
        trigger: triggers.first().map(|t| t.matrix),
        cells: own.collect(),
        start: is_start.then(|| g.start().unwrap().matrix),
    })
}

/// Block `b` moved by whole columns: the trigger, unless one of its cells is one of `a`'s. A free place, as the editor sees it.
fn free(a: &Block, b: &Block, dx: i32, dz: i32) -> Option<Rows> {
    let taken = |c: &[i32; 3]| a.cells.contains(&[c[0] + dx, c[1], c[2] + dz]);
    let trigger = moved(&b.trigger?, [dx * 0x20000, 0, dz * 0x20000]);
    (!b.cells.iter().any(taken)).then_some(trigger)
}

/// The blocks with a role in one environment, in all four rotations and the rows of [`ROWS`].
struct Blocks {
    environment: Environment,
    /// Start and multilap blocks.
    starts: Vec<Block>,
    checkpoints: Vec<Block>,
    finishes: Vec<Block>,
}

/// Takes the lock around game code: call it before a [`GhostGame`] is open.
fn all_blocks() -> Vec<Blocks> {
    let mut g = open_tracks();
    let mut of = |environment, roles: &[Role]| -> Vec<Block> {
        let ids = roles.iter().flat_map(|r| of_role(environment, *r));
        ids.flat_map(|id| (0..4).flat_map(move |r| ROWS.map(move |y| (id, r, y))))
            .filter_map(|(id, r, y)| block(&mut g, environment, id, r, y))
            .collect()
    };
    Environment::ALL
        .into_iter()
        .map(|environment| Blocks {
            environment,
            starts: of(environment, &[Role::Start, Role::Multilap]),
            checkpoints: of(environment, &[Role::Checkpoint]),
            finishes: of(environment, &[Role::Finish]),
        })
        .collect()
}

/// A race with a finish line, if any, and these checkpoints, as `RaceState::restart` orders them. `multilap`: from a multilap start,
/// whose own line it is.
fn race(
    environment: Environment,
    line: Option<Rows>,
    multilap: bool,
    checkpoints: &[Rows],
) -> GameTrack {
    let own = checkpoints.len() as i32;
    let role = if multilap {
        Role::Multilap
    } else {
        Role::Start
    };
    let start = i32::from(of_role(environment, role)[0]);
    let mut pieces = vec![[start, if multilap { own } else { 0xFF }]];
    pieces.extend((0..own).map(|k| [0, k]));
    let finish = line.iter().map(|m| GameTrigger {
        name: String::new(),
        checkpoint: false,
        piece: None,
        matrix: *m,
    });
    let gates = checkpoints.iter().zip(1..).map(|(m, piece)| GameTrigger {
        name: String::new(),
        checkpoint: true,
        piece: Some(piece),
        matrix: *m,
    });
    GameTrack {
        environment: environment.index() as i32,
        laps: LAPS as i32,
        checkpoints: own + i32::from(multilap),
        pieces,
        start_piece: 0,
        triggers: finish.chain(gates).collect(),
    }
}

/// Laps of the made-up races: more than any test drives.
const LAPS: u32 = 99;

/// A ghost without a record: the live race's HUD needs a target.
fn target(checkpoints: i32) -> Vec<u8> {
    let count = checkpoints as u32;
    let mut words = vec![4, 1, 0, LAPS, count];
    words.extend(vec![0; (LAPS * count) as usize]);
    words.iter().flat_map(|w: &u32| w.to_le_bytes()).collect()
}

fn begin_live(g: &mut GhostGame, t: &GameTrack, start: Rows) {
    g.load(&target(t.checkpoints)).unwrap().expect("version 4");
    g.track(t).unwrap();
    g.live_begin(start, 0x1000).unwrap();
}

/// While the car waits, `triggerListUpdate` looks at a point ahead of it: towards +z at rest, else along its last small movement. By
/// straight ones, forwards, back, up or down, no checkpoint is passed from any start block, in any free place up to two columns and four
/// rows away; one finish block is. (Slanted ones: `triggers_a_slanted_movement_reaches`.)
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn no_checkpoint_is_crossed_at_the_start() {
    built();
    let all = all_blocks();
    let mut g = GhostGame::open().unwrap();
    // Places tried for checkpoints and finishes.
    let (mut tried, mut races) = ([0; 2], 0);
    let mut hits = [const { BTreeSet::new() }; 2];
    let mut close = Vec::new();
    for blocks in &all {
        assert!(blocks.checkpoints.iter().all(|b| b.trigger.is_some()));
        assert!(blocks.finishes.iter().all(|b| b.trigger.is_some()));
        for s in &blocks.starts {
            if !LOOKED_FROM.contains(&s.row) {
                continue;
            }
            let start = s.start.unwrap();
            let gates = blocks.checkpoints.iter().map(|b| (0, b));
            let mut near = Vec::new();
            for (kind, b) in gates.chain(blocks.finishes.iter().map(|b| (1, b))) {
                let up = b.row - s.row;
                if up.abs() > 4 {
                    continue;
                }
                // Farther away than two columns, 64 units, nothing is near.
                for i in 0..5 * 5 {
                    let (dx, dz) = (i % 5 - 2, i / 5 - 2);
                    if let Some(trigger) = free(s, b, dx, dz) {
                        tried[kind] += 1;
                        near.push((kind, b, [dx, up, dz], trigger));
                    }
                }
            }
            for batch in near.chunks(64) {
                // All made as checkpoints, so that the game tells each crossing.
                let boxes: Vec<Rows> = batch.iter().map(|b| b.3).collect();
                let t = race(blocks.environment, None, false, &boxes);
                // At rest, or a hair forwards, back, up or down: only the direction counts. Each alone, then one after the other.
                let ahead = start[2].map(|v| v.signum() * i32::from(v.abs() > 0x800));
                let steps: [[i32; 3]; 5] =
                    [[0; 3], ahead, ahead.map(|v| -v), [0, 1, 0], [0, -1, 0]];
                let alone = steps.iter().map(|s| (false, std::slice::from_ref(s)));
                for (swaying, path) in alone.chain([(true, &steps[..])]) {
                    begin_live(&mut g, &t, start);
                    races += 1;
                    let mut at = start;
                    for step in path {
                        at = moved(&at, *step);
                        for p in g.live_step(at, None).unwrap().passed {
                            let (kind, b, by, trigger) = batch[p.checkpoint.unwrap() as usize];
                            let what = (blocks.environment.name(), ["checkpoint", "finish"][kind]);
                            // Start block, the other block, and where that is.
                            let hits = &mut hits[usize::from(swaying)];
                            hits.insert((what, s.id, s.row, b.id, by));
                            if swaying && kind == 0 {
                                close.push((blocks.environment, s.id, start, steps, trigger));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!((tried, races), ([730_608, 324_496], 99_384));
    // Where the finish would be: on the ground there is no room below.
    let finish = |row| (("Desert", "finish"), 16, row, 7, [0, -2, 0]);
    let finishes = [5, 14, 16].map(finish);
    let [alone, swaying] = hits;
    assert_eq!(alone, BTreeSet::from(finishes));
    // Two rows above some of Rally's starts checkpoint 19 is that near.
    let above = |start, row| (("Rally", "checkpoint"), start, row, 19, [0, 2, 0]);
    let mut more = BTreeSet::from(finishes);
    more.extend(LOOKED_FROM.map(|row| above(31, row)));
    more.extend(LOOKED_FROM.map(|row| above(42, row)));
    more.extend([5, 14, 16].map(|row| above(60, row)));
    assert_eq!(swaying, more);

    // Which two movements, one after the other, reach it: all 25 pairs, for every rotation and row.
    let names = ["rest", "forwards", "back", "up", "down"];
    let mut pairs: BTreeMap<_, usize> = BTreeMap::new();
    let places = close.len();
    for (environment, id, start, steps, trigger) in close {
        let t = race(environment, None, false, &[trigger]);
        for i in 0..25 {
            begin_live(&mut g, &t, start);
            let one = moved(&start, steps[i / 5]);
            assert!(g.live_step(one, None).unwrap().passed.is_empty());
            let two = moved(&one, steps[i % 5]);
            if !g.live_step(two, None).unwrap().passed.is_empty() {
                *pairs.entry((id, names[i / 5], names[i % 5])).or_default() += 1;
            }
        }
    }
    // Up, after the test point was before or behind the start: always after rest, and by the rotation after forwards or back. A first
    // movement alone never does (above).
    let after = |id, rest, other| {
        [("rest", rest), ("forwards", other), ("back", other)].map(|(one, n)| ((id, one, "up"), n))
    };
    let expected = [after(31, 56, 24), after(42, 56, 24), after(60, 42, 18)];
    assert_eq!(places, 154);
    assert_eq!(pairs, expected.into_iter().flatten().collect());
}

/// How far ahead of the car's movement `triggerListUpdate` looks (`triggerLookAhead`, `ov002_trigger_list.cpp`), by environment.
const LOOK_AHEAD: [i64; 3] = [0x3000, 0x3800, 0x2000];

/// Whether a trigger's area, 0.55 of its sides, is within the look-ahead of a point (and a sixteenth of a unit more, for the movement
/// itself). If not, no small movement from there can cross it.
fn in_reach(environment: Environment, from: [i32; 3], m: &Rows) -> bool {
    let away = |i: usize| {
        let half = (i64::from(m[0][i].abs() + m[1][i].abs()) * 2253) >> 12;
        (i64::from((from[i] - m[3][i]).abs()) - half).max(0)
    };
    let reach = LOOK_AHEAD[environment.index()] + 0x100;
    (0..3).map(|i| away(i) * away(i)).sum::<i64>() <= reach * reach
}

/// Every direction from the middle of a cube to a point of a grid on its surface, as a movement of about a sixtieth of a unit.
fn fan() -> Vec<[i32; 3]> {
    const N: i32 = 13;
    let mut all = Vec::new();
    for x in -N..=N {
        for y in -N..=N {
            for z in -N..=N {
                if [x, y, z].iter().any(|v| v.abs() == N) {
                    all.push([4 * x, 4 * y, 4 * z]);
                }
            }
        }
    }
    all
}

/// The same at a slant: which checkpoints and finishes a waiting car passes by one small movement in any direction (4058 of them), in free
/// places up to two columns away, in all rows. Only triggers whose area is within the look-ahead are put into the game's race.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn triggers_a_slanted_movement_reaches() {
    built();
    let all = all_blocks();
    let mut g = GhostGame::open().unwrap();
    let fan = fan();
    let (mut tried, mut races) = (0, 0);
    // Start and trigger, how it lies to the start: in which rows of the start, turned how, and the fewest and most directions.
    type Found = (BTreeSet<i32>, BTreeSet<u8>, usize, usize);
    let mut hits: BTreeMap<_, Found> = BTreeMap::new();
    let mut near_only = BTreeSet::new();
    for blocks in &all {
        let e = blocks.environment;
        for s in blocks
            .starts
            .iter()
            .filter(|s| LOOKED_FROM.contains(&s.row))
        {
            let start = s.start.unwrap();
            let ahead = start[2].map(|v| v.signum() * i32::from(v.abs() > 0x800));
            let mut near = Vec::new();
            for b in blocks.checkpoints.iter().chain(&blocks.finishes) {
                for i in 0..5 * 5 {
                    let (dx, dz) = (i % 5 - 2, i / 5 - 2);
                    let Some(trigger) = free(s, b, dx, dz) else {
                        continue;
                    };
                    tried += 1;
                    if in_reach(e, start[3], &trigger) {
                        // Seen from the start: columns ahead and to the side, and how it is turned.
                        let along = dx * ahead[0] + dz * ahead[2];
                        let across = dx * ahead[2] - dz * ahead[0];
                        let turned = (b.rotation + 4 - s.rotation) % 4;
                        let up = b.row - s.row;
                        near.push((((e.name(), s.id, b.id, up, along, across), turned), trigger));
                    }
                }
            }
            if near.is_empty() {
                continue;
            }
            assert!(near.len() <= 64);
            let boxes: Vec<Rows> = near.iter().map(|b| b.1).collect();
            let t = race(e, None, false, &boxes);
            let mut found = vec![0; near.len()];
            for by in &fan {
                begin_live(&mut g, &t, start);
                races += 1;
                for p in g.live_step(moved(&start, *by), None).unwrap().passed {
                    found[p.checkpoint.unwrap() as usize] += 1;
                }
            }
            for (((key, turned), _), n) in near.into_iter().zip(found) {
                if n == 0 {
                    near_only.insert((key, turned));
                    continue;
                }
                let new = (BTreeSet::new(), BTreeSet::new(), usize::MAX, 0);
                let (rows, turns, fewest, most) = hits.entry(key).or_insert(new);
                rows.insert(s.row);
                turns.insert(turned);
                (*fewest, *most) = (n.min(*fewest), n.max(*most));
            }
        }
    }
    assert_eq!((fan.len(), tried, races), (4058, 2_715_072, 389_568));
    let raised = || BTreeSet::from([5, 14, 16]);
    let any_way = || BTreeSet::from([0, 1, 2, 3]);
    let sideways = || BTreeSet::from([1, 3]);
    let ground_too = || BTreeSet::from(LOOKED_FROM);
    // How many rows higher the trigger is, and how many columns ahead and to the side.
    let expected = [
        (
            ("Stadium", 4, 123, -1, -1, 0),
            (raised(), sideways(), 13, 13),
        ),
        (
            ("Stadium", 4, 126, -2, -1, 0),
            (raised(), sideways(), 54, 54),
        ),
        (
            ("Stadium", 4, 127, -2, -1, 0),
            (raised(), sideways(), 54, 54),
        ),
        (
            ("Stadium", 4, 128, -1, -1, 0),
            (raised(), sideways(), 137, 143),
        ),
        (
            ("Stadium", 4, 128, -2, -1, 0),
            (raised(), sideways(), 137, 143),
        ),
        (
            ("Stadium", 4, 128, -3, -1, 0),
            (raised(), sideways(), 124, 128),
        ),
        (
            ("Stadium", 23, 128, -4, 0, 0),
            (raised(), any_way(), 86, 96),
        ),
        // The finish.
        (("Desert", 4, 7, -2, 0, 0), (raised(), any_way(), 383, 1748)),
        (
            ("Desert", 16, 7, -2, 0, 0),
            (raised(), any_way(), 2362, 2420),
        ),
        (
            ("Desert", 16, 24, -2, 0, 0),
            (raised(), any_way(), 100, 112),
        ),
        (
            ("Rally", 31, 19, 2, 0, 0),
            (ground_too(), any_way(), 1096, 1132),
        ),
        (
            ("Rally", 42, 19, 2, 0, 0),
            (ground_too(), any_way(), 1104, 1140),
        ),
        (("Rally", 60, 19, 2, 0, 0), (raised(), any_way(), 398, 420)),
    ];
    assert_eq!(hits, BTreeMap::from(expected));
    // Within the look-ahead, but passed by none of these movements: all behind Stadium's start 4.
    assert_eq!(near_only.len(), 32);
    assert!((near_only.iter()).all(|((name, start, ..), _)| (*name, *start) == ("Stadium", 4)));
}
/// A multilap block's own finish line goes through its start point, so a waiting car can use up the first crossing, which the race means
/// to ignore. The ROM's 25 multilap tracks: whether that happens at rest, and whether driving off then crosses the line. The races have
/// no checkpoint, so that a crossing after the first counts a lap and shows.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_line_of_a_multilap_start() {
    built();
    let mut found = Vec::new();
    // Closed again before the race is opened: both hold the lock.
    {
        let mut tracks = open_tracks();
        for t in built_in() {
            let p = &t.placement;
            let start = &p.pieces[p.start.unwrap()];
            if !start.has_role(Role::Multilap) {
                continue;
            }
            let environment = t.table.environment;
            let name = t.source.name();
            let e = environment.index() as i32;
            let info = GameTrackInfo {
                environment: e,
                ..GameTrackInfo::default()
            };
            tracks.begin(setup(e, 1, 6)).unwrap();
            let (bytes, packed) = tracks.pack_script(&name, &info, false).unwrap();
            tracks.begin(setup(e, packed.time_of_day, 1)).unwrap();
            tracks.load_custom(&bytes).unwrap();
            tracks.restart().unwrap();
            let there = tracks.start().unwrap();
            let triggers = tracks.triggers().unwrap();
            let mut lines = triggers.iter().filter(|t| !t.checkpoint);
            let line = lines.next().expect("a finish line").matrix;
            assert!(lines.next().is_none(), "{name}: one line");
            found.push((environment, start.rotation, line, there));
        }
    }
    assert_eq!(found.len(), 25);
    let mut g = GhostGame::open().unwrap();
    // By rotation: tracks, those whose line is crossed at rest, and those where driving off crosses it.
    let mut seen = [[0; 3]; 4];
    for (environment, rotation, line, start) in found {
        begin_live(
            &mut g,
            &race(environment, Some(line), true, &[]),
            start.matrix,
        );
        let mut skip = true;
        let mut crossed = |g: &mut GhostGame, at: Rows| {
            let s = g.live_step(at, None).unwrap();
            let first = skip && !s.skip_finish_line;
            skip = s.skip_finish_line;
            usize::from(first) + s.passed.len()
        };
        let rest: usize = (0..5).map(|_| crossed(&mut g, start.matrix)).sum();
        g.live_start().unwrap();
        // Half a unit an update, in the direction of the start.
        let ahead = start.respawn_direction.map(|v| v / 2);
        let mut at = start.matrix;
        let mut off = 0;
        for _ in 0..40 {
            at = moved(&at, ahead);
            off += crossed(&mut g, at);
        }
        assert!(rest <= 1 && off <= 1, "{rest} {off}");
        let n = &mut seen[usize::from(rotation)];
        for (n, v) in n.iter_mut().zip([1, rest, off]) {
            *n += v;
        }
    }
    assert_eq!(seen, [[11, 11, 11], [3, 3, 3], [2, 2, 0], [9, 9, 0]]);
}

/// The longest step of a medal ghost, in units (custom-tracks.md §2.6), as fx32.
const LONGEST_STEP: i64 = 0x2570;

/// Drives straight through a trigger's rectangle at a point of it (in quarters of its half sides), from eight units before to behind it:
/// where the car starts, and its place after each update.
fn through(m: &Rows, at: [i32; 2]) -> (Rows, Vec<Rows>) {
    let point: [i32; 3] =
        std::array::from_fn(|i| m[3][i] + m[0][i] / 8 * at[0] + m[1][i] / 8 * at[1]);
    let mut from = [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x1000], point];
    from = moved(&from, m[2].map(|v| -8 * v));
    let step = m[2].map(|v| ((i64::from(v) * LONGEST_STEP) >> 12) as i32);
    let mut at = from;
    let places = (0..8).map(|_| {
        at = moved(&at, step);
        at
    });
    (from, places.collect())
}

/// The direction a trigger's plane faces: x, y or z, or `None` for a slanted one.
fn faces(m: &Rows) -> Option<usize> {
    let mut long = (0..3).filter(|i| m[2][*i].abs() > 0x20);
    long.next().filter(|_| long.next().is_none())
}

/// What the areas of two triggers that face the same way have in common, seen from there.
struct Common {
    /// How far apart the planes are.
    gap: i32,
    /// The middle of what they share, in the first one's plane, and how high that is.
    middle: [i32; 3],
    height: i32,
}

/// `TriggerPlane` (`trigger_plane.cpp`) counts a crossing when the test point behind the plane is within 0.55 of the trigger's sides. (And
/// within a circle that cuts the corners, which is left out here: so this finds rather too many than too few.)
fn common(a: &Rows, b: &Rows, normal: usize) -> Option<Common> {
    let half = |m: &Rows, i: usize| {
        ((i64::from(m[0][i].abs() + m[1][i].abs()) * 2253 + 4095) >> 12) as i32
    };
    let from = |i: usize| (a[3][i] - half(a, i)).max(b[3][i] - half(b, i));
    let to = |i: usize| (a[3][i] + half(a, i)).min(b[3][i] + half(b, i));
    (0..3)
        .filter(|i| *i != normal)
        .all(|i| from(i) < to(i))
        .then(|| Common {
            gap: (a[3][normal] - b[3][normal]).abs(),
            middle: std::array::from_fn(|i| {
                if i == normal {
                    a[3][i]
                } else {
                    from(i) + (to(i) - from(i)) / 2
                }
            }),
            height: to(1) - from(1),
        })
}
/// Checkpoints whose plane is a finish's: a car can pass both in one update. Every finish and multilap block, every checkpoint turned the
/// same way or by a half turn, in every free place up to two columns beside it and four rows above and below.
///
/// By comparing the areas, in all rows, which leaves out no pair; each one found is driven through in the game's race. And without that
/// comparison: 25 lines through each finish of four rows, at one speed. They find no other pair, but miss the lowest overlap.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn checkpoints_in_the_plane_of_a_finish() {
    built();
    let all = all_blocks();
    let mut g = GhostGame::open().unwrap();
    // By the areas: pairs compared, the smallest gap between planes that are not the same, the lowest and highest overlap.
    let (mut compared, mut next, mut heights) = (0, i32::MAX, (i32::MAX, 0));
    let mut flat = BTreeSet::new();
    // Environment, finish and its row, checkpoint and where it is: how many of the four rotations and two directions.
    let mut found: BTreeMap<_, usize> = BTreeMap::new();
    let mut examples = BTreeMap::new();
    // By the lines.
    let (mut tried, mut races) = (0, 0);
    let mut sampled: BTreeMap<_, usize> = BTreeMap::new();
    for blocks in &all {
        let name = blocks.environment.name();
        let multilap = blocks.starts.iter().filter(|b| b.trigger.is_some());
        for line in blocks.finishes.iter().chain(multilap) {
            let m = line.trigger.unwrap();
            let normal = faces(&m).expect("an upright finish");
            let mut near = Vec::new();
            for b in &blocks.checkpoints {
                let up = b.row - line.row;
                if (b.rotation + line.rotation) % 2 != 0 || up.abs() > 4 {
                    continue;
                }
                for i in 0..5 * 5 {
                    let (dx, dz) = (i % 5 - 2, i / 5 - 2);
                    if let Some(trigger) = free(line, b, dx, dz) {
                        near.push(((name, line.id, line.row, b.id, [dx, up, dz]), trigger));
                    }
                }
            }
            compared += near.len();
            for (key, gate) in &near {
                if faces(gate) != Some(normal) {
                    assert_eq!(faces(gate), Some(1), "{key:?}: a slanted checkpoint");
                    flat.insert((name, key.3));
                    continue;
                }
                let Some(c) = common(&m, gate, normal) else {
                    continue;
                };
                if c.gap != 0 {
                    next = next.min(c.gap);
                    continue;
                }
                heights = (heights.0.min(c.height), heights.1.max(c.height));
                *found.entry(*key).or_default() += 1;
                // Through the middle of what they share.
                let mut there = m;
                there[3] = c.middle;
                let (from, places) = through(&there, [0; 2]);
                let t = race(blocks.environment, None, false, &[m, *gate]);
                begin_live(&mut g, &t, from);
                let both =
                    (places.iter()).any(|at| g.live_step(*at, None).unwrap().passed.len() == 2);
                assert!(both, "{key:?}: passed in one update");
                examples.insert(*key, (blocks.environment, m, *gate, from, places));
            }
            if !LOOKED_FROM.contains(&line.row) {
                continue;
            }
            tried += near.len();
            for batch in near.chunks(63) {
                let boxes: Vec<Rows> = std::iter::once(m)
                    .chain(batch.iter().map(|(_, m)| *m))
                    .collect();
                let t = race(blocks.environment, None, false, &boxes);
                let mut hits = BTreeSet::new();
                for k in 0..25 {
                    let (from, places) = through(&m, [k % 5 - 2, k / 5 - 2].map(|v| 2 * v));
                    begin_live(&mut g, &t, from);
                    races += 1;
                    for at in places {
                        let s = g.live_step(at, None).unwrap();
                        let passed: Vec<usize> = (s.passed.iter())
                            .map(|p| p.checkpoint.unwrap() as usize)
                            .collect();
                        if passed.contains(&0) {
                            hits.extend(passed.into_iter().filter(|i| *i > 0).map(|i| i - 1));
                        }
                    }
                }
                for i in hits {
                    *sampled.entry(batch[i].0).or_default() += 1;
                }
            }
        }
    }
    assert_eq!((tried, races), (365_304, 147_200));
    // The next planes are seven units apart, three times the longest step.
    assert_eq!((compared, next), (1_861_024, 0x6FFF));
    // From half a unit to nearly six.
    assert_eq!(heights, (2054, 23_764));
    assert_eq!(flat, BTreeSet::from([("Stadium", 129)]));

    // Finish, checkpoint, how many rows higher that is, and the finish's rows. In all four rotations, turned either way.
    let pairs = [
        ("Stadium", 23, 25, 2, 0..=16),
        ("Desert", 7, 17, 2, 0..=16),
        ("Desert", 7, 24, 2, 0..=16),
        ("Desert", 7, 51, 2, 0..=16),
        // Too tall for row 18.
        ("Desert", 7, 107, 2, 0..=15),
        ("Desert", 16, 24, 2, 0..=16),
        ("Desert", 16, 24, -2, 2..=18),
        ("Rally", 18, 19, 2, 0..=16),
        ("Rally", 60, 19, 2, 0..=16),
        ("Rally", 60, 24, 2, 0..=16),
        // Only where block 60 has no pillars: they fill the place.
        ("Rally", 60, 19, -2, 16..=18),
        ("Rally", 60, 33, -2, 16..=18),
        ("Rally", 60, 44, -2, 16..=18),
    ];
    let expected = pairs.into_iter().flat_map(|(name, line, gate, up, rows)| {
        rows.map(move |row| ((name, line, row, gate, [0, up, 0]), 8))
    });
    assert_eq!(found, expected.collect());
    // The lines miss the half unit that Desert's 16 and 24 share.
    found.retain(|(_, line, row, ..), _| *line != 16 && LOOKED_FROM.contains(row));
    assert_eq!(sampled, found);
    // What then happens, with the finish as a finish: the race tests it first.
    let mut drives = 0;
    for ((_, line, ..), (environment, m, gate, from, places)) in examples {
        let multilap = of_role(environment, Role::Multilap).contains(&line);
        let t = race(environment, Some(m), multilap, &[gate]);
        begin_live(&mut g, &t, from);
        let run = |g: &mut GhostGame, places: &mut dyn Iterator<Item = &Rows>| {
            let mut passed = Vec::new();
            let mut finished = false;
            for at in places {
                let s = g.live_step(*at, None).unwrap();
                passed.extend(s.passed.iter().map(|p| p.checkpoint));
                finished |= s.finished;
            }
            (passed, finished)
        };
        // There: the checkpoint counts, the finish did not yet. (On a multilap track this is the crossing the race ignores.)
        assert_eq!(run(&mut g, &mut places.iter()), (vec![Some(0)], false));
        let back = run(&mut g, &mut places.iter().rev().chain([&from]));
        if multilap {
            // Back: the lap counts, and the checkpoint is passed again in the same update, for the next one.
            assert_eq!(back, (vec![Some(1), Some(0)], false));
        } else {
            // Back: only now is the race over.
            assert_eq!(back, (vec![None], true));
        }
        drives += 1;
    }
    assert_eq!(drives, 178);
}
