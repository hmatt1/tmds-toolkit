//! Rule 1 of the lifting, of the ground and of the holes (`docs/studio/block-editor.md` 2.1, 2.4 and 2.5) on roads that are made up, for the test and for the example that runs in WebAssembly. Nothing of the game.
//!
//! **The files in `tests/data/lifted-*.hzc`, `ground-*.hzc` and `holes-*.hzc` must never change:** a block that somebody passes on is only its heights and its fields, and whoever gets it makes the shape anew. If this fails,
//! rule 1 or writer 1 has changed, and every drive on a lifted block is lost. Then that is wrong, not the file; what should be otherwise is rule 2.

use tmds_core::blocks::lift::{FIELDS, points};
use tmds_core::blocks::{
    Fields, GROUND_RULE, Ground, Grounds, HOLE_RULE, Holes, LIFT_RULE, Lift, SHAPE_WRITER,
    change_ground, lift_ground,
};
use tmds_core::hzc::{Hzc, Parts, write};

const M: i32 = 4096;
/// Two centimetres: what is nearer to a line counts as on it.
const NEAR: i32 = 82;

/// Across the road: how far aside, how high.
const ACROSS: [(i32, i32); 6] = [
    (-61_440, 0),
    (-57_344, 4300),
    (-53_000, 0),
    (53_000, 0),
    (57_344, 4300),
    (61_440, 0),
];

#[derive(Default)]
struct Made {
    corners: Vec<[i32; 3]>,
    triangles: Vec<[u16; 3]>,
    surfaces: Vec<i16>,
}

impl Made {
    /// A face of four corners, anticlockwise from its front.
    fn face(&mut self, corners: [[i32; 3]; 4], surface: i16) {
        let n = self.corners.len() as u16;
        self.corners.extend(corners);
        self.triangles
            .extend([[n, n + 1, n + 2], [n, n + 2, n + 3]]);
        self.surfaces.extend([surface; 2]);
    }

    /// A road along x with kerbs, cut at these places, so much higher than the ground.
    fn road(along: &[i32], up: i32) -> Self {
        let mut made = Self::default();
        for x in along.windows(2) {
            for (j, a) in ACROSS.windows(2).enumerate() {
                let at = |x: i32, (z, y): (i32, i32)| [x, y + up, z];
                let corners = [
                    at(x[0], a[0]),
                    at(x[0], a[1]),
                    at(x[1], a[1]),
                    at(x[1], a[0]),
                ];
                made.face(corners, if j == 2 { 0 } else { 11 });
            }
        }
        made
    }

    fn hzc(&self) -> Hzc {
        let bytes = write(&Parts {
            vertices: &self.corners,
            triangles: &self.triangles,
            grid: None,
            surfaces: &self.surfaces,
            materials: &[(b"made up", b"")],
        });
        Hzc::parse(&bytes.expect("short")).expect("a mesh")
    }
}

/// A little further than its cell, as the game's are.
const ONE_CELL: [i32; 3] = [-16 * M - 660, 3 * M, 16 * M + 660];

/// With an upright sign on it, seen from one side.
fn road_with_a_sign() -> Made {
    let mut made = Made::road(&ONE_CELL, 0);
    let at = |y: i32, z: i32| [M, y * M, z * M];
    made.face([at(0, -5), at(0, 5), at(3, 5), at(3, -5)], 11);
    made
}

fn lift(cells: [u8; 2], cm: &dyn Fn(usize, usize) -> i32) -> Lift {
    let [nx, nz] = cells.map(|c| usize::from(c) * FIELDS);
    let all = (0..=nx).flat_map(|i| (0..=nz).map(move |j| (i, j)));
    let all: Vec<i16> = all.map(|(i, j)| cm(i, j) as i16).collect();
    assert_eq!(all.len(), points(cells));
    Lift::new(cells, &all).expect("heights")
}

const ROUND: [i32; FIELDS + 1] = [0, 15, 50, 85, 100, 85, 50, 15, 0];

/// A name, the base, the lift, whether it stands on the ground, and the file.
type Case = (&'static str, Hzc, Lift, bool, &'static [u8]);

pub fn cases() -> Vec<Case> {
    macro_rules! file {
        ($name:literal) => {
            &include_bytes!(concat!("../data/lifted-", $name, ".hzc"))[..]
        };
    }
    let hill = || lift([1, 1], &|i, _| ROUND[i]);
    // Something else at each point, and the ends shut: every field is folded, and the first ones are steep.
    let wild = || {
        lift([1, 1], &|i, j| match i {
            0 | FIELDS => 0,
            _ => ((i * 7 + j * 13) * 97 % 230) as i32,
        })
    };
    // From the lowest to the highest from one point to the next, and the ends open.
    let extreme = || {
        lift([1, 1], &|i, j| {
            if (i + j).is_multiple_of(2) {
                -500
            } else {
                1100
            }
        })
    };
    // Below the ground on one side.
    let half = || lift([1, 1], &|i, j| ROUND[i] * (j as i32 - 4));
    let mut near = ONE_CELL.to_vec();
    // One corner is just near enough to a line to be on it, one just not; one is on it.
    near.splice(1..1, [-8 * M + NEAR, NEAR + 1, 8 * M]);
    near.sort_unstable();
    let mut deck = Made::road(&ONE_CELL, 6 * M);
    // Four posts under a deck, a little in the ground.
    for (x, z) in [(-7, -9), (6, -9), (-7, 8), (6, 8)] {
        let at = |x: i32, y: i32, z: i32| [x * M, y, z * M];
        let (a, b) = ((x, z), (x + 1, z + 1));
        let round = [(a.0, a.1), (a.0, b.1), (b.0, b.1), (b.0, a.1), (a.0, a.1)];
        for w in round.windows(2) {
            let [(x0, z0), (x1, z1)] = [w[0], w[1]];
            let foot = -M / 4;
            deck.face(
                [
                    at(x0, foot, z0),
                    at(x1, foot, z1),
                    at(x1, 6 * M, z1),
                    at(x0, 6 * M, z0),
                ],
                5,
            );
        }
    }
    // A plate of 2 x 3 cells: 0 is the middle of the first one, and the others lie towards less x and more z. The bump is in the far corner alone.
    let mut plate = Made::default();
    let reach = [-48 * M - 660, 16 * M + 660, -16 * M - 660, 80 * M + 660];
    let [x0, x1, z0, z1] = reach;
    plate.face([[x0, 0, z0], [x0, 0, z1], [x1, 0, z1], [x1, 0, z0]], 6);
    let far = |i: usize, j: usize| match (i, j) {
        (1..=5, 19..=23) => ROUND[i + 1] * ROUND[j - 17] / 50,
        _ => 0,
    };
    // An upright face on the outer edge of the kerb, to be hit from the road; and one with its back.
    let wall = |has_back: bool| {
        let mut made = Made::road(&ONE_CELL, 0);
        let at = |x: usize, y: i32| [ONE_CELL[2 * x], y * M, ACROSS[5].0];
        made.face([at(1, 0), at(0, 0), at(0, 2), at(1, 2)], 11);
        if has_back {
            made.face([at(0, 0), at(1, 0), at(1, 2), at(0, 2)], 11);
        }
        made
    };
    // The road is a slab: its underside lies on the ground.
    let mut slab = Made::road(&ONE_CELL, M);
    let side = ACROSS[5].0;
    let [x0, _, x1] = ONE_CELL;
    slab.face(
        [[x0, 0, -side], [x1, 0, -side], [x1, 0, side], [x0, 0, side]],
        11,
    );
    let first = |level: i32, next: i32, middle: i32| {
        lift([1, 1], &move |i, _| match i {
            0 | FIELDS => level,
            1 | 7 => next,
            _ => middle,
        })
    };
    // One end at 0 and the other one a layer up.
    let up = |before: i32| {
        lift([1, 1], &move |i, _| {
            if i == FIELDS {
                800
            } else {
                before * i as i32 / 7
            }
        })
    };
    let two = [-48 * M - 660, -17 * M, 5 * M, 16 * M + 660];
    let road = || road_with_a_sign().hzc();
    vec![
        ("hill", road(), hill(), true, file!("hill")),
        ("wild", road(), wild(), true, file!("wild")),
        ("wild-raised", road(), wild(), false, file!("wild-raised")),
        (
            "extreme-raised",
            road(),
            extreme(),
            false,
            file!("extreme-raised"),
        ),
        ("extreme", road(), extreme(), true, file!("extreme")),
        ("half-below", road(), half(), true, file!("half-below")),
        (
            "sunk",
            Made::road(&ONE_CELL, -M / 2).hzc(),
            hill(),
            true,
            file!("sunk"),
        ),
        (
            "near-a-line",
            Made::road(&near, 0).hzc(),
            wild(),
            true,
            file!("near-a-line"),
        ),
        (
            "under-a-deck",
            deck.hzc(),
            hill(),
            true,
            file!("under-a-deck"),
        ),
        (
            "two-cells",
            Made::road(&two, 0).hzc(),
            lift([2, 1], &|i, j| {
                (ROUND[i / 2] * 3 + (i * j) as i32) * i32::from(i % 16 != 0)
            }),
            true,
            file!("two-cells"),
        ),
        (
            "two-by-three",
            plate.hzc(),
            lift([2, 3], &far),
            true,
            file!("two-by-three"),
        ),
        (
            "wall-on-the-edge",
            wall(false).hzc(),
            hill(),
            true,
            file!("wall-on-the-edge"),
        ),
        (
            "back-to-back",
            wall(true).hzc(),
            hill(),
            true,
            file!("back-to-back"),
        ),
        ("underside", slab.hzc(), hill(), true, file!("underside")),
        // 5 cm above the ground is a foot, a hair more is none.
        (
            "foot-205",
            Made::road(&ONE_CELL, 205).hzc(),
            hill(),
            true,
            file!("foot-205"),
        ),
        (
            "foot-206",
            Made::road(&ONE_CELL, 206).hzc(),
            hill(),
            true,
            file!("foot-206"),
        ),
        (
            "raised-steep-down",
            road(),
            first(0, -300, -400),
            false,
            file!("raised-steep-down"),
        ),
        (
            "first-50",
            road(),
            first(0, 50, 100),
            true,
            file!("first-50"),
        ),
        (
            "first-51",
            road(),
            first(0, 51, 100),
            true,
            file!("first-51"),
        ),
        ("layer-up-50", road(), up(750), true, file!("layer-up-50")),
        ("layer-up-51", road(), up(749), true, file!("layer-up-51")),
    ]
}

/// The same with a ground for each field.
type GroundCase = (&'static str, Hzc, Lift, Grounds, bool, &'static [u8]);

pub fn ground_cases() -> Vec<GroundCase> {
    macro_rules! file {
        ($name:literal) => {
            &include_bytes!(concat!("../data/ground-", $name, ".hzc"))[..]
        };
    }
    let grounds = |cells: [u8; 2], of: &dyn Fn(usize, usize) -> Option<Ground>| {
        let [nx, nz] = cells.map(|c| usize::from(c) * FIELDS);
        let all = (0..nx).flat_map(|i| (0..nz).map(move |j| (i, j)));
        let all: Vec<Option<Ground>> = all.map(|(i, j)| of(i, j)).collect();
        Grounds::new(cells, &all).expect("fields")
    };
    let level = || lift([1, 1], &|_, _| 0);
    let hill = || lift([1, 1], &|i, _| ROUND[i]);
    let wild = || {
        lift([1, 1], &|i, j| match i {
            0 | FIELDS => 0,
            _ => ((i * 7 + j * 13) * 97 % 230) as i32,
        })
    };
    // Something else on each field, and on some nothing.
    let mixed = |i: usize, j: usize| Ground::ALL.get((i * 5 + j * 3) % 8).copied();
    // Blocks as large as two fields, their front sides as steep as 60 degrees and a hair more, 1 m deep each; under a roof, over an underside, with loops beside.
    let mut steep = Made::default();
    let row = |x: i32| [x * 8 * M, (x + 1) * 8 * M];
    for (x, (high, surface)) in (-2..2).zip([(7094, 0), (7095, 0), (100, 9), (100, 10)]) {
        let [a, b] = row(x);
        steep.face([[a, high, 0], [a, 0, M], [b, 0, M], [b, high, 0]], surface);
    }
    let plate = |y: i32| {
        [
            [-16 * M, y, -9 * M],
            [-16 * M, y, -4 * M],
            [16 * M, y, -4 * M],
            [16 * M, y, -9 * M],
        ]
    };
    steep.face(plate(6 * M), 5);
    steep.face(plate(0), -1);
    let mut under = plate(-M);
    under.reverse();
    steep.face(under, 6);
    // Just nearer to a line than 2 cm, and just further.
    let mut near = ONE_CELL.to_vec();
    near.splice(1..1, [-8 * M + NEAR, NEAR + 1, 8 * M]);
    near.sort_unstable();
    let mut wide = Made::default();
    let reach = [-48 * M - 660, 16 * M + 660, -16 * M - 660, 80 * M + 660];
    let [x0, x1, z0, z1] = reach;
    wide.face([[x0, 0, z0], [x0, 0, z1], [x1, 0, z1], [x1, 0, z0]], 6);
    let road = || road_with_a_sign().hzc();
    let one = [1, 1];
    vec![
        // Only the fields decide where it is cut: nothing is lifted.
        (
            "one-field",
            road(),
            level(),
            grounds(one, &|i, j| ((i, j) == (2, 5)).then_some(Ground::Boost)),
            true,
            file!("one-field"),
        ),
        (
            "all-grass",
            road(),
            level(),
            grounds(one, &|_, _| Some(Ground::Grass)),
            true,
            file!("all-grass"),
        ),
        (
            "mixed-hill",
            road(),
            hill(),
            grounds(one, &mixed),
            true,
            file!("mixed-hill"),
        ),
        (
            "mixed-wild-raised",
            road(),
            wild(),
            grounds(one, &mixed),
            false,
            file!("mixed-wild-raised"),
        ),
        // A field that is lifted by 11 m stands at 70 degrees: it was level before, and that counts.
        (
            "steep-lift",
            road(),
            lift(one, &|i, _| if i < 4 { 0 } else { 1100 }),
            grounds(one, &|_, _| Some(Ground::Sand)),
            true,
            file!("steep-lift"),
        ),
        // On the ground, with heights below it on one side: they count as 0, and the fields stay where they are.
        (
            "half-below",
            road(),
            lift(one, &|i, j| ROUND[i] * (j as i32 - 4)),
            grounds(one, &mixed),
            true,
            file!("half-below"),
        ),
        (
            "near-a-line",
            Made::road(&near, 0).hzc(),
            level(),
            grounds(one, &mixed),
            true,
            file!("near-a-line"),
        ),
        (
            "sixty-degrees",
            steep.hzc(),
            level(),
            grounds(one, &|_, _| Some(Ground::Sand)),
            false,
            file!("sixty-degrees"),
        ),
        (
            "two-by-three",
            wide.hzc(),
            lift([2, 3], &|_, _| 0),
            grounds([2, 3], &|i, j| {
                (i < 2 && j > 21).then_some(Ground::EngineOff)
            }),
            true,
            file!("two-by-three"),
        ),
    ]
}

/// The same with holes, and with a ground on some.
type HoleCase = (&'static str, Hzc, Lift, Grounds, Holes, bool, &'static [u8]);

pub fn hole_cases() -> Vec<HoleCase> {
    macro_rules! file {
        ($name:literal) => {
            &include_bytes!(concat!("../data/holes-", $name, ".hzc"))[..]
        };
    }
    let one = [1, 1];
    let holes = |of: &dyn Fn(usize, usize) -> bool| {
        let all: Vec<bool> = (0..FIELDS * FIELDS)
            .map(|n| of(n / FIELDS, n % FIELDS))
            .collect();
        Holes::new(one, &all).expect("fields")
    };
    let grounds = |of: &dyn Fn(usize, usize) -> Option<Ground>| {
        let all = (0..FIELDS * FIELDS).map(|n| of(n / FIELDS, n % FIELDS));
        Grounds::new(one, &all.collect::<Vec<_>>()).expect("fields")
    };
    let none = || grounds(&|_, _| None);
    let level = || lift(one, &|_, _| 0);
    // Under it an underside, above it a roof, on it a sign.
    let mut thick = road_with_a_sign();
    let [x0, _, x1] = ONE_CELL;
    let side = ACROSS[5].0;
    let plate = |y: i32| [[x0, y, -side], [x0, y, side], [x1, y, side], [x1, y, -side]];
    thick.face(plate(5 * M), 5);
    let mut under = plate(-M);
    under.reverse();
    thick.face(under, 6);
    // One corner just near enough to a line to be on it, one just not.
    let mut near = ONE_CELL.to_vec();
    near.splice(1..1, [-8 * M + NEAR, NEAR + 1, 8 * M]);
    near.sort_unstable();
    // A plate of 1 x 2 cells with boxes of one field, all of whose walls look outwards.
    let mut boxes = Made::default();
    let plate = [
        [x0, 0, -16 * M],
        [x0, 0, 48 * M],
        [x1, 0, 48 * M],
        [x1, 0, -16 * M],
    ];
    boxes.face(plate, 0);
    for (n, (i, j)) in [(2, 3), (4, 3), (3, 2), (3, 4), (3, 3), (5, 12)]
        .into_iter()
        .enumerate()
    {
        let [x, z] = [i, j].map(|k| (4 * k - 16) * M);
        let round = [
            (x, z),
            (x, z + 4 * M),
            (x + 4 * M, z + 4 * M),
            (x + 4 * M, z),
            (x, z),
        ];
        for w in round.windows(2) {
            let [(ax, az), (bx, bz)] = [w[0], w[1]];
            let high = 2 * M;
            boxes.face(
                [[ax, 0, az], [bx, 0, bz], [bx, high, bz], [ax, high, az]],
                1 + n as i16,
            );
        }
    }
    let mut wide = Made::default();
    let [x0, x1, z0, z1] = [-48 * M - 660, 16 * M + 660, -16 * M - 660, 80 * M + 660];
    wide.face([[x0, 0, z0], [x0, 0, z1], [x1, 0, z1], [x1, 0, z0]], 6);
    vec![
        // All the way across, 8 m long, through all layers; the sign is in it.
        (
            "across",
            thick.hzc(),
            level(),
            none(),
            holes(&|i, _| i == 3 || i == 4),
            false,
            file!("across"),
        ),
        // At a border: what reaches beyond the block is gone, too.
        (
            "at-the-border",
            road_with_a_sign().hzc(),
            level(),
            none(),
            holes(&|i, j| i == 7 && j < 3),
            false,
            file!("at-the-border"),
        ),
        // On a hill, with a ground in the same field and in others.
        (
            "on-a-hill",
            Made::road(&near, 0).hzc(),
            lift(one, &|i, j| ROUND[i] * (j as i32 - 2)),
            grounds(&|i, j| Ground::ALL.get((i * 5 + j * 3) % 8).copied()),
            holes(&|i, j| (i * 3 + j) % 5 == 0),
            false,
            file!("on-a-hill"),
        ),
        // Boxes with their walls on the lines, one beside a hole on each side, one in it, and one in another cell.
        (
            "boxes-on-lines",
            boxes.hzc(),
            lift([1, 2], &|_, _| 0),
            Grounds::new([1, 2], &[None; 2 * FIELDS * FIELDS]).expect("fields"),
            Holes::new(
                [1, 2],
                &(0..2 * FIELDS * FIELDS)
                    .map(|n| [(3, 3), (5, 12)].contains(&(n / (2 * FIELDS), n % (2 * FIELDS))))
                    .collect::<Vec<_>>(),
            )
            .expect("fields"),
            false,
            file!("boxes-on-lines"),
        ),
        // Where an end is shut and steep, so that the block is cut at its border as well.
        (
            "at-a-steep-end",
            road_with_a_sign().hzc(),
            lift(one, &|i, _| [0, 200, 300, 300, 300, 300, 300, -200, 0][i]),
            none(),
            holes(&|i, j| (i == 0 || i == 7) && (2..5).contains(&j)),
            false,
            file!("at-a-steep-end"),
        ),
        (
            "two-by-three",
            wide.hzc(),
            lift([2, 3], &|i, j| ((i * j) % 7 * 20) as i32),
            Grounds::new([2, 3], &[None; 6 * FIELDS * FIELDS]).expect("fields"),
            Holes::new(
                [2, 3],
                &(0..6 * FIELDS * FIELDS)
                    .map(|n| {
                        matches!(
                            (n / (3 * FIELDS), n % (3 * FIELDS)),
                            (0..=1, 22..) | (9, 7..=9)
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .expect("fields"),
            false,
            file!("two-by-three"),
        ),
        // On the ground there are none.
        (
            "on-the-ground",
            road_with_a_sign().hzc(),
            lift(one, &|i, _| ROUND[i]),
            grounds(&|i, _| (i == 5).then_some(Ground::Grass)),
            holes(&|i, _| i == 3),
            true,
            file!("on-the-ground"),
        ),
    ]
}

/// Panics if any of them has become another file.
pub fn check() {
    assert_eq!(
        (LIFT_RULE, GROUND_RULE, HOLE_RULE, SHAPE_WRITER),
        (1, 1, 1, 1)
    );
    for (name, base, lift, grounds, holes, is_on_the_ground, file) in hole_cases() {
        let fields = Fields {
            grounds: Some(&grounds),
            holes: Some(&holes),
        };
        let made = change_ground(&base, &lift, fields, is_on_the_ground).expect(name);
        assert!(made.bytes() == file, "holes-{name}.hzc is another file now");
        assert_eq!(made.missing_in_grid(), Some(0), "{name}");
        if is_on_the_ground {
            let whole = change_ground(&base, &lift, (&grounds).into(), true).expect(name);
            assert!(whole.bytes() == file, "there is a hole in the ground");
        }
    }
    for (name, base, lift, grounds, is_on_the_ground, file) in ground_cases() {
        let made = change_ground(&base, &lift, (&grounds).into(), is_on_the_ground).expect(name);
        assert!(
            made.bytes() == file,
            "ground-{name}.hzc is another file now"
        );
        assert_eq!(made.missing_in_grid(), Some(0), "{name}");
    }
    for (name, base, lift, is_on_the_ground, file) in cases() {
        let made = lift_ground(&base, &lift, is_on_the_ground).expect(name);
        assert!(
            made.bytes() == file,
            "lifted-{name}.hzc is another file now"
        );
        assert_eq!(made.missing_in_grid(), Some(0), "{name}");
    }
}
