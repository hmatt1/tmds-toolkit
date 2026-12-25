//! The game's 15 puzzles, solved at random (`docs/studio/more-tracks.md` 3). Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test puzzles -- --include-ignored`. Without `TMDS_ROM` they fail, never pass.

mod common;

use std::sync::OnceLock;

use common::Rng;
use tmds_core::build::{Block, Layout, NoSolution, NotThis, Puzzle, Rules};
use tmds_core::ghosts::TrackLayout;
use tmds_core::rom::Rom;
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

fn rom() -> &'static Rom<'static> {
    static R: OnceLock<Rom<'static>> = OnceLock::new();
    R.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|p| !p.is_empty());
        let path = path.expect("TMDS_ROM is not set: see docs/development.md");
        let bytes = std::fs::read(path).expect("the ROM can be read");
        Rom::open(Box::leak(bytes.into_boxed_slice())).expect("the supported ROM")
    })
}

fn puzzles() -> Vec<TrackSource> {
    let mut all = TrackSource::with_track_table();
    all.retain(|t| t.kind == TrackKind::Puzzle);
    assert_eq!(all.len(), 15);
    all
}

/// Builds as somebody would who tries things: puts blocks from the stock, moves and takes away their own. What the puzzle refuses is not done.
fn some_solution(p: &Puzzle, rules: &Rules<'_>, r: &mut Rng, steps: usize) -> Layout {
    let mut l = p.begin();
    for _ in 0..steps {
        let left = p.left(rules, &l).expect("a solution at every step");
        let own: Vec<usize> = l
            .blocks()
            .map(|b| b.0)
            .filter(|n| !p.is_given(*n))
            .collect();
        let what = r.below(10);
        let some = (!own.is_empty()).then(|| own[r.below(own.len())]);
        if let Some(place) = some.filter(|_| what == 0) {
            l.take(place);
            continue;
        }
        let from = some.filter(|_| what < 3);
        let id = match from.and_then(|place| l.get(place)) {
            Some(b) => b.id,
            None => {
                let there: Vec<u8> = left.iter().filter(|s| s.count > 0).map(|s| s.id).collect();
                if there.is_empty() {
                    continue;
                }
                there[r.below(there.len())]
            }
        };
        let (low, top) = rules.rows(p.environment, id).expect("a block of the game");
        let high = r.below(usize::from(top - low) + 1) as u8;
        let block = Block {
            id,
            cell: [r.below(20) as u8, low + high / 3, r.below(20) as u8],
            turn: r.below(4) as u8,
            own: None,
        };
        if rules.can_stand(p.environment, block).is_ok()
            && p.is_clear_of_given(rules, block) == Ok(true)
        {
            l = rules.place(&l, block, from).expect("it can stand there").0;
        }
    }
    l
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_puzzle_can_be_solved_at_random() {
    let vfs = Vfs::from_rom(rom()).expect("VFS");
    let library = TrackLibrary::from_rom(rom(), &vfs).expect("library");
    let rules = Rules::new(&library.catalog);
    let options = PlaceOptions::default();
    let mut r = Rng::new(0x9B1E_0001);
    let (mut most, mut all_used) = (0, 0);
    for source in puzzles() {
        let name = source.name();
        let as_given = library.load(&vfs, &source, options).expect("loads");
        let p = library.puzzle(&vfs, &source).expect("reads");
        assert_eq!((p.source, p.medals), (source, as_given.medals), "{name}");
        assert_eq!(
            (p.environment, p.time_of_day),
            (as_given.table.environment, as_given.table.time_of_day)
        );
        assert_eq!(p.left(&rules, &p.begin()), Ok(p.stock.clone()), "{name}");
        // Nothing placed is the puzzle itself.
        let nothing = library.solution(&vfs, &p, &p.begin(), options);
        assert_eq!(nothing.expect("the puzzle"), as_given, "{name}");
        for steps in [1, 12, 60, 400] {
            let l = some_solution(&p, &rules, &mut r, steps);
            let left = p.left(&rules, &l).expect("a solution");
            let own = l.len() - p.given.len();
            let sum = |all: &[tmds_core::tracks::Stock]| -> usize {
                all.iter().map(|s| usize::from(s.count)).sum()
            };
            assert_eq!(sum(&left) + own, sum(&p.stock), "{name}");
            most = most.max(l.len());
            all_used += usize::from(sum(&left) == 0);
            let t = library.solution(&vfs, &p, &l, options).expect("a track");
            assert_eq!((t.source.kind, t.medals), (TrackKind::Puzzle, p.medals));
            if own == 0 {
                assert_eq!(t.source, source);
                continue;
            }
            // Its name says which puzzle it is and which solution, and is read again.
            let print = TrackLayout::of(&t).fingerprint();
            assert_eq!(t.identity(), t.source);
            assert_eq!(t.source.puzzle(), Some(source));
            assert!(matches!(
                t.source.as_custom(),
                Some(CustomSource::Solution { layout, .. }) if layout == print
            ));
            let full = t.source.name();
            assert!(full.starts_with(&format!("{name}/")), "{full}");
            assert_eq!(TrackSource::parse_own(&full), Some(t.source));
            // By that name the puzzle is found, too.
            assert_eq!(library.puzzle(&vfs, &t.source).expect("reads"), p);
            // The given blocks are where they were, with the same start and the same checkpoints.
            let same = as_given.placement.pieces.iter().zip(&t.placement.pieces);
            assert!(same.clone().count() == p.given.len());
            for (a, b) in same {
                assert_eq!((a.id, a.position, &a.matrix), (b.id, b.position, &b.matrix));
                assert_eq!(a.checkpoint_number, b.checkpoint_number);
            }
            assert_eq!(t.placement.start, as_given.placement.start, "{name}");
            // Without the last given block it is none, and no track comes of it.
            let mut broken = l.clone();
            let last = p.given.len() - 1;
            broken.take(last);
            let refused = library.solution(&vfs, &p, &broken, options);
            assert!(matches!(
                refused,
                Err(NoSolution::NotThis(NotThis::Given(place))) if place == last
            ));
        }
    }
    println!("at most {most} blocks; {all_used} of 60 with nothing left");
    assert!(most > 60 && all_used > 5, "{most} {all_used}");
}
