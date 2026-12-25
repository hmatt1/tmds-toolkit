//! The builder's rules with the game's own blocks: the cells of every built-in track and of random ones are those that `place` gives
//! them, which is compared with the game's code itself (tmds-oracle). Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test build_corpus -- --include-ignored`. Without `TMDS_ROM` they fail, never pass.

mod common;

use std::sync::OnceLock;

use common::Rng;
use tmds_core::build::{Block, Cannot, Layout, MAX_BLOCKS, Rules, WORTH_A_WORD, fullest};
use tmds_core::pieces::{Environment, Piece, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::{
    Grid, PieceRow, PlaceOptions, Placement, Track, TrackLibrary, TrackSource, place,
};
use tmds_core::vfs::Vfs;

struct Game {
    library: TrackLibrary,
    tracks: Vec<Track>,
}

fn game() -> &'static Game {
    static G: OnceLock<Game> = OnceLock::new();
    G.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|p| !p.is_empty());
        let path = path.expect("TMDS_ROM is not set: see docs/development.md");
        let bytes = std::fs::read(path).expect("the ROM can be read");
        let rom = Rom::open(&bytes).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
        let load = |s: &TrackSource| library.load(&vfs, s, PlaceOptions::default());
        let tracks = TrackSource::with_track_table()
            .iter()
            .map(|s| load(s).unwrap_or_else(|e| panic!("{}: {e}", s.name())))
            .collect();
        Game { library, tracks }
    })
}

/// The layout as the race places a custom track.
fn placed(l: &Layout) -> Placement {
    let library = &game().library;
    let table = l.to_track(1, false).unwrap().table("built", None).unwrap();
    let options = PlaceOptions::default();
    place(
        "built",
        &table,
        &library.catalog,
        &library.code,
        options,
        &|_| false,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// Every cell of the layout against the placed track's grid. How many are filled.
fn same_cells(what: &str, l: &Layout, t: &Placement) -> usize {
    let cells = Rules::new(&game().library.catalog).cells(l).unwrap();
    // The placed track has no gaps, and its pieces remember which one of the list they are.
    let order: Vec<usize> = l.blocks().map(|(place, _)| place).collect();
    let mut filled = 0;
    for x in 0..20u8 {
        for y in 0..20u8 {
            for z in 0..20u8 {
                let there = t.grid.get(x.into(), y.into(), z.into()).unwrap();
                let there =
                    (there != Grid::EMPTY).then(|| order[t.pieces[usize::from(there)].file_index]);
                assert_eq!(cells.get([x, y, z]), there, "{what}: cell {x}, {y}, {z}");
                filled += usize::from(there.is_some());
            }
        }
    }
    filled
}

fn blocks(t: &Track) -> Vec<Block> {
    let pieces = t.table.pieces.iter();
    let block = |p: &PieceRow| Block {
        id: p.id,
        cell: p.cell,
        turn: p.rotation,
        own: None,
    };
    pieces.map(block).collect()
}

/// Every built-in track can be opened in the builder: its blocks fill the cells they have in a race, and all but two could be put there
/// by hand.
#[test]
#[ignore = "needs TMDS_ROM"]
fn built_in_tracks_fill_the_cells_of_a_race() {
    let rules = Rules::new(&game().library.catalog);
    let (mut count, mut filled, mut most) = (0, 0, 0);
    let mut refused = Vec::new();
    for t in &game().tracks {
        let env = t.placement.environment;
        let name = t.source.name();
        let all = blocks(t);
        for b in &all {
            if let Err(why) = rules.can_stand(env, *b) {
                refused.push((name.clone(), b.id, why));
            }
        }
        let l = Layout::from_blocks(env, &all).unwrap();
        filled += same_cells(&name, &l, &placed(&l));
        count += all.len();
        most = most.max(all.len());
    }
    println!("{count} blocks, at most {most}, {filled} cells; refused: {refused:?}");
    assert_eq!(game().tracks.len(), 123);
    // The game's designers did not use its editor: two blocks stand on the ground that it only lets one put above it. So a track may
    // have what the hand can't do.
    let two = [("sta/medium/1", 128), ("pla/practice/0", 63)];
    let two = two.map(|(name, id)| (name.to_owned(), id, Cannot::OnlyRaised));
    assert_eq!(refused, two);
}

/// Random building: whatever comes of it, no block is in another one, and the race sees the same cells.
#[test]
#[ignore = "needs TMDS_ROM"]
fn random_building_leaves_no_block_in_another() {
    let rules = Rules::new(&game().library.catalog);
    let mut r = Rng::new(0xB01D);
    let (mut put, mut replaced, mut refused, mut moved, mut full) = (0, 0, 0, 0, 0);
    let mut checked = 0;
    for round in 0..60 {
        let env = Environment::ALL[round % 3];
        let ids: Vec<u8> = editor_ids(env);
        let mut l = Layout::new(env);
        // Some rounds in a corner, where much is in the way of each other.
        let wide = if round % 2 == 0 { 20 } else { 6 };
        for step in 0..400 {
            let block = Block {
                id: ids[r.below(ids.len())],
                cell: [r.below(wide) as u8, r.below(20) as u8, r.below(wide) as u8],
                turn: r.below(4) as u8,
                own: None,
            };
            let there: Vec<usize> = l.blocks().map(|(p, _)| p).collect();
            let from = (r.below(4) == 0 && !there.is_empty()).then(|| there[r.below(there.len())]);
            let before = l.clone();
            match rules.place(&l, block, from) {
                Ok((new, p)) => {
                    assert_eq!(new.get(p.place), Some(block));
                    let gone = p.replaced.len() + usize::from(from.is_some());
                    assert_eq!(new.len() + gone, before.len() + 1);
                    (put, replaced) = (put + 1, replaced + p.replaced.len());
                    moved += usize::from(from.is_some());
                    l = new;
                }
                Err(why) => {
                    assert_eq!(l, before);
                    refused += 1;
                    full += usize::from(why == Cannot::Full);
                }
            }
            assert!(l.len() <= MAX_BLOCKS);
            if step % 40 == 39 {
                let t = placed(&l);
                assert_eq!(t.overlaps, [], "round {round}, step {step}");
                same_cells("random", &l, &t);
                checked += 1;
            }
        }
    }
    println!(
        "{put} put, {moved} of them moved, {replaced} replaced, {refused} refused, {full} of them full, {checked} compared"
    );
    assert!(put > 4000 && replaced > 1000 && moved > 500, "too little");
}

fn editor_ids(env: Environment) -> Vec<u8> {
    let pieces = game().library.catalog.env(env).pieces_in_walk_order();
    let editor = |p: &&Piece| p.list == PieceList::TopFolder;
    pieces.into_iter().filter(editor).map(|p| p.id).collect()
}

/// How many blocks are near the car at the fullest place of each of the game's tracks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn how_full_the_games_own_tracks_are() {
    let rules = Rules::new(&game().library.catalog);
    let mut by_count = std::collections::BTreeMap::<usize, Vec<String>>::new();
    for t in &game().tracks {
        let l = Layout::from_blocks(t.placement.environment, &blocks(t)).unwrap();
        let cells = rules.cells(&l).unwrap();
        let n = fullest(&l, &cells).map_or(0, |c| c.places.len());
        by_count.entry(n).or_default().push(t.source.name());
    }
    for (n, names) in &by_count {
        println!("{n:2}: {:3}  {}", names.len(), names.join(" "));
    }
    // The hint is for what is fuller than nearly all of them. The one track where a drive often ends so has it.
    let worth: Vec<&String> = by_count
        .range(WORTH_A_WORD..)
        .flat_map(|(_, n)| n)
        .collect();
    assert!(worth.len() <= 12, "{worth:?}");
    assert!(worth.iter().any(|n| *n == "des/hard/0"), "{worth:?}");
}
