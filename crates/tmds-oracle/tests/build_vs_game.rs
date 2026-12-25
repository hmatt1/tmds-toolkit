//! L2 for M21: the track builder's rules (`tmds_core::build`) against the game's own track editor, host-built from the decompilation:
//! `TrackEditor::placeNewPiece` and `commitMove`, and the functions of `EditorGrid` they call.
//!
//! Random building with the ROM's blocks. After every step both have the same blocks **in the same slots**, which decides checkpoint
//! numbers, and the same block in every cell. Two differences are meant (`docs/studio/track-builder.md` 5.2, 6):
//!
//! - Rally's 45 and 57 in one column: ours is as raced, while the editor's grid is kept by hand and loses sight of a 57; and it lets a
//!   45 into a 57 or its pillars, where ours replaces the 57. Rounds with both blocks count the differences.
//! - Undo: ours is the layout from before, the game puts blocks back into whatever slot is free. So the blocks are compared, not their
//!   slots.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and without `TMDS_ROM`.

mod common;
#[path = "common/packed.rs"]
mod packed;

use packed::{Rng, built, library, open_tracks, random_info, setup};
use tmds_core::build::{Block, Layout, MAX_BLOCKS, Rules};
use tmds_core::custom::PackedTrack;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::tracks::{PlaceOptions, place};
use tmds_oracle::tracks::{EditorStep, GameEditor, TrackGame};

/// The blocks the editor offers.
fn offered(env: Environment) -> Vec<u8> {
    let pieces = library().catalog.env(env).pieces_in_walk_order();
    let offered = pieces.iter().filter(|p| p.list == PieceList::TopFolder);
    offered.map(|p| p.id).collect()
}

fn row(b: Block) -> [u8; 5] {
    let [x, y, z] = b.cell;
    [b.id, b.turn, x, y, z]
}

/// The game's editor with these blocks. Packing takes the race's own run, so the editor's begins after it.
fn open(g: &mut TrackGame<'_>, l: &Layout, r: &mut Rng) {
    let env = l.environment();
    let editor = setup(env.index() as i32, 1, 6);
    g.begin(editor).unwrap();
    let rows: Vec<[u8; 5]> = l.blocks().map(|(_, b)| row(b)).collect();
    let info = random_info(r, env);
    let (bytes, _) = g.pack_pieces(&rows, &info, false).unwrap();
    g.begin(editor).unwrap();
    g.open_editor(&bytes).unwrap();
}

/// Whether the blocks are in the same slots, and whether each cell has the same block.
fn same(l: &Layout, there: &GameEditor) -> (bool, bool) {
    let slots = (0..127).all(|slot: usize| {
        let ours = slot.checked_sub(1).and_then(|place| l.get(place));
        ours.map(row) == there.slots[slot]
    });
    let cells = Rules::new(&library().catalog).cells(l).unwrap();
    let mut grid = Vec::with_capacity(8000);
    for y in 0..20 {
        for x in 0..20 {
            for z in 0..20 {
                grid.push(cells.get([x, y, z]).map_or(0, |place| place as u8 + 1));
            }
        }
    }
    (slots, grid == there.grid)
}

/// Whether a 45 and a 57, both one cell wide, are in the same column.
fn has_45_and_57(blocks: impl Iterator<Item = [u8; 5]>) -> bool {
    let all: Vec<[u8; 5]> = blocks.collect();
    let columns = |id| {
        let of = all.iter().filter(move |b| b[0] == id);
        of.map(|b| [b[2], b[4]])
    };
    columns(45).any(|c| columns(57).any(|d| d == c))
}

fn sorted(rows: impl Iterator<Item = [u8; 5]>) -> Vec<[u8; 5]> {
    let mut all: Vec<_> = rows.collect();
    all.sort_unstable();
    all
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Count {
    placed: usize,
    moved: usize,
    removed: usize,
    replaced: usize,
    refused: usize,
    full: usize,
    undone: usize,
    redone: usize,
    /// Rounds with 45 and 57: steps after which they differed.
    differed: usize,
    /// Of those, with the same blocks in the same slots.
    only_cells: usize,
}

/// One round of building in both. `strict`: any difference fails.
fn round(
    g: &mut TrackGame<'_>,
    r: &mut Rng,
    env: Environment,
    ids: &[u8],
    wide: usize,
    strict: bool,
) -> Count {
    let rules = Rules::new(&library().catalog);
    let mut n = Count::default();
    let mut now = Layout::new(env);
    open(g, &now, r);
    // Our undo steps, and how many entries of the game's 35 they take.
    let mut before: Vec<Layout> = Vec::new();
    let mut entries = 0;
    for step in 0..500 {
        let what = format!("{} step {step}", env.name());
        let there: Vec<usize> = now.blocks().map(|(place, _)| place).collect();
        let some = (!there.is_empty()).then(|| there[r.below(there.len())]);
        let old = now.clone();
        // Few are taken away, so that rounds in a wide grid get full.
        let kind = r.below(20);
        let from = some.filter(|_| kind < 4);
        let (ours, game, cost) = if let Some(place) = some.filter(|_| kind == 4) {
            let mut new = now.clone();
            new.take(place);
            n.removed += 1;
            let done = g.edit(EditorStep::Remove(place + 1)).unwrap();
            (Some(new), done, 1)
        } else {
            let id = from
                .and_then(|p| now.get(p))
                .map_or_else(|| ids[r.below(ids.len())], |b| b.id);
            // The editor's buttons keep a block in its rows; beside the grid it may well be.
            let (low, top) = rules.rows(env, id).unwrap();
            let high = low as usize + r.below(usize::from(top - low) + 1);
            let y = if r.below(2) == 0 {
                usize::from(low)
            } else {
                high
            };
            let block = Block {
                id,
                cell: [r.below(wide) as u8, y as u8, r.below(wide) as u8],
                turn: r.below(4) as u8,
                own: None,
            };
            // A full track takes no new block in the game, not even for another one (ours does).
            let full = now.len() == MAX_BLOCKS && from.is_none();
            assert_eq!(g.editor().unwrap().full, now.len() == MAX_BLOCKS, "{what}");
            let ours = rules.place(&now, block, from).ok().filter(|_| !full);
            n.full += usize::from(full);
            let [_, turn, x, y, z] = row(block);
            let done = g.edit(match from {
                Some(place) => EditorStep::Move(place + 1, [turn, x, y, z]),
                None => EditorStep::Place(row(block)),
            });
            let count = if from.is_some() {
                &mut n.moved
            } else {
                &mut n.placed
            };
            *count += usize::from(ours.is_some());
            n.refused += usize::from(ours.is_none() && !full);
            let gone = ours.as_ref().map_or(0, |(_, p)| p.replaced.len());
            n.replaced += gone;
            let cost = 1 + gone + usize::from(from.is_some());
            (ours.map(|(l, _)| l), done.unwrap(), cost)
        };
        let after = g.editor().unwrap();
        let did = ours.is_some();
        now = ours.unwrap_or(now);
        let (slots, cells) = same(&now, &after);
        if strict {
            assert_eq!(did, game, "{what}: whether it can stand there");
            assert!(slots, "{what}: the blocks and their slots");
            assert!(cells, "{what}: the cells");
        } else if (did, slots, cells) != (game, true, true) {
            let rows = |l: &Layout| l.blocks().map(|(_, b)| row(b)).collect::<Vec<_>>();
            let game = after.slots.iter().flatten().copied().collect();
            let known = [rows(&old), rows(&now), game];
            assert!(
                known.into_iter().any(|all| has_45_and_57(all.into_iter())),
                "{what}: a difference of another kind"
            );
            n.differed += 1;
            n.only_cells += usize::from(slots);
            // Both go on from ours.
            now = Layout::from_blocks(env, &now.blocks().map(|(_, b)| b).collect::<Vec<_>>())
                .unwrap();
            open(g, &now, r);
            (before, entries) = (Vec::new(), 0);
            continue;
        }
        if did {
            before.push(old);
            entries += cost;
        }
        // Back a few steps and forth again, as long as the game remembers them all.
        if entries > 24 {
            let steps = if entries < 34 {
                r.below(before.len() + 1)
            } else {
                0
            };
            let newest = now.clone();
            if strict {
                let blocks = |l: &Layout| sorted(l.blocks().map(|(_, b)| row(b)));
                let game =
                    |g: &mut TrackGame<'_>| sorted(g.editor().unwrap().slots.into_iter().flatten());
                for back in 0..steps {
                    assert!(g.edit(EditorStep::Undo).unwrap());
                    let ours = &before[before.len() - 1 - back];
                    assert_eq!(game(g), blocks(ours), "{what}: {back} steps back");
                }
                for forth in (0..steps).rev() {
                    assert!(g.edit(EditorStep::Redo).unwrap());
                    let ours = before.get(before.len() - forth).unwrap_or(&newest);
                    assert_eq!(game(g), blocks(ours), "{what}: {forth} steps left");
                }
                n.undone += steps;
                n.redone += steps;
            }
            // The game's slots can be others by now: both begin again with ours.
            let all: Vec<Block> = now.blocks().map(|(_, b)| b).collect();
            now = Layout::from_blocks(env, &all).unwrap();
            open(g, &now, r);
            (before, entries) = (Vec::new(), 0);
        }
    }
    n
}

fn sum(all: &[Count]) -> Count {
    all.iter().fold(Count::default(), |a, b| Count {
        placed: a.placed + b.placed,
        moved: a.moved + b.moved,
        removed: a.removed + b.removed,
        replaced: a.replaced + b.replaced,
        refused: a.refused + b.refused,
        full: a.full + b.full,
        undone: a.undone + b.undone,
        redone: a.redone + b.redone,
        differed: a.differed + b.differed,
        only_cells: a.only_cells + b.only_cells,
    })
}

/// Placing, moving, taking away, undo and redo: the same blocks in the same slots and cells after every step.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn building_is_the_same_as_in_the_games_editor() {
    built();
    library();
    let mut g = open_tracks();
    let mut r = Rng(0xB01D_0001);
    for env in Environment::ALL {
        let mut ids = offered(env);
        if env == Environment::Rally {
            ids.retain(|id| *id != 45);
        }
        // In a corner much is in the way; in the whole grid it gets full; with the smallest blocks too.
        let small: Vec<u8> = ids
            .iter()
            .copied()
            .filter(|id| {
                let l = Layout::from_blocks(
                    env,
                    &[Block {
                        id: *id,
                        cell: [9, 1, 9],
                        turn: 0,
                        own: None,
                    }],
                )
                .unwrap();
                Rules::new(&library().catalog).cells(&l).is_ok_and(|c| {
                    let mut all = (0..20).flat_map(|y| (0..20).map(move |x| [x, y, 9]));
                    all.all(|cell| c.get(cell).is_none() || cell[0] == 9)
                })
            })
            .collect();
        let mut all = Vec::new();
        for i in 0..18 {
            let (ids, wide) = match i % 3 {
                0 => (&ids, 7),
                1 => (&ids, 20),
                _ => (&small, 20),
            };
            all.push(round(&mut g, &mut r, env, ids, wide, true));
        }
        let n = sum(&all);
        println!("{}: {n:?}", env.name());
        assert!(n.placed > 3000 && n.moved > 400 && n.removed > 200, "{n:?}");
        assert!(
            n.replaced > 1000 && n.refused > 200 && n.undone > 300,
            "{n:?}"
        );
        assert!(n.full > 0, "{n:?}");
    }
}

/// With 45 and 57 the editor's grid can differ from ours. It is counted, and nothing else may differ.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn a_45_and_a_57_are_the_one_known_difference() {
    built();
    library();
    let mut g = open_tracks();
    let mut r = Rng(0xB01D_0002);
    let mut all = Vec::new();
    for _ in 0..12 {
        all.push(round(
            &mut g,
            &mut r,
            Environment::Rally,
            &[45, 57, 45, 57, 1, 2],
            4,
            false,
        ));
    }
    let n = sum(&all);
    println!("Rally with 45 and 57: {n:?}");
    assert!(n.placed > 2000, "{n:?}");
    // Without a 57 the 45 is a block like any other.
    let ids: Vec<u8> = offered(Environment::Rally)
        .into_iter()
        .filter(|id| *id != 57)
        .collect();
    for _ in 0..6 {
        round(&mut g, &mut r, Environment::Rally, &ids, 7, true);
    }
}

/// **A built track fits a real save:** packed by the game's own `trackLoaderPack`, it is read by ours with the same blocks in the same order, and
/// loaded by the game's race and by its editor, whose placing is ours.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn a_built_track_fits_a_real_save() {
    built();
    library();
    let mut g = open_tracks();
    let mut r = Rng(0xB01D_0004);
    let (mut count, mut most, mut alike) = (0, 0, 0);
    for round in 0..45 {
        let env = Environment::ALL[round % 3];
        let rules = Rules::new(&library().catalog);
        let ids = offered(env);
        let mut l = Layout::new(env);
        let steps = [3, 20, 80, 700][round % 4];
        for _ in 0..steps {
            let id = ids[r.below(ids.len())];
            let (low, top) = rules.rows(env, id).unwrap();
            let y = usize::from(low) + r.below(usize::from(top - low) + 1) / 3;
            let cell = [r.below(20) as u8, y as u8, r.below(20) as u8];
            let turn = r.below(4) as u8;
            if let Ok((new, _)) = rules.place(
                &l,
                Block {
                    id,
                    cell,
                    turn,
                    own: None,
                },
                None,
            ) {
                l = new;
            }
            if l.len() > 3 && r.below(6) == 0 {
                let there: Vec<usize> = l.blocks().map(|(p, _)| p).collect();
                l.take(there[r.below(there.len())]);
            }
        }
        let rows: Vec<[u8; 5]> = l.blocks().map(|(_, b)| row(b)).collect();
        most = most.max(rows.len());
        let mut info = random_info(&mut r, env);
        (info.lap_count, info.is_platform) = (3, 0);
        g.begin(setup(env.index() as i32, 1, 6)).unwrap();
        // As the editor saves it: through its own grid, which puts every 57 of Rally first.
        let (bytes, _) = g.pack_pieces(&rows, &info, true).unwrap();
        let packed = PackedTrack::decode(&bytes).expect("a packed track");
        assert_eq!(packed.problems(), []);
        let in_order = Layout::from_blocks(env, &l.blocks().map(|(_, b)| b).collect::<Vec<_>>());
        let ours = in_order.unwrap();
        let read: Vec<[u8; 5]> = packed
            .pieces
            .iter()
            .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
            .collect();
        assert_eq!(read, ours.blocks().map(|(_, b)| row(b)).collect::<Vec<_>>());
        let table = ours
            .to_track(3, false)
            .unwrap()
            .table("built", None)
            .unwrap();
        let options = PlaceOptions::default();
        let placed = place(
            "built",
            &table,
            &library().catalog,
            &library().code,
            options,
            &|_| false,
        )
        .unwrap();
        for (mode, in_editor) in [(1, false), (6, true)] {
            g.begin(setup(env.index() as i32, 1, mode)).unwrap();
            if in_editor {
                g.load_custom_editor(&bytes).unwrap();
            } else {
                g.load_custom(&bytes).unwrap();
            }
            let there = g.pieces().unwrap();
            assert_eq!(there.len(), placed.pieces.len(), "round {round}");
            for (a, b) in there.iter().zip(&placed.pieces) {
                assert_eq!((a.id, a.position), (i32::from(b.id), b.position));
                // Which copy of its shape it has: the one thing that the game could run out of.
                if !in_editor {
                    assert_eq!(a.dup_index, i32::from(b.dup.index));
                }
            }
        }
        alike = alike.max(placed.max_dup_index());
        count += 1;
    }
    println!(
        "{count} tracks of at most {most} blocks; copies of a shape side by side: up to {alike}"
    );
    assert_eq!(most, MAX_BLOCKS);
}

/// The highest row of every block.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_block_goes_as_high_as_in_the_game() {
    built();
    library();
    let mut g = open_tracks();
    let mut r = Rng(0xB01D_0003);
    let rules = Rules::new(&library().catalog);
    let mut count = 0;
    for env in Environment::ALL {
        open(&mut g, &Layout::new(env), &mut r);
        for id in offered(env) {
            let (_, top) = rules.rows(env, id).unwrap();
            assert_eq!(
                g.top_row(id).unwrap(),
                i32::from(top),
                "{} {id}",
                env.name()
            );
            count += 1;
        }
    }
    assert_eq!(count, 314);
}
