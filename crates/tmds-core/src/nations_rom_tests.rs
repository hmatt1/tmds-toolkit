//! The table and the way to the road with the DS game itself: `TMDS_ROM=<rom> cargo test -p tmds-core --lib -- --include-ignored nations`.

use std::collections::BTreeSet;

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
    let name = |id: u8| {
        if let Some((variant, _)) = PLAIN_ROAD.iter().find(|(_, i)| *i == id) {
            return ("StadiumRoadMain".to_owned(), *variant);
        }
        let id = [(0xc8, 0xc7), (0xca, 0xc9)]
            .iter()
            .find(|p| p.0 == id)
            .map_or(id, |p| p.1);
        let mut all = SURE.iter().chain(UNSURE).chain(SCENERY);
        let found = all.find(|(_, i)| *i == id);
        (format!("Stadium{}", found.expect("in the table").0), 0)
    };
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
            let (name, variant) = name(p.id);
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
