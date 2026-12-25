//! What of a track is the game's, with all of its tracks (`docs/studio/track-builder.md` 4.6).

use std::time::Instant;

use tmds_core::build::shared::{Found, GameTrack, find, pack, unpack};
use tmds_core::build::{Block, Layout, MAX_BLOCKS, Rules};
use tmds_core::pieces::Catalog;
use tmds_core::rom::Rom;
use tmds_core::tracks::{TrackKind, TrackSource};
use tmds_core::vfs::Vfs;

/// The same numbers each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }
}

/// Moves a block that stays inside.
fn moved(rules: &Rules<'_>, layout: &Layout, b: Block, by: [i32; 3]) -> Option<Block> {
    let mut cell = [0; 3];
    for i in 0..3 {
        cell[i] = u8::try_from(i32::from(b.cell[i]) + by[i]).ok()?;
    }
    let there = Block { cell, ..b };
    rules.footprint(layout.environment(), there).ok()?;
    Some(there)
}

/// So many blocks go out as one's own.
fn owned(layout: &Layout, found: &Found) -> usize {
    layout.len()
        - found
            .parts
            .iter()
            .map(|(_, same)| same.len())
            .sum::<usize>()
}

/// With so many blocks more, high above all others: the first of its own kinds that can stand there.
fn with_more(rules: &Rules<'_>, layout: &Layout, more: usize) -> Layout {
    let env = layout.environment();
    let mut all: Vec<Block> = layout.blocks().map(|(_, b)| b).collect();
    let of = |id| {
        move |n: usize| Block {
            id,
            cell: [(n * 3 % 19) as u8, 19, (n / 6 * 3) as u8],
            turn: 0,
            own: None,
        }
    };
    let fits = |id: &u8| (0..more).all(|n| rules.footprint(env, of(*id)(n)).is_ok());
    let id = (0..=u8::MAX).find(fits).expect("a small block");
    all.extend((0..more).map(of(id)));
    Layout::from_blocks(env, &all).expect("few")
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_track_of_the_game_is_told() {
    let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let catalog = Catalog::from_rom(&rom, &vfs).expect("its blocks");
    let rules = Rules::new(&catalog);
    let begun = Instant::now();
    let games = GameTrack::all(&vfs).expect("its tracks");
    println!("reading {} tracks: {:?}", games.len(), begun.elapsed());
    assert_eq!(games.len(), 123);
    let back = |l: &Layout| {
        let found = find(&rules, l, &games, None, None);
        let again = unpack(&rules, &pack(l, &found), &games).expect("whole");
        assert!(again.has_same_blocks(l));
        found
    };

    let (mut unchanged, mut halves, mut second) = (0, 0, 0);
    let (mut small, mut puzzles, mut roomy) = (0, 0, 0);
    let mut left_of_three = Vec::new();
    let mut chance = Chance(7);
    let mut slowest = std::time::Duration::ZERO;
    for g in &games {
        let all: Vec<Block> = g.layout.blocks().map(|(_, b)| b).collect();
        let of =
            |blocks: &[Block]| Layout::from_blocks(g.layout.environment(), blocks).expect("few");
        let begun = Instant::now();
        let found = back(&g.layout);
        slowest = slowest.max(begun.elapsed());
        // Every one, also the three puzzles with 2, 4 and 6 blocks: all of it is the game's.
        let name = g.source.name();
        assert_eq!(found.changed, Some(0), "{name}");
        assert_eq!(owned(&g.layout, &found), 0, "{name}");
        unchanged += 1;
        small += usize::from(all.len() < 8);
        // One with a block taken away, whichever, is known by what it was begun from. That changes nothing for any other.
        for gone in (0..all.len()).filter(|_| (3..8).contains(&all.len())) {
            let mut less = all.clone();
            less.remove(gone);
            let less = of(&less);
            let found = find(&rules, &less, &games, None, Some(g.source));
            assert_eq!(
                (found.changed, owned(&less, &found)),
                (Some(1), 0),
                "{name}"
            );
            let other = TrackSource::parse("sta/easy/0");
            assert_eq!(find(&rules, &less, &games, None, other).parts, [], "{name}");
        }
        if all.len() >= 8 {
            let hinted = find(&rules, &g.layout, &games, None, Some(g.source));
            assert_eq!(hinted, found, "{name}");
        }
        // With four blocks more it still is, where there is room for them.
        if all.len() + 4 <= MAX_BLOCKS {
            let more = with_more(&rules, &g.layout, 4);
            let found = back(&more);
            let of = (found.changed, owned(&more, &found));
            assert_eq!(of, (Some(4), 4), "{name}");
            roomy += 1;
        }
        // In a solution the given blocks are the game's, whatever is built around them.
        if g.source.kind == TrackKind::Puzzle {
            puzzles += 1;
            let solved = with_more(&rules, &g.layout, 20);
            let found = find(&rules, &solved, &games, Some(g.source), None);
            let (part, same) = &found.parts[0];
            assert_eq!((part.track, same.len()), (g.source, all.len()), "{name}");
            assert_eq!((part.shift.rotation, part.shift.moved), (0, [0; 3]));
            let packed = pack(&solved, &found);
            assert!(
                unpack(&rules, &packed, &games)
                    .expect("whole")
                    .has_same_blocks(&solved)
            );
        }
        // Cut in two, with the second half one row higher.
        if all.len() < 32 {
            continue;
        }
        halves += 1;
        let up = |b: &Block| moved(&rules, &g.layout, *b, [0, 1, 0]).unwrap_or(*b);
        let (a, b) = all.split_at(all.len() / 2);
        let cut: Vec<Block> = a.iter().copied().chain(b.iter().map(up)).collect();
        let found = back(&of(&cut));
        let had: usize = found.parts.iter().map(|(_, same)| same.len()).sum();
        second += usize::from(found.parts.len() >= 2 && all.len() - had < 8);
        // Cut into three by chance, each moved by another height.
        let cuts: Vec<Block> = all
            .iter()
            .map(|b| {
                let by = i32::try_from(chance.below(3)).expect("small");
                moved(&rules, &g.layout, *b, [0, by, 0]).unwrap_or(*b)
            })
            .collect();
        let found = back(&of(&cuts));
        let had: usize = found.parts.iter().map(|(_, same)| same.len()).sum();
        left_of_three.push(all.len() - had);
    }
    left_of_three.sort_unstable();
    println!(
        "{unchanged} found whole; of {halves} cut in two {second} found with fewer than 8 left; {roomy} with four blocks more"
    );
    println!("every block raised by 0, 1 or 2 by chance, blocks not found: {left_of_three:?}");
    println!("the slowest: {slowest:?}");
    assert_eq!((unchanged, small, puzzles), (123, 3, 15));
    assert_eq!((roomy, halves, second), (121, 101, 101));
    assert!(left_of_three.iter().all(|n| *n <= 15));
}
