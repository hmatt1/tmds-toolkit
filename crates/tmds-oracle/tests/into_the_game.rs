//! L2 for the way back (`docs/studio/into-the-game.md`): tmds-core packs tracks and puts them into copies of saves; the game's own packer
//! (`trackLoaderPack`) and its own save code, host-built, do the same with the same values. **Whole tracks and whole chips are compared, byte
//! for byte.**
//!
//! **Privacy:** names are invented, profiles random. No assertion prints a byte or a name.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;
#[path = "common/packed.rs"]
mod packed;

use std::collections::BTreeSet;

use packed::{Rng, built, built_in, open_tracks, random_pieces, setup};
use tmds_core::custom::{
    CustomTrack, GAME_NAME_LEN, GameName, MAX_GAME_PIECES, NewTrack, PackedPiece, PackedTrack,
    RetryGoals, SavedDate, TimeGoals,
};
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::save::{SaveCopy, SaveFile};
use tmds_core::tracks::{CustomSource, Difficulty, PlaceOptions, TimeOfDay, TrackKind};
use tmds_oracle::saves::{CHIP_SIZE, SaveGame};
use tmds_oracle::tracks::{GameTrackInfo, TrackGame};

/// A name of the game's keyboard, 1 to 10 characters.
fn random_name(r: &mut Rng) -> GameName {
    const KEYS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'!,.?\xC0\xC1\xC2\xC4\xC7\xC8\xC9\xCA\xCB\xCC\xCD\xCE\xCF\xD1\xD2\xD3\xD4\xD6\xD9\xDA\xDB\xDC\xDF\xA1\xBF";
    let len = 1 + r.below(GAME_NAME_LEN);
    let mut text: Vec<char> = (0..len)
        .map(|_| char::from(KEYS[r.below(KEYS.len())]))
        .collect();
    // A space, but not at an end.
    if len > 2 && r.below(2) == 0 {
        text[1 + r.below(len - 2)] = ' ';
    }
    GameName::new(&text.iter().collect::<String>()).expect("a name")
}

/// Everything but the blocks, with any value the game's editor can store.
fn random_track(r: &mut Rng, environment: Environment, pieces: &[[u8; 5]]) -> NewTrack {
    let ordered = |r: &mut Rng| {
        // Goals the person has changed: still in order.
        let mut t: [i32; 4] = std::array::from_fn(|_| 1 + r.below(0x3FFF_FFFF) as i32);
        t.sort_unstable();
        t
    };
    let times = match r.below(4) {
        0 => TimeGoals::NONE,
        1 => {
            let [author, gold, silver, bronze] = ordered(r);
            TimeGoals {
                author,
                gold,
                silver,
                bronze,
            }
        }
        _ => TimeGoals::of_author(1 + r.below(0x100_0000) as i32),
    };
    let retries = match r.below(4) {
        0 => RetryGoals::NONE,
        1 => {
            let mut n: [u8; 4] = std::array::from_fn(|_| r.below(255) as u8);
            n.sort_unstable();
            let [author, gold, silver, bronze] = n;
            RetryGoals {
                author,
                gold,
                silver,
                bronze,
            }
        }
        _ => RetryGoals::of_author(r.below(256) as u8),
    };
    NewTrack {
        name: random_name(r),
        author: (r.below(5) != 0).then(|| random_name(r)),
        environment,
        time_of_day: TimeOfDay::ALL[r.below(3)],
        is_platform: r.below(2) == 1,
        laps: 1 + r.below(50) as u8,
        difficulty: Difficulty::ALL[r.below(5)],
        date: SavedDate {
            year: r.below(100) as u8,
            month: 1 + r.below(12) as u8,
            day: 1 + r.below(28) as u8,
            hour: r.below(24) as u8,
            minute: r.below(60) as u8,
            hour_again: 0,
        },
        times,
        retries,
        pieces: pieces
            .iter()
            .map(|&[id, rotation, x, y, z]| PackedPiece {
                id,
                rotation,
                cell: [x, y, z],
            })
            .collect(),
    }
}

/// The same values in the game's `TrackInfo`.
fn as_info(t: &NewTrack) -> GameTrackInfo {
    let field = |n: &str| {
        let mut out = [0; 12];
        for (to, c) in out.iter_mut().zip(n.chars()) {
            *to = u8::try_from(u32::from(c)).expect("Latin-1");
        }
        out
    };
    let d = &t.date;
    GameTrackInfo {
        track_name: field(t.name.text()),
        author_name: field(t.author.as_ref().map_or("", GameName::text)),
        lap_count: t.laps.into(),
        is_platform: t.is_platform.into(),
        author_retries: t.retries.author.into(),
        // The packer counts them itself.
        piece_count: 0,
        environment: t.environment.index() as i32,
        time_of_day: t.time_of_day.index().into(),
        difficulty: t.difficulty.index().into(),
        // The second is any number: the packer writes the hour there.
        date: [d.year, d.month, d.day, d.hour, d.minute, 33].map(i32::from),
        times: [t.times.author, t.times.gold, t.times.silver, t.times.bronze],
        retries: [t.retries.gold, t.retries.silver, t.retries.bronze].map(i32::from),
    }
}

fn rows(pieces: &[PackedPiece]) -> Vec<[u8; 5]> {
    pieces
        .iter()
        .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
        .collect()
}

fn pack_by_the_game(g: &mut TrackGame<'_>, t: &NewTrack) -> Vec<u8> {
    g.begin(setup(t.environment.index() as i32, 1, 6)).unwrap();
    let pieces = rows(&t.stored_pieces());
    g.pack_pieces(&pieces, &as_info(t), false).unwrap().0
}

/// The 123 tables of the ROM, through the editor's grid as the editor saves a track.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_games_own_tracks_are_packed_the_same() {
    built();
    let all = built_in();
    let mut g = open_tracks();
    let mut r = Rng(0x1470_0001);
    let (mut same, mut pieces, mut moved, mut without_time) = (0, 0, 0, 0);
    for t in all {
        let name = t.source.name();
        let table = &t.table;
        let environment = table.environment;
        // In the order of the file: ours puts the 57 first by itself.
        let in_file: Vec<[u8; 5]> = table
            .pieces
            .iter()
            .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
            .collect();
        let mut ours = random_track(&mut r, environment, &in_file);
        ours.is_platform = t.source.kind == TrackKind::Platform;
        g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
        let (bytes, used) = g.pack_script(&name, &as_info(&ours), true).unwrap();
        // What the script says of itself takes the place of what was given.
        ours.time_of_day = TimeOfDay::ALL[used.time_of_day as usize];
        let [author, gold, silver, bronze] = used.times;
        ours.times = TimeGoals {
            author,
            gold,
            silver,
            bronze,
        };
        // Three scripts have no time of their own (`puz/extreme/2`, for one): what was given stays.
        without_time += usize::from(ours.times != TimeGoals::of_author(author));
        ours.laps = used.lap_count as u8;
        let packed = ours
            .pack()
            .unwrap_or_else(|e| panic!("{name}: {:?}", e.first()));
        assert!(packed == bytes, "{name}: other bytes");
        assert!(ours.is_stored_as(&PackedTrack::decode(&bytes).unwrap()));
        same += 1;
        pieces += in_file.len();
        moved += usize::from(rows(&ours.stored_pieces()) != in_file);
    }
    assert_eq!((same, pieces, moved, without_time), (123, 6478, 6, 3));
}

/// Made-up tracks: every number of blocks, every block of every environment, every value of every field the editor can store.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn made_up_tracks_are_packed_the_same() {
    built();
    let mut g = open_tracks();
    let mut r = Rng(0x1470_0002);
    let (mut sizes, mut blocks) = (BTreeSet::new(), BTreeSet::new());
    let mut count = 0;
    for i in 0..9000 {
        let environment = Environment::ALL[i % 3];
        let n = 1 + (i / 3) % MAX_GAME_PIECES;
        let pieces = random_pieces(&mut r, environment, n);
        let t = random_track(&mut r, environment, &pieces);
        let ours = t.pack().expect("a good track");
        assert!(ours == pack_by_the_game(&mut g, &t), "track {i}");
        assert!(t.is_stored_as(&PackedTrack::decode(&ours).unwrap()));
        sizes.insert(ours.len());
        blocks.extend(pieces.iter().map(|p| (i % 3, p[0])));
        count += n;
    }
    eprintln!("9000 tracks, {count} blocks, {} kinds", blocks.len());
    assert_eq!((sizes.len(), blocks.len()), (126, 402));
}

/// For every block the editor offers, in every environment and turned each way: which cells beside its own it takes, pillars included.
fn reach() -> Vec<Vec<(u8, u8, [i32; 6])>> {
    let place = |environment, id, rotation| {
        let mut t = random_track(&mut Rng(1), environment, &[[id, rotation, 10, 8, 10]]);
        t.name = GameName::new("ONE").unwrap();
        let t = PackedTrack::decode(&t.pack().unwrap()).unwrap();
        let (lib, vfs) = (packed::library(), packed::vfs());
        let options = PlaceOptions::default();
        let t = CustomTrack::load(lib, vfs, CustomSource::PackedFile, &t, None, options).unwrap();
        let p = &t.track.placement.pieces[0];
        let mut far = [0; 6];
        for c in p.footprint_cells.iter().chain(&p.pillar_cells) {
            for (k, own) in [10, 8, 10].into_iter().enumerate() {
                let by = i32::from(c[k]) - own;
                // Pillars go down to the ground from any height.
                let by = if k == 1 { by.max(0) } else { by };
                far[k] = far[k].min(by);
                far[k + 3] = far[k + 3].max(by);
            }
        }
        far
    };
    let catalog = &packed::library().catalog;
    let of = |e: Environment| {
        let all = catalog.env(e).pieces.values();
        let ids = all.filter(|p| p.list == PieceList::TopFolder).map(|p| p.id);
        let turned = ids.flat_map(|id| (0..4).map(move |rotation| (id, rotation)));
        turned
            .map(|(id, turn)| (id, turn, place(e, id, turn)))
            .collect()
    };
    Environment::ALL.into_iter().map(of).collect()
}

/// Made-up tracks in no order of ours, **through the editor's own grid**: it takes the blocks as they come, orders them itself, and packs them. In the
/// test above both sides were given them in order.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_editor_orders_the_blocks_as_we_do() {
    built();
    let mut r = Rng(0x1470_0005);
    let blocks = reach();
    let mut g = open_tracks();
    let (mut moved, mut kinds) = (0, BTreeSet::new());
    for i in 0..9000 {
        let environment = Environment::ALL[i % 3];
        let n = 1 + (i / 3) % MAX_GAME_PIECES;
        let pieces: Vec<[u8; 5]> = (0..n)
            .map(|_| {
                let all = &blocks[i % 3];
                let (id, turn, far) = all[r.below(all.len())];
                let cell = std::array::from_fn::<u8, 3, _>(|k| {
                    let room = 20 + far[k] - far[k + 3];
                    (r.below(room as usize) as i32 - far[k]) as u8
                });
                [id, turn, cell[0], cell[1], cell[2]]
            })
            .collect();
        let t = random_track(&mut r, environment, &pieces);
        let ours = t.pack().expect("a good track");
        g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
        let (by_editor, _) = g
            .pack_pieces(&pieces, &as_info(&t), true)
            .unwrap_or_else(|e| panic!("track {i}: {e}"));
        assert!(ours == by_editor, "track {i}");
        moved += usize::from(rows(&t.stored_pieces()) != pieces);
        kinds.extend(pieces.iter().map(|p| (i % 3, p[0])));
    }
    eprintln!(
        "9000 tracks, {} kinds, {moved} put in another order",
        kinds.len()
    );
    assert!(kinds.len() == 314 && moved > 500, "{} {moved}", kinds.len());
}

/// The signs a name can have are those on the keys of the ROM, and the space.
#[test]
#[ignore = "needs TMDS_ROM"]
fn names_have_the_keyboards_letters() {
    // `qwertyKeyLayout`, `azertyKeyLayout`, `accentKeyLayout` (`src/menus/on_screen_keyboard.cpp`): 41 keys each, by language and for the accents.
    let arm9 = packed::rom().arm9().expect("ARM9");
    let mut keys: BTreeSet<u8> = BTreeSet::new();
    for at in [0xD_B480, 0xD_B4AC, 0xD_B4D8] {
        let layout: &[u8] = &arm9[at..at + 41];
        assert_eq!(arm9[at + 41], 0);
        keys.extend(layout);
    }
    assert!(keys.contains(&b' ') && keys.len() == 41 + 25 + 1);
    for c in 0..=0xFF_u8 {
        // Not at an end, where a space cannot be.
        let text: String = ['A', char::from(c), 'A'].iter().collect();
        assert_eq!(GameName::new(&text).is_ok(), keys.contains(&c), "{c:#04x}");
    }
}

fn open_save() -> SaveGame {
    SaveGame::open().unwrap_or_else(|e| panic!("session: {e}"))
}

/// A chip as the game first writes it, with random profiles and invented names.
fn new_save(g: &mut SaveGame, r: &mut Rng) -> Vec<u8> {
    g.chip(&[0xFF; CHIP_SIZE]).unwrap();
    assert!(g.load().unwrap().reset);
    g.fill(&r.bytes(CHIP_SIZE)).unwrap();
    for profile in 0..3 {
        g.names(profile, "INVENTED", "MADEUP").unwrap();
    }
    assert_eq!(g.save(false).unwrap(), 0);
    g.read_chip().0
}

/// The bytes both sides pack for a track: the packers are compared above.
fn made_up(r: &mut Rng, count: usize, number: usize) -> NewTrack {
    let environment = Environment::ALL[r.below(3)];
    let pieces = random_pieces(r, environment, count);
    let mut t = random_track(r, environment, &pieces);
    t.name = GameName::new(&format!("T{number}")).unwrap();
    t
}

/// Every size of a track at each of the 60 places.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn full_saves_are_the_same_chip() {
    built();
    // The pieces come from the ROM's catalog; it is loaded before the save's session takes the game's code.
    let _ = packed::library();
    let mut g = open_save();
    let mut r = Rng(0x1470_0003);
    for round in 0..MAX_GAME_PIECES {
        let empty = new_save(&mut g, &mut r);
        let mut copy = SaveCopy::open(&empty).unwrap();
        for place in 0..60 {
            let t = made_up(&mut r, 1 + (place + round) % MAX_GAME_PIECES, place);
            assert_eq!(g.store(place, &t.pack().unwrap()).unwrap(), place);
            assert_eq!(g.save(true).unwrap(), 0);
            assert_eq!(copy.add(&t), Ok(place as u8));
        }
        assert!(
            copy.finish().unwrap() == g.read_chip().0,
            "round {round}: another chip"
        );
    }
}

/// Tracks added, put in the place of others and taken out, in any order. After every step ours is the game's chip, and the game starts with it
/// and has every track.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn any_changes_give_the_same_chip() {
    built();
    let _ = packed::library();
    let mut g = open_save();
    let mut r = Rng(0x1470_0004);
    let (mut added, mut replaced, mut removed, mut read, mut most) = (0, 0, 0, 0, 0);
    for _ in 0..4 {
        let mut chip = new_save(&mut g, &mut r);
        let mut used: BTreeSet<u8> = BTreeSet::new();
        for step in 0..300 {
            let mut copy = SaveCopy::open(&chip).unwrap();
            let grow = if step < 150 { 6 } else { 2 };
            let size = 1 + r.below(MAX_GAME_PIECES);
            let t = made_up(&mut r, size, step);
            if used.is_empty() || used.len() < 60 && r.below(8) < grow {
                let place = copy.add(&t).unwrap();
                let there = g.store(used.len(), &t.pack().unwrap()).unwrap();
                assert_eq!(there, usize::from(place), "the first free place");
                assert_eq!(g.save(true).unwrap(), 0);
                used.insert(place);
                added += 1;
            } else {
                let n = r.below(used.len());
                let place = *used.iter().nth(n).unwrap();
                if r.below(2) == 0 {
                    copy.remove(place).unwrap();
                    g.delete(n).unwrap();
                    assert_eq!(g.save(false).unwrap(), 0);
                    used.remove(&place);
                    removed += 1;
                } else {
                    copy.replace(place, &t).unwrap();
                    let there = g.store(n, &t.pack().unwrap()).unwrap();
                    assert_eq!(there, usize::from(place));
                    assert_eq!(g.save(true).unwrap(), 0);
                    replaced += 1;
                }
            }
            chip = copy.finish().unwrap();
            assert!(chip == g.read_chip().0, "step {step}: another chip");
            most = most.max(used.len());

            // The game starts with our file.
            g.chip(&chip).unwrap();
            assert!(!g.load().unwrap().reset, "step {step}");
            let save = SaveFile::parse(&chip).unwrap();
            for (n, place) in used.iter().enumerate() {
                let there = g.track(n).unwrap();
                assert_eq!((there.good, there.slot), (true, usize::from(*place)));
                let game = PackedTrack::decode(&there.data).unwrap();
                assert!(
                    save.track(*place) == Ok(&game),
                    "step {step}, place {place}"
                );
                read += 1;
            }
            assert!(chip == g.read_chip().0, "the game repairs nothing");
        }
    }
    eprintln!("{added} added, {replaced} replaced, {removed} removed, {read} read by the game");
    assert_eq!(added + replaced + removed, 1200);
    assert!(most == 60 && removed > 200 && replaced > 200, "{most}");
}
