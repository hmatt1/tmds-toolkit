//! On a road that is made up, with kerbs and a post beside it: nothing of the game.

use super::*;
use crate::hzc::{Parts, write};

const M: i32 = 4096;

/// Across the road: how far aside, how high.
const ACROSS: [(i32, i32); 6] = [
    (-61_440, 0),
    (-57_344, 4300),
    (-53_000, 0),
    (53_000, 0),
    (57_344, 4300),
    (61_440, 0),
];

/// Along x, a little further than its cell as the game's are, in two halves; each face is two triangles.
fn road() -> (Vec<[i32; 3]>, Vec<[u16; 3]>, Vec<i16>) {
    let along = [-16 * M - 660, 3 * M, 16 * M + 660];
    let mut corners: Vec<[i32; 3]> = Vec::new();
    for x in along {
        corners.extend(ACROSS.map(|(z, y)| [x, y, z]));
    }
    let (mut triangles, mut surfaces) = (Vec::new(), Vec::new());
    let n = ACROSS.len() as u16;
    for i in 0..2 {
        for j in 0..n - 1 {
            let [a, b, c, d] = [
                i * n + j,
                i * n + j + 1,
                (i + 1) * n + j + 1,
                (i + 1) * n + j,
            ];
            triangles.extend([[a, b, c], [a, c, d]]);
            surfaces.extend([if j == 2 { 0 } else { 11 }; 2]);
        }
    }
    // An upright sign on the road, seen from one side.
    let first = corners.len() as u16;
    corners.extend([
        [M, 0, -5 * M],
        [M, 0, 5 * M],
        [M, 3 * M, 5 * M],
        [M, 3 * M, -5 * M],
    ]);
    triangles.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
    surfaces.extend([11, 11]);
    (corners, triangles, surfaces)
}

fn base() -> Hzc {
    let (vertices, triangles, surfaces) = road();
    let bytes = write(&Parts {
        vertices: &vertices,
        triangles: &triangles,
        grid: None,
        surfaces: &surfaces,
        materials: &[(b"made up", b"")],
    });
    Hzc::parse(&bytes.expect("short")).expect("a mesh")
}

fn lift(cm: &dyn Fn(usize, usize) -> i16) -> Lift {
    let points = (0..=FIELDS).flat_map(|i| (0..=FIELDS).map(move |j| (i, j)));
    let all: Vec<i16> = points.map(|(i, j)| cm(i, j)).collect();
    Lift::new([1, 1], &all).expect("heights")
}

const ROUND: [i16; FIELDS + 1] = [0, 15, 50, 85, 100, 85, 50, 15, 0];

fn hill() -> Lift {
    lift(&|i, _| ROUND[i])
}

/// Something else at each point: every field is folded.
fn wild() -> Lift {
    let edge = |i: usize| i == 0 || i == FIELDS;
    lift(&|i, j| {
        if edge(i) {
            0
        } else {
            (((i * 7 + j * 13) * 97) % 230) as i16
        }
    })
}

#[test]
fn a_point_is_as_high_as_somebody_has_said() {
    let l = wild();
    for i in 0..=FIELDS {
        for j in 0..=FIELDS {
            let [x, z] = [i, j].map(|k| (k as i32 * 4 - 16) * M);
            let wanted = div(i64::from(l.point(i, j)) * ONE, 100);
            assert_eq!(i64::from(l.at(x, z)), wanted, "{i} {j}");
        }
    }
    // Between two points it is even, and beyond the border the slope goes on.
    let hill = hill();
    assert_eq!(hill.at(-14 * M, 0), (15 * M + 100) / 200);
    assert_eq!(hill.at(-17 * M, 9 * M), -154);
}

#[test]
fn nothing_happens_to_a_level_block() {
    let level = lift(&|_, _| 0);
    let made = lift_ground(&base(), &level, true).unwrap();
    let (vertices, triangles, surfaces) = road();
    let given: Vec<([u32; 3], i16)> = triangles
        .iter()
        .map(|t| t.map(u32::from))
        .zip(surfaces)
        .collect();
    assert!(made.is_same_ground(&Shape::build(&vertices, &given, None).unwrap().0));
}

/// Only where it bends: a ramp needs no cut at all, a hill along the road none across.
#[test]
fn it_is_cut_only_where_it_bends() {
    let count = |l: &Lift| {
        let made = lift_ground(&base(), l, false).unwrap();
        made.mesh().triangles.len()
    };
    let before = road().1.len();
    assert_eq!(count(&lift(&|i, _| i as i16 * 20)), before);
    // 5 faces: the first half is cut at -12, -4, 0 (the rise from -12 to -4 is even), the other one at 4 and 12.
    assert_eq!(count(&hill()), 2 * (5 * (4 + 3)) + 2);
    assert!(count(&wild()) > 5 * before);
}

/// Each side that would show a gap is closed down to the ground, and only there.
#[test]
fn the_sides_are_closed_down_to_the_ground() {
    let pieces: Vec<Piece<0>> = pieces_of(&base());
    let made = hill().apply(&pieces, Fields::default(), true, 0).unwrap();
    let sides: Vec<_> = made.iter().filter(|p| p.is_side).collect();
    // On both sides, below each piece of the kerb's outer face; the sign stands on the road.
    assert_eq!(sides.len(), 2 * (4 + 3));
    for p in &sides {
        assert!(p.corners.iter().all(|c| c.at[2].abs() == ACROSS[5].0));
        let low = p.corners.iter().map(|c| c.at[1]).min();
        // Beyond the border the slope goes on, so a little is below it there.
        assert!(low.is_some_and(|y| (-80..=0).contains(&y)), "{low:?}");
        // They look outwards: up is up, so it is enough to go round as seen from above.
        let [a, b] = [p.corners[0].at, p.corners[1].at];
        assert_eq!((b[0] - a[0]).signum(), -a[2].signum(), "{p:?}");
    }
    assert!(
        hill()
            .apply(&pieces, Fields::default(), false, 0)
            .unwrap()
            .iter()
            .all(|p| !p.is_side)
    );
}

/// What reaches into the neighbour behind a shut end: 2 cm out of its place at most, and not at all if the first field is steep. At the border itself there is no step.
#[test]
fn no_lip_behind_a_shut_end() {
    let end = |first: i16| lift(&|i, _| [0, first, 300, 300, 300, 300, 300, first, 0][i]);
    let reach = 16 * M + 660;
    for (first, most) in [(15, 26), (50, 83), (-50, 83), (51, 0), (1100, 0), (-500, 0)] {
        let l = end(first);
        for x in [-reach, reach] {
            assert!(l.at(x, 0).abs() <= most, "{first}: {}", l.at(x, 0));
        }
        assert_eq!([l.at(-16 * M, 0), l.at(16 * M, 0)], [0, 0]);
        let is_cut = l
            .lines()
            .iter()
            .any(|l| matches!(l, Line::Straight(0, at) if at.abs() == HALF));
        assert_eq!(is_cut, most == 0);
    }
    // The same for an end a whole layer up, and not for one between two layers.
    for (level, before, is_cut) in [(800, 750, false), (800, 749, true), (799, 0, false)] {
        let l = lift(&|i, _| {
            if i == FIELDS {
                level
            } else {
                before * i as i16 / 7
            }
        });
        assert_eq!(l.at(16 * M, 0), i32::from(level) * M / 100);
        assert_eq!(
            l.at(reach, 0) == l.at(16 * M, 0),
            is_cut,
            "{level} {before}"
        );
    }
    // An open end goes on: there the neighbour is as high.
    let open = lift(&|i, _| i as i16 * 90);
    assert!(open.at(reach, 0) > open.at(16 * M, 0));
}

/// A roof hides no gap: posts under a deck get down to the ground.
#[test]
fn posts_under_a_deck_are_closed() {
    let face = |c: [[i32; 3]; 4]| Piece::<0> {
        of: 1,
        corners: c.map(|at| Corner { at, with: [] }).to_vec(),
        is_side: false,
        ground: None,
    };
    let deck = face([
        [-8 * M, 3 * M, -8 * M],
        [-8 * M, 3 * M, 8 * M],
        [8 * M, 3 * M, 8 * M],
        [8 * M, 3 * M, -8 * M],
    ]);
    let wall = || face([[-M, 0, M], [M, 0, M], [M, 3 * M, M], [-M, 3 * M, M]]);
    let made = hill()
        .apply(&[deck, wall()], Fields::default(), true, 0)
        .unwrap();
    let sides = made.iter().filter(|p| p.is_side).count();
    // The post is cut in its middle, where the hill bends.
    assert_eq!(sides, 2);
    // With a back it is closed on both sides.
    let back = face([[M, 0, M], [-M, 0, M], [-M, 3 * M, M], [M, 3 * M, M]]);
    let floor = || face([[-M, 0, -M], [-M, 0, M], [M, 0, M], [M, 0, -M]]);
    let count = |all: &[Piece<0>]| {
        let made = hill().apply(all, Fields::default(), true, 0).unwrap();
        made.iter().filter(|p| p.is_side).count()
    };
    assert_eq!(count(&[wall(), back]), 4);
    // A floor that ends at the wall has nothing behind that: all of its four sides are closed, two of them in halves.
    assert_eq!(count(&[wall(), floor()]), 6);
    // If the block goes on behind it, however high, there is no gap: a road and its kerb.
    let kerb = face([[-M, M, M], [-M, M, 2 * M], [M, M, 2 * M], [M, M, M]]);
    let step = face([[-M, 0, M], [-M, M, M], [M, M, M], [M, 0, M]]);
    let kerb_foot = count(&[floor(), step, kerb]);
    assert_eq!(kerb_foot, 4);
}

/// A block that is sunk into the ground gets its sides as soon as its foot comes out, and not before.
#[test]
fn a_sunk_block_is_closed_too() {
    let mut pieces = pieces_of(&base());
    for c in pieces.iter_mut().flat_map(|p| &mut p.corners) {
        c.at[1] -= M / 2;
    }
    let made = hill().apply(&pieces, Fields::default(), true, 0).unwrap();
    let sides: Vec<_> = made.iter().filter(|p| p.is_side).collect();
    // Not at the ends, from 12 m on, where the hill is lower than half a metre.
    assert_eq!(sides.len(), 2 * 5);
    assert!(
        sides
            .iter()
            .flat_map(|p| &p.corners)
            .all(|c| c.at[1] >= -M / 2)
    );
}

/// What is seen is what is driven on: the same corners through both ways have the same heights everywhere, but for folds that nobody sees.
#[test]
fn look_and_ground_stay_together() {
    let l = wild();
    let ground: Vec<Piece<0>> = pieces_of(&base());
    let up = 511 << 10;
    let look: Vec<LookPiece> = ground
        .iter()
        .map(|p| Piece {
            of: p.of * 16 + HAS_DIRECTION + IS_LIT,
            corners: p
                .corners
                .iter()
                .map(|c| {
                    let mut with = [0; NUMBERS];
                    with[DIRECTION + 1] = up >> 10;
                    Corner { at: c.at, with }
                })
                .collect(),
            is_side: false,
            ground: None,
        })
        .collect();
    let seen = lift_look(&look, &l, false).unwrap();
    let driven = l.apply(&ground, Fields::default(), false, 0).unwrap();
    let heights = |corners: Vec<[i32; 3]>| -> BTreeSet<[i32; 3]> { corners.into_iter().collect() };
    let seen_at = heights(seen.iter().flat_map(|p| &p.corners).map(|c| c.at).collect());
    let driven_at = heights(
        driven
            .iter()
            .flat_map(|p| &p.corners)
            .map(|c| c.at)
            .collect(),
    );
    assert!(seen_at.is_subset(&driven_at));
    assert!(seen.len() <= driven.len());
    // The light falls on a slope: no direction is straight up any more where it is steep, and each is 1 long.
    let d: Vec<[i32; 3]> = seen
        .iter()
        .flat_map(|p| &p.corners)
        .map(|c| [c.with[0], c.with[1], c.with[2]])
        .collect();
    assert!(d.iter().any(|d| d[0].abs() > 60));
    for d in d {
        let long = d.iter().map(|v| v * v).sum::<i32>();
        assert!((508 * 508..516 * 516).contains(&long), "{d:?}");
    }
}

/// 0 is the middle of the block's first cell; the others lie towards less x and more z. The heights go from less to more on both.
#[test]
fn where_the_cells_are() {
    let cells = [2, 3];
    let mut cm = vec![0; points(cells)];
    // The second point by x, the last but one by z.
    cm[(3 * FIELDS + 1) + 3 * FIELDS - 1] = 100;
    let lift = Lift::new(cells, &cm).unwrap();
    assert_eq!(lift.at(-44 * M, 76 * M), M);
    let corners = [(-48, -16), (16, -16), (16, 80), (-48, 80)];
    assert!(corners.iter().all(|(x, z)| lift.at(x * M, z * M) == 0));
    assert_eq!([lift.at(0, 0), lift.at(76 * M, -44 * M)], [0, 0]);
}

/// Pieces that shared an edge still do: every corner of a cut lies on both sides of it.
#[test]
fn there_are_no_cracks() {
    let made = wild()
        .apply(&pieces_of(&base()), Fields::default(), false, 0)
        .unwrap();
    let mut edges = std::collections::BTreeMap::new();
    for p in &made {
        for (k, a) in p.corners.iter().enumerate() {
            let b = p.corners[(k + 1) % p.corners.len()];
            *edges.entry((a.at.min(b.at), a.at.max(b.at))).or_insert(0) += 1;
        }
    }
    // An edge with nothing on its other side is at the ends, at the outer foot of a kerb, or of the sign.
    let is_outside = |c: [i32; 3]| c[0].abs() > 16 * M || c[2].abs() == ACROSS[5].0;
    for ((a, b), n) in edges {
        let is_sign = [a, b].iter().all(|c| c[0] == M);
        assert!(
            n == 2 || is_sign || is_outside(a) && is_outside(b),
            "{a:?} {b:?}: {n}"
        );
    }
}

#[test]
fn what_cannot_be() {
    let wrong = |h: i16| {
        let mut all = vec![0; points([1, 1])];
        all[40] = h;
        Lift::new([1, 1], &all)
    };
    assert_eq!(wrong(1101), Err(LiftError::Height(1101)));
    assert_eq!(wrong(-501), Err(LiftError::Height(-501)));
    assert!(wrong(1100).is_ok() && wrong(-500).is_ok());
    assert_eq!(
        wrong(1101).unwrap_err().to_string(),
        "a point is 11.01 m high; it can be -5 to 11 m"
    );
    let few = Lift::new([2, 1], &[0; 81]);
    assert_eq!(
        few,
        Err(LiftError::Points {
            cells: [2, 1],
            found: 81
        })
    );
    assert_eq!(
        few.unwrap_err().to_string(),
        "81 heights for 2 x 1 cells: there have to be 153"
    );
    assert!(Lift::new([0, 1], &[0; 9]).is_err() && Lift::new([255, 255], &[]).is_err());
    // On the ground nothing is below it.
    let dip = lift(&|i, _| -ROUND[i]);
    let pieces = pieces_of(&base());
    assert_eq!(
        dip.apply(&pieces, Fields::default(), true, 0).unwrap(),
        pieces
    );
    assert_ne!(
        dip.apply(&pieces, Fields::default(), false, 0).unwrap(),
        pieces
    );
}

/// The largest footprint with something else at each point, and a base that lies over all of it many times.
#[test]
fn a_small_file_cannot_ask_for_millions() {
    let cells = [7, 7];
    let all: Vec<i16> = (0..points(cells)).map(|n| (n * 97 % 1000) as i16).collect();
    let lift = Lift::new(cells, &all).unwrap();
    let corner = |x: i32, z: i32, y: i32| Corner {
        at: [x * M, y, z * M],
        with: [],
    };
    let layer = |y: i32| Piece::<0> {
        of: 1,
        corners: vec![corner(-200, 0, y), corner(-200, 200, y), corner(0, 0, y)],
        is_side: false,
        ground: None,
    };
    let many: Vec<Piece<0>> = (0..2000).map(layer).collect();
    assert_eq!(
        lift.apply(&many, Fields::default(), true, 0),
        Err(LiftError::TooMany)
    );
}

/// In the distance every other point, over the same place.
#[test]
fn the_look_in_the_distance_has_the_same_shape() {
    let (near, far) = (hill(), hill().for_the_distance());
    for x in [-16, -8, 0, 8, 16] {
        assert_eq!(near.at(x * M, 0), far.at(x * M, 0));
    }
    assert!(far.lines().len() < near.lines().len());
}

/// Looking for sides takes the square of the number of pieces, so what is too many is refused before that. What is not is the same as ever.
#[test]
fn too_many_are_refused_before_the_sides() {
    let (pieces, wild) = (pieces_of(&base()), wild());
    let whole = wild.apply(&pieces, Fields::default(), true, 0).unwrap();
    let is_side = |p: &&Piece<0>| p.is_side;
    assert!(whole.iter().filter(is_side).count() > 10);
    let seen = std::cell::RefCell::new(Vec::new());
    let look = |all: &[Piece<0>]| {
        seen.borrow_mut().extend(all.to_vec());
        Ok(())
    };
    let again = wild.apply_if(&pieces, Fields::default(), true, 0, &look);
    assert_eq!(again.unwrap(), whole);
    let without: Vec<Piece<0>> = whole.iter().filter(|p| !p.is_side).cloned().collect();
    assert_eq!(*seen.borrow(), without, "lifted, and no side yet");
    let no = |_: &[Piece<0>]| Err(LiftError::TooMany);
    let refused = wild.apply_if(&pieces, Fields::default(), true, 0, &no);
    assert_eq!(refused, Err(LiftError::TooMany));
}
