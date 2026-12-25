//! Finding, packing and putting together on made-up blocks. With the game's own tracks: `tests/shared_corpus.rs`.

use super::super::rules::tests::{ROAD, WIDE, at, catalog};
use super::*;

const STA: Environment = Environment::Stadium;

fn layout(blocks: &[Block]) -> Layout {
    Layout::from_blocks(STA, blocks).expect("not too many")
}

fn track(name: &str, blocks: &[Block]) -> GameTrack {
    GameTrack {
        source: TrackSource::parse(name).expect("a track of the game"),
        layout: layout(blocks),
    }
}

/// A bent road of 18 blocks near the corner, with two wide blocks beside it.
fn bend() -> Vec<Block> {
    let along = (0..8).map(|z| at(ROAD, [5, 0, z], 0));
    let across = (0..8).map(|x| at(ROAD, [6 + x, 0, 7], 1));
    let wide = [at(WIDE, [3, 0, 0], 0), at(WIDE, [10, 0, 2], 1)];
    along.chain(across).chain(wide).collect()
}

fn game() -> Vec<GameTrack> {
    let steps = (0..12)
        .map(|n| at(ROAD, [n, 0, 19 - n], 2))
        .collect::<Vec<_>>();
    vec![track("sta/easy/0", &bend()), track("sta/easy/1", &steps)]
}

/// The same track again, however it was written down.
fn there_and_back(l: &Layout, games: &[GameTrack]) -> (Found, Shared) {
    let c = catalog();
    let rules = Rules::new(&c);
    let found = find(&rules, l, games, None, None);
    let packed = pack(l, &found);
    let again = unpack(&rules, &packed, games).expect("whole");
    assert!(again.has_same_blocks(l));
    (found, packed)
}

/// Every turn and some moves: a block of 2 x 3 cells has its own cell in another corner each time.
#[test]
fn a_copy_that_was_moved_and_turned_is_found() {
    let (c, games) = (catalog(), game());
    let rules = Rules::new(&c);
    for rotation in 0..4 {
        for (dx, dz) in [(0, 0), (1, 0), (2, 3)] {
            let corner = [[0, 0], [0, 19], [19, 19], [19, 0]][usize::from(rotation)];
            let way = [[1, 1], [1, -1], [-1, -1], [-1, 1]][usize::from(rotation)];
            let moved = [corner[0] + way[0] * dx, 0, corner[1] + way[1] * dz];
            let shift = Shift { rotation, moved };
            let copy: Option<Vec<Block>> = bend()
                .into_iter()
                .map(|b| shifted(&rules, STA, b, shift))
                .collect();
            let copy = copy.unwrap_or_else(|| panic!("{shift:?} is inside"));
            let mut more = copy.clone();
            more.insert(4, at(ROAD, [15, 5, 15], 0));
            let (found, packed) = there_and_back(&layout(&more), &games);
            assert_eq!(found.changed, Some(1), "{shift:?}");
            assert_eq!(packed.from.len(), 1);
            assert_eq!(packed.from[0].shift, shift);
            assert_eq!(packed.rows.len(), 3, "a run, one's own, a run");
        }
    }
}

/// Halves that were moved apart are found one after the other, and the same half put down twice is found twice.
#[test]
fn halves_are_found_in_rounds() {
    let games = game();
    let (first, second): (Vec<Block>, Vec<Block>) = bend().into_iter().partition(|b| b.turn == 0);
    let up = |b: &Block| Block {
        cell: [b.cell[0], b.cell[1] + 3, b.cell[2]],
        ..*b
    };
    let apart: Vec<Block> = first.iter().copied().chain(second.iter().map(up)).collect();
    let (found, _) = there_and_back(&layout(&apart), &games);
    assert_eq!(found.parts.len(), 2);
    assert!(found.parts.iter().all(|(p, _)| p.track == games[0].source));
    let twice: Vec<Block> = first.iter().copied().chain(first.iter().map(up)).collect();
    let (found, packed) = there_and_back(&layout(&twice), &games);
    // The wide block of the half is not the next one in the game's order.
    assert_eq!((found.parts.len(), packed.rows.len()), (2, 4));
}

#[test]
fn ones_own_track_is_ones_own() {
    let own: Vec<Block> = (0..20)
        .map(|n| at(ROAD, [n, n % 7, (n * 3) % 20], n % 4))
        .collect();
    let (found, packed) = there_and_back(&layout(&own), &game());
    assert_eq!(
        found,
        Found {
            parts: Vec::new(),
            changed: None
        }
    );
    assert_eq!(packed.rows.len(), 20);
    let few = layout(&bend()[..7]);
    let (found, _) = there_and_back(&few, &game());
    assert_eq!(found.parts, []);
}

/// What is wrong is said, and nothing is put right.
#[test]
fn nothing_in_a_shared_track_is_trusted() {
    let (c, games) = (catalog(), game());
    let rules = Rules::new(&c);
    let part = |name: &str, moved, rotation| Part {
        track: TrackSource::parse(name).expect("a name"),
        shift: Shift { rotation, moved },
    };
    let run = |of, first, len| Row::Run { of, first, len };
    let own = Row::Own(at(ROAD, [1, 0, 1], 0));
    let whole = part("sta/easy/0", [0; 3], 0);
    let of = |from: Vec<Part>, rows: Vec<Row>| {
        let shared = Shared {
            environment: STA,
            from,
            rows,
        };
        unpack(&rules, &shared, &games)
    };
    assert_eq!(
        of(vec![whole.clone()], vec![run(0, 0, 18)]),
        Ok(layout(&bend()))
    );
    let name = || "sta/easy/0".to_owned();
    let bad = [
        (
            part("sta/easy/2", [0; 3], 0),
            vec![own],
            NotWhole::NoTrack("sta/easy/2".into()),
        ),
        (part("sta/easy/0", [0; 3], 4), vec![own], NotWhole::Turn(4)),
        (whole.clone(), vec![run(1, 0, 1)], NotWhole::NoPart),
        (
            whole.clone(),
            vec![run(0, 0, 0)],
            NotWhole::NoSuchBlocks(name()),
        ),
        (
            whole.clone(),
            vec![run(0, 17, 2)],
            NotWhole::NoSuchBlocks(name()),
        ),
        (
            whole.clone(),
            vec![run(0, usize::MAX, 2)],
            NotWhole::NoSuchBlocks(name()),
        ),
        (whole.clone(), vec![run(0, 0, 18); 8], NotWhole::TooMany),
        (whole.clone(), vec![own; 127], NotWhole::TooMany),
        (
            part("sta/easy/0", [-9, 0, 0], 0),
            vec![run(0, 0, 18)],
            NotWhole::Outside(name()),
        ),
        (
            part("sta/easy/0", [i8::MIN; 3], 3),
            vec![run(0, 0, 18)],
            NotWhole::Outside(name()),
        ),
        (
            part("sta/easy/0", [i8::MAX; 3], 1),
            vec![run(0, 0, 18)],
            NotWhole::Outside(name()),
        ),
    ];
    for (from, rows, why) in bad {
        assert_eq!(of(vec![from], rows), Err(why));
    }
    let other = Shared {
        environment: Environment::Desert,
        from: vec![whole],
        rows: vec![run(0, 0, 1)],
    };
    assert_eq!(
        unpack(&rules, &other, &games),
        Err(NotWhole::Elsewhere(name()))
    );
}
