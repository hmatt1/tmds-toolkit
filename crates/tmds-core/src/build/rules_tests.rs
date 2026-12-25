//! The rules on made-up blocks. The game's own are in `tests/build_corpus.rs`, its code in tmds-oracle's `build_vs_game.rs`.

use std::collections::BTreeMap;

use super::*;
use crate::pieces::{CodeTables, EnvCatalog, PieceList, RoleSets, Shape, Trigger};

/// One cell, both forms.
pub const ROAD: u8 = 1;
/// 2 x 1 x 3 cells, only on the ground.
pub const WIDE: u8 = 2;
/// Two rows high, only above the ground.
pub const HIGH: u8 = 3;
/// One cell, both forms, with pillars.
pub const BRIDGE: u8 = 5;
/// The corners of 3 x 1 x 3 cells, both forms.
const CORNERS: u8 = 6;

const STA: Environment = Environment::Stadium;
const RAL: Environment = Environment::Rally;

pub fn catalog() -> Catalog {
    let shape = |id, size, grid: Vec<u8>| Shape {
        id,
        size,
        unk_0b: u8::from(grid.contains(&0)),
        grid_address: 0,
        grid,
    };
    let piece = |id, shape_id, ground: bool, raised: bool, pillars: bool| Piece {
        id,
        shape_id,
        cost: 1,
        env_cost: 1,
        name1: ground.then(|| "Ground".to_owned()),
        name2: raised.then(|| "Raised".to_owned()),
        list: PieceList::TopFolder,
        walk_index: 0,
        tp_name: None,
        combo_parts: pillars.then_some([0x80, 0x81, 0x82, 0x83]),
        ground_offset: [0; 3],
        raised_offset: [0; 3],
        direction: [0; 3],
        trigger: Trigger::default(),
        marker_entries: 0,
    };
    let blocks = [
        piece(ROAD, 0, true, true, false),
        piece(WIDE, 1, true, false, false),
        piece(HIGH, 2, false, true, false),
        piece(BRIDGE, 0, true, true, true),
        piece(CORNERS, 3, true, true, false),
        piece(RALLY_PILLAR_STOP_ID, 0, true, true, true),
        piece(RALLY_FIRST_ID, 2, true, true, true),
    ];
    let env = |env| EnvCatalog {
        env,
        pieces: blocks.iter().map(|p| (p.id, p.clone())).collect(),
        folders: Vec::new(),
        shape_names: BTreeMap::new(),
        unreached_tp: Vec::new(),
        shop: Vec::new(),
        roles: RoleSets::default(),
    };
    Catalog {
        code: CodeTables {
            shapes: vec![
                shape(0, [1, 1, 1], vec![1]),
                shape(1, [2, 1, 3], vec![1; 6]),
                shape(2, [1, 2, 1], vec![1; 2]),
                shape(3, [3, 1, 3], vec![1, 0, 1, 0, 0, 0, 1, 0, 1]),
            ],
            roles: std::array::from_fn(|_| RoleSets::default()),
            model_offsets: Vec::new(),
        },
        envs: Environment::ALL.map(env).to_vec(),
    }
}

pub fn at(id: u8, cell: [u8; 3], turn: u8) -> Block {
    Block {
        id,
        cell,
        turn,
        own: None,
    }
}

/// Puts blocks one after the other, each of which has to go in without taking anything away.
fn built(rules: &Rules<'_>, env: Environment, blocks: &[Block]) -> Layout {
    blocks.iter().fold(Layout::new(env), |l, b| {
        let (new, placed) = rules.place(&l, *b, None).expect("it can stand there");
        assert_eq!(placed.replaced, [], "{b:?}");
        new
    })
}

fn places(p: &Placed) -> Vec<usize> {
    p.replaced.iter().map(|(place, _)| *place).collect()
}

#[test]
fn a_block_stays_inside_however_it_is_turned() {
    let c = catalog();
    let r = Rules::new(&c);
    // 2 wide and 3 deep: from its cell to lower x and higher z.
    let ok = |x, z, turn| r.can_stand(STA, at(WIDE, [x, 0, z], turn));
    for turn in [0, 2] {
        assert_eq!(ok(1, 0, turn), Ok(()));
        assert_eq!(ok(0, 0, turn), Err(Cannot::Outside));
        assert_eq!(ok(19, 17, turn), Ok(()));
        assert_eq!(ok(19, 18, turn), Err(Cannot::Outside));
        assert_eq!(ok(20, 0, turn), Err(Cannot::Outside));
    }
    for turn in [1, 3] {
        assert_eq!(ok(2, 18, turn), Ok(()));
        assert_eq!(ok(1, 18, turn), Err(Cannot::Outside));
        assert_eq!(ok(2, 19, turn), Err(Cannot::Outside));
    }
    assert_eq!(ok(5, 5, 4), Err(Cannot::Turn(4)));
    assert_eq!(ok(5, 255, 0), Err(Cannot::Outside));
    let unknown = r.can_stand(STA, at(99, [0; 3], 0));
    assert_eq!(unknown, Err(Cannot::Unknown(99)));
}

#[test]
fn a_block_keeps_to_its_rows() {
    let c = catalog();
    let r = Rules::new(&c);
    let ok = |id, y| r.can_stand(STA, at(id, [5, y, 5], 0));
    assert_eq!((ok(ROAD, 0), ok(ROAD, 19)), (Ok(()), Ok(())));
    assert_eq!(ok(ROAD, 20), Err(Cannot::TooHigh(19)));
    assert_eq!(ok(WIDE, 1), Err(Cannot::OnlyGround));
    assert_eq!(ok(HIGH, 0), Err(Cannot::OnlyRaised));
    assert_eq!((ok(HIGH, 1), ok(HIGH, 18)), (Ok(()), Ok(())));
    assert_eq!(ok(HIGH, 19), Err(Cannot::TooHigh(18)));
    assert_eq!(ok(BRIDGE, 15), Ok(()));
    assert_eq!(ok(BRIDGE, 16), Err(Cannot::TooHigh(15)));
}

#[test]
fn a_block_replaces_what_it_covers() {
    let c = catalog();
    let r = Rules::new(&c);
    let l = built(
        &r,
        STA,
        &[
            at(ROAD, [4, 0, 5], 0),
            at(ROAD, [9, 0, 9], 0),
            at(ROAD, [5, 0, 7], 0),
        ],
    );
    let before = l.clone();
    let (new, p) = r.place(&l, at(WIDE, [5, 0, 5], 0), None).unwrap();
    assert_eq!(places(&p), [0, 2]);
    assert_eq!(p.place, 0, "the first free place");
    assert_eq!(new.len(), 2);
    assert_eq!(new.get(1), l.get(1));
    assert_eq!(l, before, "the old one is untouched: that is undo");

    // It fills no cell between its corners.
    let (new, p) = r.place(&l, at(CORNERS, [5, 0, 5], 0), None).unwrap();
    assert_eq!(places(&p), [2]);
    assert_eq!(new.len(), 3);
}

#[test]
fn pillars_fill_what_is_below() {
    let c = catalog();
    let r = Rules::new(&c);
    let l = built(&r, STA, &[at(ROAD, [5, 1, 5], 0), at(ROAD, [5, 6, 5], 0)]);
    // Coming down on something, and something that comes later.
    let (l, p) = r.place(&l, at(BRIDGE, [5, 3, 5], 0), None).unwrap();
    assert_eq!(places(&p), [0]);
    let cells = r.cells(&l).unwrap();
    for (y, place) in [(0, 0), (1, 0), (2, 0), (3, 0), (6, 1)] {
        assert_eq!(cells.get([5, y, 5]), Some(place), "row {y}");
    }
    assert_eq!((cells.get([5, 4, 5]), cells.get([4, 0, 5])), (None, None));
    assert_eq!(cells.get([20, 0, 0]), None);
    let (l, p) = r.place(&l, at(ROAD, [5, 0, 5], 0), None).unwrap();
    assert_eq!(places(&p), [0], "a pillar was there");
    assert_eq!(l.len(), 2);
    // A road without pillars leaves room.
    built(&r, STA, &[at(ROAD, [5, 3, 5], 0), at(ROAD, [5, 0, 5], 0)]);
}

#[test]
fn a_moved_block_is_not_in_its_own_way() {
    let c = catalog();
    let r = Rules::new(&c);
    let l = built(
        &r,
        STA,
        &[
            at(WIDE, [5, 0, 5], 0),
            at(ROAD, [6, 0, 6], 0),
            at(ROAD, [9, 0, 9], 0),
        ],
    );
    let (new, p) = r.place(&l, at(WIDE, [6, 0, 5], 0), Some(0)).unwrap();
    assert_eq!((p.place, places(&p)), (0, vec![1]));
    assert_eq!(new.len(), 2);
    // Turned where it stands.
    let (new, p) = r.place(&l, at(WIDE, [5, 0, 5], 1), Some(0)).unwrap();
    assert_eq!((p.place, places(&p)), (0, vec![]));
    assert_eq!(new.get(0), Some(at(WIDE, [5, 0, 5], 1)));
    // Back where it was: the same track, so the ghosts of it are its own again.
    let (back, _) = r.place(&new, at(WIDE, [5, 0, 5], 0), Some(0)).unwrap();
    assert_eq!(back, l);
}

#[test]
fn a_full_track_still_takes_a_block_for_another() {
    let c = catalog();
    let r = Rules::new(&c);
    let mut all: Vec<Block> = (0..MAX_BLOCKS as u8)
        .map(|i| at(ROAD, [i % 20, 0, i / 20], 0))
        .collect();
    let l = Layout::from_blocks(STA, &all).unwrap();
    let new = at(ROAD, [0, 5, 19], 0);
    assert_eq!(r.place(&l, new, None), Err(Cannot::Full));
    let (_, p) = r.place(&l, at(BRIDGE, [3, 0, 0], 0), None).unwrap();
    assert_eq!((p.place, places(&p)), (3, vec![3]));
    let (moved, p) = r.place(&l, new, Some(7)).unwrap();
    assert_eq!((p.place, moved.len()), (7, MAX_BLOCKS));
    all[7] = new;
    assert_eq!(moved, Layout::from_blocks(STA, &all).unwrap());
}

#[test]
fn a_45_stands_on_a_57_in_rally() {
    let c = catalog();
    let r = Rules::new(&c);
    // Two rows high, from row 3 on pillars of its own.
    let base = at(RALLY_FIRST_ID, [5, 3, 5], 0);
    let top = at(RALLY_PILLAR_STOP_ID, [5, 9, 5], 0);
    let l = built(&r, RAL, &[base, top]);
    let cells = r.cells(&l).unwrap();
    let column: Vec<_> = (0..11).map(|y| cells.get([5, y, 5])).collect();
    let (a, b) = (Some(0), Some(1));
    assert_eq!(column, [a, a, a, a, a, b, b, b, b, b, None]);
    // Elsewhere it is a block like any other: its pillars go down to the ground.
    let first = built(&r, STA, &[base]);
    let (_, p) = r.place(&first, top, None).unwrap();
    assert_eq!(places(&p), [0]);
    // Without the 57 the pillars go on to the ground, and are in the way there.
    let (new, p) = r.place(&l, at(ROAD, [5, 3, 5], 0), None).unwrap();
    assert_eq!((places(&p), new.len()), (vec![0, 1], 1));
}

#[test]
fn a_track_from_a_stranger_names_its_bad_block() {
    let c = catalog();
    let r = Rules::new(&c);
    for (bad, why) in [
        (at(ROAD, [20, 0, 0], 0), Cannot::Outside),
        (at(WIDE, [0, 0, 0], 0), Cannot::Outside),
        (at(HIGH, [0, 19, 0], 0), Cannot::Outside),
        (at(ROAD, [255; 3], 0), Cannot::Outside),
        (at(77, [0; 3], 0), Cannot::Unknown(77)),
        (at(ROAD, [0; 3], 9), Cannot::Turn(9)),
    ] {
        let l = Layout::from_blocks(STA, &[at(ROAD, [1, 0, 1], 0), bad]).unwrap();
        assert_eq!(r.cells(&l), Err((1, why)), "{bad:?}");
        let any = at(ROAD, [9, 0, 9], 0);
        assert_eq!(r.place(&l, any, None), Err(why));
    }
}
