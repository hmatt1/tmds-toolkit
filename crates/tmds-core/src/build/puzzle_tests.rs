//! A made-up puzzle on made-up blocks. The game's 15 are in `tests/puzzles.rs`, its code in tmds-oracle.

use super::super::rules::tests::{BRIDGE, HIGH, ROAD, WIDE, at, catalog};
use super::*;

const STA: Environment = Environment::Stadium;

/// A road at each end, a bridge between them with its pillars, and three kinds to build with.
fn puzzle() -> Puzzle {
    let source = TrackSource::parse("puz/easy/0").expect("a puzzle");
    let of = |id, count, slot| Stock { id, count, slot };
    Puzzle {
        source,
        environment: STA,
        time_of_day: TimeOfDay::Day,
        given: vec![
            at(ROAD, [2, 0, 2], 0),
            at(BRIDGE, [5, 4, 5], 1),
            at(ROAD, [9, 0, 9], 0),
        ],
        stock: vec![of(ROAD, 2, 0), of(BRIDGE, 1, 1), of(WIDE, 1, 2)],
        medals: Medals::None,
    }
}

fn with(p: &Puzzle, own: &[Block]) -> Layout {
    let all = [&p.given[..], own].concat();
    Layout::from_blocks(p.environment, &all).expect("few enough")
}

#[test]
fn what_is_left_is_the_stock_less_ones_own() {
    let c = catalog();
    let (r, p) = (Rules::new(&c), puzzle());
    let left = |own: &[Block]| {
        let left = p.left(&r, &with(&p, own)).expect("a solution");
        left.iter().map(|s| s.count).collect::<Vec<_>>()
    };
    assert_eq!(p.left(&r, &p.begin()), Ok(p.stock.clone()));
    let (a, b) = (at(ROAD, [3, 0, 2], 0), at(ROAD, [4, 0, 2], 3));
    assert_eq!(left(&[a]), [1, 1, 1]);
    assert_eq!(left(&[a, b, at(WIDE, [12, 0, 3], 0)]), [0, 1, 0]);
    // With a gap where one was taken away, and the next one in it.
    let mut l = with(&p, &[a, b]);
    l.take(3);
    assert_eq!(p.left(&r, &l).expect("a solution")[0].count, 1);
    assert_eq!(l.put(at(BRIDGE, [12, 7, 12], 0)), Some(3));
    let left = p.left(&r, &l).expect("a solution");
    assert_eq!((left[0].count, left[1].count), (1, 0));
    assert!((0..3).all(|place| p.is_given(place)) && !p.is_given(3));
}

/// Every given block has to be there, where it was and turned as it was, and before all others.
#[test]
fn the_given_blocks_stay() {
    let c = catalog();
    let (r, p) = (Rules::new(&c), puzzle());
    for i in 0..p.given.len() {
        let mut without = p.begin();
        without.take(i);
        assert_eq!(p.left(&r, &without), Err(NotThis::Given(i)));
        // One of one's own that is just the same elsewhere is none of the puzzle's.
        let mut l = without.clone();
        let mut moved = p.given[i];
        moved.cell[0] += 1;
        assert_eq!(l.put(moved), Some(i));
        assert_eq!(p.left(&r, &l), Err(NotThis::Given(i)));
        let mut l = without.clone();
        let mut turned = p.given[i];
        turned.turn = (turned.turn + 1) % 4;
        l.put(turned);
        assert_eq!(p.left(&r, &l), Err(NotThis::Given(i)));
        let mut l = without;
        l.put(p.given[i]);
        assert_eq!(p.left(&r, &l), Ok(p.stock.clone()), "put back");
    }
    // In another order the checkpoints would have other numbers.
    let mut other = p.given.clone();
    other.swap(0, 2);
    let other = Layout::from_blocks(STA, &other).expect("three");
    assert_eq!(p.left(&r, &other), Err(NotThis::Given(0)));
    let elsewhere = Layout::from_blocks(Environment::Desert, &p.given).expect("three");
    assert_eq!(p.left(&r, &elsewhere), Err(NotThis::Environment));
}

#[test]
fn no_more_than_it_gives() {
    let c = catalog();
    let (r, p) = (Rules::new(&c), puzzle());
    for s in &p.stock {
        // One too many of each kind, all of them apart.
        let own = (0..=s.count).map(|i| at(s.id, [3 + 3 * i, 0, 15], 0));
        let own: Vec<Block> = own.collect();
        let l = with(&p, &own);
        assert_eq!(p.left(&r, &l), Err(NotThis::TooMany(s.id)));
        let l = with(&p, &own[1..]);
        assert!(p.left(&r, &l).is_ok(), "{}", s.id);
    }
    let l = with(&p, &[at(HIGH, [12, 3, 12], 0)]);
    assert_eq!(p.left(&r, &l), Err(NotThis::NotInStock(HIGH)));
    let l = with(&p, &[at(77, [12, 3, 12], 0)]);
    assert_eq!(p.left(&r, &l), Err(NotThis::NotInStock(77)));
}

/// Neither on a given block nor in its pillars, nor with one's own pillars through it. A block without pillars may be above one.
#[test]
fn nothing_stands_on_a_given_block() {
    let c = catalog();
    let (r, p) = (Rules::new(&c), puzzle());
    for (block, is_clear) in [
        (at(ROAD, [2, 0, 2], 0), false),
        (at(ROAD, [2, 1, 2], 0), true),
        (at(BRIDGE, [2, 6, 2], 0), false),
        (at(BRIDGE, [3, 6, 2], 0), true),
        // The bridge and its pillars.
        (at(ROAD, [5, 4, 5], 0), false),
        (at(ROAD, [5, 2, 5], 0), false),
        (at(ROAD, [5, 0, 5], 0), false),
        (at(ROAD, [5, 5, 5], 0), true),
        (at(WIDE, [6, 0, 4], 0), false),
    ] {
        assert_eq!(p.is_clear_of_given(&r, block), Ok(is_clear), "{block:?}");
        let left = p.left(&r, &with(&p, &[block]));
        match is_clear {
            true => assert!(left.is_ok(), "{block:?}: {left:?}"),
            false => assert_eq!(left, Err(NotThis::OnGiven(3)), "{block:?}"),
        }
    }
    let outside = at(ROAD, [20, 0, 0], 0);
    assert_eq!(p.is_clear_of_given(&r, outside), Err(Cannot::Outside));
}

/// Out of a file from elsewhere: what nobody could have built.
#[test]
fn what_the_editor_never_makes_is_no_solution() {
    let c = catalog();
    let (r, p) = (Rules::new(&c), puzzle());
    let twice = [at(ROAD, [12, 0, 12], 0), at(ROAD, [12, 0, 12], 1)];
    let l = with(&p, &twice);
    assert_eq!(p.left(&r, &l), Err(NotThis::InEachOther(4)));
    // In the pillars of the other one, whichever comes first.
    let mut both = [at(BRIDGE, [12, 6, 12], 0), at(ROAD, [12, 2, 12], 0)];
    for _ in 0..2 {
        let l = with(&p, &both);
        assert_eq!(p.left(&r, &l), Err(NotThis::InEachOther(4)));
        both.reverse();
    }
    for (block, why) in [
        (at(WIDE, [12, 1, 12], 0), Cannot::OnlyGround),
        (at(ROAD, [255, 0, 0], 0), Cannot::Outside),
        (at(ROAD, [12, 0, 12], 7), Cannot::Turn(7)),
    ] {
        let l = with(&p, &[block]);
        let want = NotThis::CannotStand { place: 3, why };
        assert_eq!(p.left(&r, &l), Err(want));
    }
}
