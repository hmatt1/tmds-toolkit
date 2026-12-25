//! The table and the way to the road with the DS game itself: `TMDS_ROM=<rom> cargo test -p tmds-core --lib -- --include-ignored nations`.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::gbx::made_up::{GROUND, Made};
use crate::rom::Rom;
use crate::tracks::{
    TrackLibrary, TrackSource, evaluate_chunk, read as read_file, read_track_table, resolve_script,
};
use crate::vfs::Vfs;

fn rom() -> Vec<u8> {
    let path = std::env::var_os("TMDS_ROM").filter(|v| !v.is_empty());
    std::fs::read(path.expect("TMDS_ROM is not set")).expect("the ROM")
}

/// The words in a name of a block, in both games' spelling, without what only says on which road it is.
fn words(name: &str) -> BTreeSet<String> {
    let name = name
        .replace("Frnt", "Front")
        .replace("SpeedBoost", "Turbo")
        .replace("SpeedTrap", "FW")
        .replace("GTY", "YShaped")
        .replace("MultiLap", "StartFinish")
        .replace("Multilap", "StartFinish")
        .replace("Bump1", "Bump")
        .replace("CPgrass", "GrassCheckpoint")
        .replace("CP", "Checkpoint")
        .replace("BiSlopePlat", "PlatformBiSlope")
        .replace("Donut", "")
        .replace("StadiumSculpt", "Sculpt")
        .replace("Zeppelin", "Airship");
    let mut out: Vec<String> = Vec::new();
    for c in name.chars() {
        let begins = c.is_ascii_uppercase() || out.last().is_some_and(|w| w.is_empty());
        match out.last_mut() {
            Some(w) if !begins || w.len() == 1 && w.chars().all(|c| c.is_ascii_uppercase()) => {
                w.push(c)
            }
            _ => out.push(c.to_string()),
        }
    }
    let same = ["Road", "Main", "Platform", "Straight", "Grid"];
    out.into_iter()
        .filter(|w| !same.contains(&w.as_str()))
        .collect()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_table_agrees_with_the_names_in_the_game() {
    let data = rom();
    let rom = Rom::open(&data).expect("the game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let pieces = &library.catalog.env(Environment::Stadium).pieces;
    let mut other = Vec::new();
    for (name, id) in SURE.iter().chain(UNSURE).chain(SCENERY) {
        let p = pieces.get(id).unwrap_or_else(|| panic!("no block {id:#x}"));
        let names = [&p.name1, &p.name2].into_iter().flatten();
        let stems = names.map(|n| {
            let end = n.strip_suffix("Ground").or(n.strip_suffix("Air"));
            words(end.unwrap_or(n))
        });
        let stems: Vec<_> = stems.collect();
        if !stems.contains(&words(name)) {
            other.push(format!("{name} {id:#04x} {:?} {:?}", p.name1, p.name2));
        }
    }
    for line in &other {
        println!("{line}");
    }
    // The others are told by their role or their model: they are looked at by a person, and named here.
    let looked_at: BTreeSet<&str> = LOOKED_AT.iter().copied().collect();
    let left: Vec<&String> = other
        .iter()
        .filter(|l| !looked_at.contains(l.split(' ').next().unwrap_or_default()))
        .collect();
    assert_eq!(left, Vec::<&String>::new());
}

/// Both games say the same with other words.
const LOOKED_AT: &[&str] = &[
    // `GTYDiag2x2`, and on a slope `GTDiag2x2SlopeUp`.
    "RoadMainYShapedDiag2",
    "RoadMainYShapedDiag2SlopeUp",
    "RoadMainYShapedDiag2SlopeDown",
    // `SlopeCPStraight` and `TiltCPStraight`, and the same with `Mirror`.
    "RoadMainCheckpointUp",
    "RoadMainCheckpointDown",
    "RoadMainCheckpointLeft",
    "RoadMainCheckpointRight",
    // One of two: `SpeedTrapUp`, `SpeedTrapLeft`.
    "RoadMainFWSlope",
    "RoadMainFWTilt",
    // `BiSlopePlat`, which is always two rows high.
    "PlatformSlope2Straight",
    "PlatformBiSlope2Start",
    "PlatformBiSlope2End",
];

/// The Stadium tracks of the DS, written as tracks of Nations Forever: with the names, turns and cells that they would have there. `rest`: how each kind is turned here if it is not
/// turned there.
fn as_theirs(
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
    rest: impl Fn(u8) -> u8,
) -> Vec<(String, Challenge)> {
    let env = Environment::Stadium;
    let rules = Rules::new(&library.catalog);
    let sources = TrackSource::with_track_table();
    let of = |source: TrackSource| {
        let path = resolve_script(vfs, &source.name()).expect("a script");
        let table = evaluate_chunk(&path, &read_file(vfs, &path).expect("its file"));
        let table = read_track_table(&table.expect("a script"), &path).expect("a track");
        let blocks = table.pieces.iter().map(|p| {
            let block = Block {
                id: p.id,
                cell: p.cell,
                turn: p.rotation,
                own: None,
            };
            let size = rules.size(env, block).expect("a size");
            let (name, variant) = their_name(p.id).expect("in the table");
            let ground = if p.cell[1] == 0 { GROUND } else { 0 };
            let cell = [p.cell[0] + 1 - size[0], p.cell[1] + 1, p.cell[2]];
            (
                name,
                (4 + rest(p.id) - p.rotation) % 4,
                cell,
                ground | u32::from(variant),
            )
        });
        let made = Made {
            blocks: blocks.collect(),
            ..Made::default()
        };
        (path, crate::gbx::read(&made.file()).expect("reads it"))
    };
    let of_stadium = sources
        .into_iter()
        .filter(|s| s.folder_environment == Some(env));
    of_stadium.map(of).collect()
}

/// Each block of a layout as it can be compared: which, where from the first one on, and how it looks.
fn blocks_of(l: &crate::build::Layout, shift: [i32; 2]) -> Vec<Block> {
    let mut all: Vec<Block> = l.blocks().map(|(_, b)| b).collect();
    for b in &mut all {
        b.cell[0] = (i32::from(b.cell[0]) + shift[0]) as u8;
        b.cell[2] = (i32::from(b.cell[2]) + shift[1]) as u8;
    }
    all
}

/// The tracks as the DS has them, by their paths.
fn as_they_are(vfs: &Vfs<'_>) -> BTreeMap<String, crate::build::Layout> {
    let env = Environment::Stadium;
    let sources = TrackSource::with_track_table();
    let of = |source: TrackSource| {
        let path = resolve_script(vfs, &source.name()).expect("a script");
        let table = evaluate_chunk(&path, &read_file(vfs, &path).expect("its file"));
        let table = read_track_table(&table.expect("a script"), &path).expect("a track");
        let blocks = table.pieces.iter().map(|p| Block {
            id: p.id,
            cell: p.cell,
            turn: p.rotation,
            own: None,
        });
        let blocks: Vec<Block> = blocks.collect();
        let layout = crate::build::Layout::from_blocks(env, &blocks).expect("few");
        (path, layout)
    };
    let of_stadium = sources
        .into_iter()
        .filter(|s| s.folder_environment == Some(env));
    of_stadium.map(of).collect()
}

/// A track of the DS that comes in a file of the other game is the same track again, **from that one file alone**: whichever way each kind of block looks there when it is not turned. Where
/// the file doesn't tell it, that is said.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_comes_back_out_of_one_file() {
    let data = rom();
    let rom = Rom::open(&data).expect("the game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let fits = Fits::from_game(&library, &vfs, Environment::Stadium).expect("what fits");
    let here = Here {
        catalog: &library.catalog,
        fits: &fits,
    };
    let rules = Rules::new(&library.catalog);
    let real = as_they_are(&vfs);
    let cat = library.catalog.env(Environment::Stadium);
    // All, the same, looks the same, told to be unsure, wrong and not told, crowded.
    let mut sum = [0usize; 6];
    let mut starts = [0usize; 3];
    let mut wrong: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 0..5u32 {
        let rest = |id: u8| {
            ((u32::from(id) + 1).wrapping_mul(0x9E37_79B9 ^ (seed * 0x0101_0101)) >> 13) as u8 % 4
        };
        for (path, track) in as_theirs(&library, &vfs, rest) {
            let ways = ways(&track, [], here);
            let c = convert(&track, here, &ways);
            assert!(c.has_room && c.parts.len() == 1, "{path}");
            let part = &c.parts[0];
            assert!(part.has_start && part.gaps.len() <= 1, "{path}");
            assert_eq!(part.begins_after, 0);
            sum[5] += part.crowded.len();
            let is = blocks_of(&part.layout, part.corner);
            let unsure: BTreeSet<&str> = c.unsure_ways.iter().map(|(n, _)| &**n).collect();
            for (_, b) in real[&path].blocks() {
                if SCENERY.iter().any(|(_, id)| *id == b.id) {
                    continue;
                }
                sum[0] += 1;
                // The name of the two that are one there says only one of them.
                let named = |id: u8| match id {
                    0xc8 => 0xc7,
                    0xca => 0xc9,
                    id => id,
                };
                let Some(found) = is
                    .iter()
                    .find(|o| o.cell == b.cell && named(o.id) == named(b.id))
                else {
                    // Or it is crowded, or named by another cell since it is turned another way.
                    let theirs = track.blocks.iter().filter(|t| {
                        partner(&t.name, t.variant()).is_ok_and(|p| named(p.id) == named(b.id))
                    });
                    let is_told = theirs.map(|t| &*t.name).any(|n| unsure.contains(n));
                    sum[if is_told { 3 } else { 4 }] += 1;
                    if !is_told {
                        *wrong.entry(format!("{:#04x} elsewhere", b.id)).or_default() += 1;
                    }
                    continue;
                };
                let is_start = cat.roles_of(b.id).contains(&Role::Start);
                let turns = (4 + found.turn - b.turn) % 4;
                let is_told = track.blocks.iter().any(|t| {
                    partner(&t.name, t.variant()).is_ok_and(|p| named(p.id) == named(b.id))
                        && unsure.contains(&*t.name)
                });
                if is_start {
                    starts[if turns == 0 {
                        0
                    } else if is_told {
                        1
                    } else {
                        2
                    }] += 1;
                }
                let one_way = ways::works_one_way(cat, b.id);
                if turns == 0 {
                    sum[1] += 1;
                } else if !one_way
                    && fits.is_alike(
                        Block {
                            cell: b.cell,
                            ..*found
                        },
                        b,
                        &rules,
                    )
                {
                    sum[2] += 1;
                } else if is_told {
                    sum[3] += 1;
                } else {
                    sum[4] += 1;
                    *wrong
                        .entry(format!("{:#04x} by {turns}", b.id))
                        .or_default() += 1;
                }
            }
        }
    }
    // The arrow of a boost, as the game's own tracks have it.
    let mut votes = BTreeMap::new();
    let none: Turns = (0..=255).map(|id| (id, 0)).collect();
    for (_, track) in as_theirs(&library, &vfs, |_| 0) {
        ways::count_ways(&track, here, &none, &mut votes);
    }
    assert!(votes[&0x08][1] > 10 * votes[&0x08][0], "{votes:?}");
    println!(
        "all, same, alike, told to be unsure, wrong, crowded: {sum:?}; starts: {starts:?}; {wrong:?}"
    );
    let [all, same, alike, told, not_told, crowded] = sum;
    assert_eq!(
        starts,
        [115, 0, 0],
        "every start looks where the road goes on"
    );
    assert!(same + alike > all * 93 / 100 && told < all / 20, "{sum:?}");
    // On one track more ends meet with some platform blocks half round, and a few boosts and checkpoints stand against the way somebody drives.
    assert!(not_told < all / 100, "{wrong:?}");
    assert!(crowded <= 10, "{sum:?}");
    // On a slope or a bank the road tells which way a checkpoint or a boost looks, and nothing turns it round after that.
    let turned = |id: &u8| wrong.contains_key(&format!("{id:#04x} by 2"));
    let on_a_slope = [0x66, 0x67, 0x68, 0x69, 0x6f, 0x70, 0x71, 0x72];
    assert!(!on_a_slope.iter().any(turned), "{wrong:?}");
}

/// Some plain road of these tracks is made dirt, which the DS doesn't have. What is offered for it is what was there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_nearest_block_is_what_was_there() {
    let data = rom();
    let rom = Rom::open(&data).expect("the game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let fits = Fits::from_game(&library, &vfs, Environment::Stadium).expect("what fits");
    let here = Here {
        catalog: &library.catalog,
        fits: &fits,
    };
    let rules = Rules::new(&library.catalog);
    // Gaps, offered, the same block again.
    let mut sum = [0usize; 3];
    let mut other: BTreeMap<String, usize> = BTreeMap::new();
    let mut long = 0;
    for (n, (path, mut track)) in as_theirs(&library, &vfs, |id| id % 4)
        .into_iter()
        .enumerate()
    {
        let ways = ways(&track, [], here);
        let whole = convert(&track, here, &ways);
        // Every third one, and in each second track three in a row.
        let mut i = n;
        for b in &mut track.blocks {
            let is_plain = &*b.name == "StadiumRoadMain";
            i += usize::from(is_plain);
            if is_plain && if n % 2 == 0 { i % 3 == 0 } else { i % 9 < 3 } {
                b.name = "StadiumRoadDirtHill".into();
            }
        }
        let c = convert(&track, here, &ways);
        let part = &c.parts[0];
        let all = nearest(&rules, &fits, &part.layout, &part.gaps, |_| true);
        assert_eq!(all.len(), part.gaps.len());
        // Wherever something goes on when all are closed, there is a row that leads there: closed alone it gives a block in each of its places.
        let rows = super::rows(&rules, &fits, &part.layout, &part.gaps);
        for (i, row) in rows.iter().enumerate() {
            let cells: Vec<[u8; 3]> = row.iter().map(|k| part.gaps[*k].cell).collect();
            let is_meant = |g: &Gap| cells.contains(&g.cell);
            let put = nearest(&rules, &fits, &part.layout, &part.gaps, is_meant);
            let put = put.iter().flatten().count();
            let is_offered = !row.is_empty() && put == row.len();
            assert_eq!(is_offered, all[i].is_some(), "{path}: {row:?}, {put} put");
            long = long.max(row.len());
        }
        let is = blocks_of(&whole.parts[0].layout, whole.parts[0].corner);
        for (gap, block) in part.gaps.iter().zip(all) {
            sum[0] += 1;
            let Some(mut b) = block else { continue };
            sum[1] += 1;
            assert_eq!(b.cell, gap.cell);
            b.cell[0] = (i32::from(b.cell[0]) + part.corner[0]) as u8;
            b.cell[2] = (i32::from(b.cell[2]) + part.corner[1]) as u8;
            let was = is.iter().find(|o| o.cell == b.cell);
            if was.is_some_and(|w| *w == b || fits.is_alike(*w, b, &rules)) {
                sum[2] += 1;
            } else {
                *other.entry(format!("{path}: {was:?} {b:?}")).or_default() += 1;
            }
        }
    }
    println!("gaps, offered, right: {sum:?}; the longest row {long}");
    assert!(long > 1);
    for (o, _) in other.iter().take(12) {
        println!("{o}");
    }
    let [gaps, offered, right] = sum;
    assert!(
        gaps > 80 && offered + 2 > gaps && right + 4 > gaps,
        "{sum:?}"
    );
}

/// How many of these roads get to the finish, and how many of their ends meet and miss.
fn followed(
    tracks: &[(String, Challenge)],
    here: Here<'_>,
    turns: impl Fn(&Challenge) -> Turns,
) -> [u32; 4] {
    let mut out = [0; 4];
    for (path, track) in tracks {
        let c = count(track, Some((here, &turns(track))));
        // One ring stands on the ground there, which the game's own editor would not allow.
        let elsewhere: usize = c.misplaced.iter().flatten().map(|l| l.count).sum();
        assert_eq!(
            (c.fit + elsewhere, c.blocks),
            (track.blocks.len(), track.blocks.len()),
            "{path}"
        );
        assert!(
            c.left.is_empty() && c.has_start && elsewhere <= 1,
            "{path}: {c:?}"
        );
        let road = c.road.expect("a road");
        for (sum, one) in out.iter_mut().zip([
            u32::from(road.has_finish),
            road.meets,
            road.misses,
            u32::from(road.is_likely()),
        ]) {
            *sum += one;
        }
    }
    out
}

/// The DS's own tracks, written as tracks of the other game, are found again: also if each kind of block looks another way there when it is not turned, which nobody tells. That is worked
/// out of the tracks, of all together and nearly as well of each alone.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_own_races_come_back() {
    let data = rom();
    let rom = Rom::open(&data).expect("the game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let fits = Fits::from_game(&library, &vfs, Environment::Stadium).expect("what fits");
    let here = Here {
        catalog: &library.catalog,
        fits: &fits,
    };
    let plain = as_theirs(&library, &vfs, |_| 0);
    let none: Turns = (0..=255).map(|id| (id, 0)).collect();
    let is = followed(&plain, here, |_| none.clone());
    println!("with the right ways: {is:?}");
    // On the other six the blocks alone don't tell how one gets on.
    assert_eq!((plain.len(), is[0], is[3]), (31, 25, 31));
    assert!(is[1] > 40 * is[2], "nearly all ends meet: {is:?}");
    // With the wrong ones that is noticed on most of them.
    let half: Turns = (0..=255).map(|id| (id, id % 4)).collect();
    let wrong = followed(&plain, here, |_| half.clone());
    println!("with wrong ones: {wrong:?}");
    assert!(wrong[3] <= 5, "{wrong:?}");

    for seed in 0..5u32 {
        // Any way for each kind.
        let rest = |id: u8| {
            ((u32::from(id) + 1).wrapping_mul(0x9E37_79B9 ^ (seed * 0x0101_0101)) >> 13) as u8 % 4
        };
        let theirs = as_theirs(&library, &vfs, rest);
        let all = turns(theirs.iter().map(|(_, t)| t), here);
        let together = followed(&theirs, here, |_| all.clone());
        let alone = followed(&theirs, here, |t| turns([t], here));
        println!("{seed}: together {together:?}, each alone {alone:?}");
        assert!(
            together[1] + 30 > is[1] && together[0] >= 24,
            "{together:?}"
        );
        assert!(alone[1] + 60 > is[1], "{alone:?}");
    }
}
