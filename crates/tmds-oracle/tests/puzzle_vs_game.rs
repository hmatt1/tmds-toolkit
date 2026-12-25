//! L2 for *Build the missing blocks* (`docs/studio/more-tracks.md` 3): the rules for a puzzle's given blocks and its stock (`tmds_core::build::Puzzle`)
//! against the game's own track editor in puzzle mode, host-built from the decompilation.
//!
//! All 15 puzzles, solved at random: putting, moving, turning, taking away, *clear all*, undo and redo. After every step both have the same
//! blocks in the same slots, the same block in every cell, and the same number of each block left. At the end of a round the game takes its
//! blocks for a test drive, and ours is the track of [`TrackLibrary::solution`].
//!
//! The game counts its stock by itself (`editorUiOnPiecePlaced`, `editorUiOnPieceRemoved`), at every step. Ours is the stock less what is there.
//!
//! What is meant to differ: after *clear all* the game has nothing to undo, ours has; and undo puts blocks into other slots there
//! (`build_vs_game.rs`), so both go on from the game's.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and without `TMDS_ROM`.

mod common;
#[path = "common/packed.rs"]
mod packed;
#[path = "common/placement.rs"]
mod placement;

use packed::{Rng, built, library, open_tracks, vfs};
use placement::{Compared, same_placement};
use tmds_core::build::{Block, Layout, Puzzle, Rules};
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_oracle::tracks::{EditorStep, GameEditor, Setup, TrackGame};

/// The entries that the game remembers at most (`editorGridPushUndo` drops the oldest at 35).
const REMEMBERED: usize = 34;

/// A step that can be taken back: the layout before it, the game's entries for it, and how many of them it still has.
struct Step {
    before: Layout,
    cost: usize,
    left: usize,
}

/// The steps before now. The game drops entries one by one, for good, and does not mind if half a step is gone.
#[derive(Default)]
struct Back(Vec<Step>);

impl Back {
    fn push(&mut self, before: Layout, cost: usize) {
        let left = cost;
        self.0.push(Step { before, cost, left });
        let all: usize = self.0.iter().map(|s| s.left).sum();
        for _ in REMEMBERED..all {
            let oldest = self.0.iter_mut().find(|s| s.left > 0);
            oldest.expect("more than none").left -= 1;
        }
    }

    /// How many steps the game can take back in full.
    fn whole(&self) -> usize {
        let whole = self.0.iter().rev().take_while(|s| s.left == s.cost);
        whole.count()
    }
}

fn row(b: Block) -> [u8; 5] {
    let [x, y, z] = b.cell;
    [b.id, b.turn, x, y, z]
}

fn open(g: &mut TrackGame<'_>, p: &Puzzle) {
    let difficulty = p.source.difficulty.expect("a puzzle has one");
    let setup = Setup {
        mode: 7,
        difficulty: i32::from(difficulty.index()),
        track_number: i32::from(p.source.number),
        environment: p.environment.index() as i32,
        time_of_day: i32::from(p.time_of_day.index()),
        random: 0,
    };
    g.begin(setup).unwrap();
    g.open_puzzle().unwrap();
}

fn blocks(rows: impl Iterator<Item = [u8; 5]>) -> Vec<[u8; 5]> {
    let mut all: Vec<_> = rows.collect();
    all.sort_unstable();
    all
}

fn ours(l: &Layout) -> Vec<[u8; 5]> {
    blocks(l.blocks().map(|(_, b)| row(b)))
}

fn games(e: &GameEditor) -> Vec<[u8; 5]> {
    blocks(e.slots.iter().flatten().copied())
}

/// The same layout with its blocks where the game has them after undo.
fn in_the_games_slots(l: &Layout, e: &GameEditor) -> Layout {
    let filler = l.blocks().next().expect("a puzzle has blocks").1;
    let last = e.slots.iter().rposition(Option::is_some).unwrap_or(0);
    let mut new = Layout::new(l.environment());
    for slot in &e.slots[1..=last] {
        let block = slot.map(|[id, turn, x, y, z]| Block {
            id,
            cell: [x, y, z],
            turn,
            own: None,
        });
        new.put(block.unwrap_or(filler)).expect("few enough");
    }
    for (place, slot) in e.slots[1..=last].iter().enumerate() {
        if slot.is_none() {
            new.take(place);
        }
    }
    new
}

/// The blocks and their slots, the block in each cell, and what is left of each kind.
fn same(what: &str, g: &mut TrackGame<'_>, p: &Puzzle, l: &Layout) {
    let there = g.editor().unwrap();
    for slot in 0..127_usize {
        let block = slot.checked_sub(1).and_then(|place| l.get(place));
        assert_eq!(block.map(row), there.slots[slot], "{what}: slot {slot}");
    }
    let rules = Rules::new(&library().catalog);
    let cells = rules.cells(l).unwrap();
    let mut at = there.grid.iter();
    for y in 0..20 {
        for x in 0..20 {
            for z in 0..20 {
                let slot = cells.get([x, y, z]).map_or(0, |place| place as u8 + 1);
                assert_eq!(Some(&slot), at.next(), "{what}: cell {x} {y} {z}");
            }
        }
    }
    same_stock(what, g, p, l);
    assert!(!there.full, "{what}: no puzzle fills the grid");
}

fn same_stock(what: &str, g: &mut TrackGame<'_>, p: &Puzzle, l: &Layout) {
    let left = p.left(&Rules::new(&library().catalog), l);
    let left = left.unwrap_or_else(|why| panic!("{what}: the game has built it, but {why}"));
    let left = left.iter().map(|s| (s.slot, s.id, s.count));
    let left: Vec<_> = left.map(|(s, id, n)| [s, id, n].map(i32::from)).collect();
    let game = g.stock().unwrap();
    let game: Vec<_> = (game.iter().map(|s| [s.slot as i32, s.id, s.stock])).collect();
    assert_eq!(left, game, "{what}: slot, block, how many are left");
}

#[derive(Debug, Default)]
struct Count {
    put: usize,
    moved: usize,
    turned: usize,
    taken: usize,
    replaced: usize,
    cleared: usize,
    undone: usize,
    redone: usize,
    /// It would have stood on a given block or in its pillars, and could stand there otherwise.
    on_given: usize,
    /// It sticks out.
    refused: usize,
    /// The hand went for a given block.
    kept: usize,
    /// Nothing of that kind was left.
    used_up: usize,
    /// Steps after which nothing at all was left.
    all_used: usize,
}

/// A block of one's own, somewhere. Mostly close to the given ones, where it is in their way or in that of their pillars.
fn somewhere(r: &mut Rng, p: &Puzzle, id: u8) -> Block {
    let rules = Rules::new(&library().catalog);
    let (low, top) = rules.rows(p.environment, id).unwrap();
    let mut cell = [r.below(20) as i32, 0, r.below(20) as i32];
    let high = i32::from(low) + r.below(usize::from(top - low) + 1) as i32;
    cell[1] = high;
    if r.below(3) > 0 {
        let near = p.given[r.below(p.given.len())].cell.map(i32::from);
        let how = r.below(3);
        let mut off = |n: i32| r.below(2 * n as usize + 1) as i32 - n;
        cell = match how {
            0 => [near[0] + off(3), near[1] + off(2), near[2] + off(3)],
            1 => [near[0] + off(1), near[1], near[2] + off(1)],
            // Above it, from where pillars may go down.
            _ => [near[0] + off(1), high.max(near[1]), near[2] + off(1)],
        };
    }
    let [x, y, z] = cell;
    Block {
        id,
        // The editor's buttons keep a block in its rows; beside the grid it may well be.
        cell: [
            x.clamp(0, 19) as u8,
            y.clamp(low.into(), top.into()) as u8,
            z.clamp(0, 19) as u8,
        ],
        turn: r.below(4) as u8,
        own: None,
    }
}

/// One round in both. The layout at its end.
fn round(g: &mut TrackGame<'_>, r: &mut Rng, p: &Puzzle, steps: usize, n: &mut Count) -> Layout {
    let rules = Rules::new(&library().catalog);
    let name = p.source.name();
    open(g, p);
    let mut now = p.begin();
    same(&format!("{name}, as given"), g, p, &now);
    // The layouts before the steps that can be taken back, and after those that were, with the game's entries for each.
    let (mut back, mut forth): (Back, Vec<(Layout, usize)>) = Default::default();
    for step in 0..steps {
        let what = format!("{name} step {step}");
        let own: Vec<usize> = now.blocks().map(|b| b.0).collect();
        let (given, own) = own.split_at(p.given.len());
        assert!(given.iter().enumerate().all(|(i, place)| i == *place));
        let some = (!own.is_empty()).then(|| own[r.below(own.len())]);
        let kind = r.below(200);
        if kind < 24 {
            // Back and forth, by random steps, and on from there.
            let steps = r.below(back.whole() + 1);
            for _ in 0..steps {
                let Step { before, cost, .. } = back.0.pop().expect("counted");
                forth.push((std::mem::replace(&mut now, before), cost));
                assert!(g.edit(EditorStep::Undo).unwrap(), "{what}: undo");
                let there = g.editor().unwrap();
                assert_eq!(ours(&now), games(&there), "{what}: undo");
                same_stock(&what, g, p, &now);
            }
            n.undone += steps;
            let steps = r.below(forth.len() + 1);
            for _ in 0..steps {
                let (after, cost) = forth.pop().expect("counted");
                back.push(std::mem::replace(&mut now, after), cost);
                assert!(g.edit(EditorStep::Redo).unwrap(), "{what}: redo");
                let there = g.editor().unwrap();
                assert_eq!(ours(&now), games(&there), "{what}: redo");
                same_stock(&what, g, p, &now);
            }
            n.redone += steps;
            now = in_the_games_slots(&now, &g.editor().unwrap());
            same(&what, g, p, &now);
            continue;
        }
        if kind == 24 {
            assert!(g.edit(EditorStep::Clear).unwrap());
            now = p.begin();
            n.cleared += 1;
            same(&format!("{what}: clear all"), g, p, &now);
            // Here the game has forgotten everything. Ours goes one step back, which is meant.
            assert!(!g.edit(EditorStep::Undo).unwrap(), "{what}");
            assert!(!g.edit(EditorStep::Redo).unwrap(), "{what}");
            (back, forth) = Default::default();
            continue;
        }
        if kind < 30 {
            // The hand on a given block: the game does not take hold of it.
            let place = given[r.below(given.len())];
            let [_, turn, x, y, z] = row(p.given[place]);
            let done = match r.below(2) {
                0 => g.edit(EditorStep::Remove(place + 1)),
                _ => g.edit(EditorStep::Move(place + 1, [(turn + 1) % 4, x, y, z])),
            };
            assert_eq!(done.unwrap(), !p.is_given(place), "{what}: a given block");
            n.kept += 1;
            same(&what, g, p, &now);
            continue;
        }
        if let Some(place) = some.filter(|_| kind < 45) {
            let mut new = now.clone();
            new.take(place);
            assert!(!p.is_given(place) && g.edit(EditorStep::Remove(place + 1)).unwrap());
            n.taken += 1;
            back.push(std::mem::replace(&mut now, new), 1);
            forth.clear();
            same(&what, g, p, &now);
            continue;
        }
        let from = some.filter(|_| kind < 90);
        let there = from.and_then(|place| now.get(place));
        let left = p.left(&rules, &now).expect("a solution at every step");
        let (block, is_turn) = match there {
            Some(b) if kind < 60 => {
                let turn = (b.turn + 1 + r.below(3) as u8) % 4;
                (Block { turn, ..b }, true)
            }
            Some(b) => (somewhere(r, p, b.id), false),
            None => {
                let s = &left[r.below(left.len())];
                if s.count == 0 {
                    // The bar's button gives none then (`editorUiUpdate`: `folder->stock[idx] == 0`). That line alone is read, not run.
                    n.used_up += 1;
                    continue;
                }
                (somewhere(r, p, s.id), false)
            }
        };
        let clear = p.is_clear_of_given(&rules, block);
        let placed = rules.place(&now, block, from);
        n.refused += usize::from(placed.is_err());
        n.on_given += usize::from(placed.is_ok() && clear == Ok(false));
        let placed = placed.ok().filter(|_| clear == Ok(true));
        let [_, turn, x, y, z] = row(block);
        let done = g.edit(match from {
            Some(place) => EditorStep::Move(place + 1, [turn, x, y, z]),
            None => EditorStep::Place(row(block)),
        });
        let done = done.unwrap();
        assert_eq!(placed.is_some(), done, "{what}: {block:?} from {from:?}");
        if let Some((new, placed)) = placed {
            assert!(placed.replaced.iter().all(|(place, _)| !p.is_given(*place)));
            n.replaced += placed.replaced.len();
            *match (from, is_turn) {
                (None, _) => &mut n.put,
                (_, true) => &mut n.turned,
                _ => &mut n.moved,
            } += 1;
            let cost = 1 + placed.replaced.len() + usize::from(from.is_some());
            back.push(std::mem::replace(&mut now, new), cost);
            forth.clear();
        }
        same(&what, g, p, &now);
        let left = p.left(&rules, &now).expect("a solution");
        n.all_used += usize::from(left.iter().all(|s| s.count == 0));
    }
    now
}

fn puzzles(library: &TrackLibrary) -> Vec<Puzzle> {
    let all = TrackSource::with_track_table().into_iter();
    let all = all.filter(|t| t.kind == TrackKind::Puzzle);
    all.map(|t| library.puzzle(vfs(), &t).expect("reads"))
        .collect()
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn solving_a_puzzle_is_the_same_as_in_the_game() {
    built();
    let library = library();
    let mut g = open_tracks();
    let mut r = Rng(0x9B1E_0002);
    let all = puzzles(library);
    assert_eq!(all.len(), 15);
    let mut driven = Compared::default();
    let mut sum = Count::default();
    for p in &all {
        let mut n = Count::default();
        // Nothing placed, a little, and as much as goes.
        for steps in [0, 10, 40, 150, 1000, 1000, 1000, 2000] {
            let l = round(&mut g, &mut r, p, steps, &mut n);
            let what = format!("{}, {steps} steps, driven", p.source.name());
            let ours = library.solution(vfs(), p, &l, PlaceOptions::default());
            let ours = ours.unwrap_or_else(|e| panic!("{what}: {e}"));
            g.drive().unwrap();
            g.restart().unwrap();
            same_placement(&what, &g, &ours.placement, &mut driven);
            let (there, start) = (g.start().unwrap(), ours.start.expect("a start"));
            assert_eq!(there.respawn_position, start.point.point, "{what}");
            assert_eq!(there.respawn_direction, start.point.direction, "{what}");
            assert_eq!(there.matrix, start.matrix.m, "{what}");
        }
        println!("{}: {n:?}", p.source.name());
        assert!(n.put > 100 && n.moved > 50 && n.turned > 20, "{n:?}");
        assert!(n.taken > 50 && n.undone > 100 && n.redone > 50, "{n:?}");
        assert!(n.on_given > 50 && n.kept > 20 && n.cleared > 0, "{n:?}");
        for (a, b) in [
            (&mut sum.put, n.put),
            (&mut sum.moved, n.moved),
            (&mut sum.turned, n.turned),
            (&mut sum.taken, n.taken),
            (&mut sum.replaced, n.replaced),
            (&mut sum.cleared, n.cleared),
            (&mut sum.undone, n.undone),
            (&mut sum.redone, n.redone),
            (&mut sum.on_given, n.on_given),
            (&mut sum.refused, n.refused),
            (&mut sum.kept, n.kept),
            (&mut sum.used_up, n.used_up),
            (&mut sum.all_used, n.all_used),
        ] {
            *a += b;
        }
    }
    println!("all: {sum:?}\ndriven: {driven:?}");
    assert!(sum.replaced > 500 && sum.used_up > 500, "{sum:?}");
    assert!(sum.all_used > 0, "{sum:?}");
    assert_eq!(driven.tracks, 15 * 8);
}
