//! The lifting rule on all 314 blocks of the editor (`docs/studio/block-editor.md` 2). Ignored by default: it needs the ROM, `TMDS_ROM=<rom> cargo test -p tmds-core --test
//! lift_corpus -- --include-ignored --nocapture`.

use std::path::PathBuf;

use tmds_core::blocks::lift::{
    Change, Corner, FIELDS, Fields, GroundPicture, Holes, Lifted, Piece, can_dip, fields, forms,
    look_pieces, points,
};
use tmds_core::blocks::{
    Ground, Grounds, Lift, LiftError, Shape, ShapeError, change_block, change_look, lift_block,
    lift_look,
};
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Environment, PieceList, collision_file, low_model, model_file};
use tmds_core::rom::{Rom, sha1};
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;

/// By which point of how many it is along x and along z, in centimetres. Whole numbers, so that it is the same everywhere.
type Heights = fn([i32; 2], [i32; 2]) -> i32;

fn heights(cells: [u8; 2], cm: Heights) -> Vec<i16> {
    let n = cells.map(|c| i32::from(c) * FIELDS as i32);
    let all = (0..=n[0]).flat_map(|i| (0..=n[1]).map(move |j| [i, j]));
    all.map(|at| cm(at, n) as i16).collect()
}

/// 0 at both ends, 1000 in the middle, and level at all three.
fn round(k: i32, n: i32) -> i32 {
    let t = k.min(n - k) * 2;
    1000 * t / n * t / n * (3 * n - 2 * t) / n
}

const STEEP: &str = "steep, -5 to 11 m";

/// Rounded to the nearest one: then the way up is as even as the way down.
fn near(v: i32, by: i32) -> i32 {
    (v + by / 2) / by
}

/// Along each of the two ways, in both ways at once, one side up, and as steep as can be with one side below the ground.
const LIFTS: [(&str, Heights); 5] = [
    ("hill along x, 1 m", |k, n| near(round(k[0], n[0]), 10)),
    ("hill along z, 3 m", |k, n| near(round(k[1], n[1]) * 3, 10)),
    ("round hill, 2 m", |k, n| {
        near(round(k[0], n[0]) * round(k[1], n[1]), 5000)
    }),
    ("bank, 2 m", |k, n| near(round(k[0], n[0]), 5 * n[1]) * k[1]),
    (STEEP, |k, n| if k[0] < n[0] / 2 { 1100 } else { -500 }),
];

/// How far a corner is from the edge on which it lay before the block was lifted, in 1/4096 m: how wide a crack is at most.
fn widest_crack<const N: usize>(pieces: &[Piece<N>], lift: &Lift) -> i64 {
    let mut worst = 0;
    let before = |c: &Corner<N>| {
        let mut at = c.at.map(i64::from);
        at[1] -= i64::from(lift.at(c.at[0], c.at[2]));
        at
    };
    let mut corners: Vec<_> = pieces
        .iter()
        .filter(|p| !p.is_side)
        .flat_map(|p| &p.corners)
        .map(|c| (before(c), c.at[1]))
        .collect();
    corners.sort_unstable();
    corners.dedup();
    for p in pieces.iter().filter(|p| !p.is_side) {
        for (k, a) in p.corners.iter().enumerate() {
            let b = &p.corners[(k + 1) % p.corners.len()];
            let (from, to) = (before(a), before(b));
            let way: [i64; 3] = std::array::from_fn(|k| to[k] - from[k]);
            let long: i64 = way.iter().map(|w| w * w).sum();
            if long < 400 {
                continue;
            }
            let low = std::array::from_fn::<i64, 3, _>(|k| from[k].min(to[k]) - 2);
            let high = std::array::from_fn::<i64, 3, _>(|k| from[k].max(to[k]) + 2);
            let first = corners.partition_point(|c| c.0[0] < low[0]);
            for (c, y) in corners[first..].iter().take_while(|c| c.0[0] <= high[0]) {
                if (0..3).any(|k| c[k] < low[k] || c[k] > high[k]) {
                    continue;
                }
                let part: i64 = (0..3).map(|k| (c[k] - from[k]) * way[k]).sum();
                let t = part as f64 / long as f64;
                let off = |k: usize| from[k] as f64 + t * way[k] as f64 - c[k] as f64;
                let is_on = (0..3).all(|k| off(k).abs() < 2.0);
                if is_on && t > 0.0 && t < 1.0 {
                    let there = f64::from(a.at[1]) + t * f64::from(b.at[1] - a.at[1]);
                    // What was there before the lift does not count.
                    let gap = (there - f64::from(*y)).abs() - off(1).abs();
                    worst = worst.max(gap.round() as i64);
                }
            }
        }
    }
    worst
}

/// The highest crack among the triangles of a shape.
fn crack_in(shape: &Shape, lift: &Lift) -> i64 {
    let mesh = shape.mesh();
    let corner = |c: &u16| Corner {
        at: mesh.vertices[usize::from(*c)],
        with: [],
    };
    let pieces = mesh.triangles.iter().map(|t| Piece::<0> {
        of: 0,
        corners: t.iter().map(corner).collect(),
        is_side: false,
        ground: None,
    });
    widest_crack(&pieces.collect::<Vec<_>>(), lift)
}

fn largest(v: &[usize]) -> usize {
    v.iter().copied().max().unwrap_or(0)
}

/// Half of them have no more.
fn half(v: &mut [usize]) -> usize {
    v.sort_unstable();
    v.get(v.len() / 2).copied().unwrap_or(0)
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_can_be_lifted() {
    let path = std::env::var_os("TMDS_ROM").map(PathBuf::from);
    let bytes = std::fs::read(path.expect("TMDS_ROM is not set")).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let catalog = &library.catalog;
    let read = |name: &str| match vfs.read_path(name) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    let mut sums = Vec::new();
    let mut refused = Vec::new();
    for (what, cm) in LIFTS {
        let (mut done, mut few) = (0, 0);
        let (mut too_high, mut in_pillars, mut worst) = (0, 0, 0);
        for env in Environment::ALL {
            let (mut triangles, mut near, mut far) = (Vec::new(), Vec::new(), Vec::new());
            let all = catalog.env(env).pieces_in_walk_order().into_iter();
            for p in all.filter(|p| p.list == PieceList::TopFolder) {
                let shape = catalog.shape(p).expect("a footprint");
                let cells = [shape.sx(), shape.sz()];
                let cm = heights(cells, cm);
                let full = Lift::new(cells, &cm).expect("heights");
                let forms = forms(env, p);
                match lift_block(1, catalog, env, p.id, &cm, &read) {
                    Ok(made) => {
                        done += 1;
                        too_high += usize::from(made.told.is_too_high);
                        in_pillars += usize::from(made.told.is_in_its_pillar);
                        let shapes = [&made.ground, &made.raised];
                        for (shape, form) in shapes.into_iter().zip(&forms) {
                            assert_eq!(shape.is_some(), form.is_some());
                            let (Some(shape), Some(form)) = (shape, form) else {
                                continue;
                            };
                            sums.extend(shape.sum());
                            triangles.push(shape.mesh().triangles.len());
                            // Nothing is missing where a wheel looks for it, and there is no crack through which it could look: 1.2 mm.
                            assert_eq!(shape.missing_in_grid(), Some(0), "{form:?}");
                            // Heights that were cut at the ground can't be told back.
                            if cm.iter().all(|h| *h >= 0) || !form.is_on_the_ground {
                                let crack = crack_in(shape, &full);
                                worst = worst.max(crack);
                                assert!(crack <= 8, "{what}, {form:?}: {crack}");
                            }
                        }
                    }
                    Err(LiftError::Shape(ShapeError::TooManyTriangles(_)) | LiftError::TooMany) => {
                        refused.push(format!("{what}: {env:?} {:#04x}", p.id));
                    }
                    Err(e) => panic!("{what}, {env:?} {:#04x}: {e}", p.id),
                }
                for form in forms.into_iter().flatten() {
                    let look = |m: &str, lift: &Lift| {
                        let file = Nsbmd::parse(&read(&model_file(m)).ok()?).unwrap();
                        let before = look_pieces(&file).unwrap_or_else(|e| panic!("{m}: {e}"));
                        lift_look(&before, lift, form.is_on_the_ground).ok()
                    };
                    let Some(pieces) = look(&form.model, &full) else {
                        continue;
                    };
                    // Where a fold is left out that nobody sees, 5 cm at most.
                    if cm.iter().all(|h| *h >= 0) || !form.is_on_the_ground {
                        assert!(
                            widest_crack(&pieces, &full) <= if what == STEEP { 600 } else { 205 },
                            "{what}, {form:?}"
                        );
                    }
                    near.push(pieces.len());
                    few += usize::from(pieces.len() <= 120);
                    let low = look(&low_model(&form.model), &full.for_the_distance());
                    far.extend(low.map(|l| l.len()));
                }
            }
            println!(
                "{what}, {env:?}: triangles half {}, most {}; seen half {}, most {}; far half {}, most {}",
                half(&mut triangles),
                largest(&triangles),
                half(&mut near),
                largest(&near),
                half(&mut far),
                largest(&far)
            );
        }
        println!(
            "{what}: {done} blocks; {few} forms with up to 120 polygons; too high {too_high}, in their pillars {in_pillars}; widest crack in the ground {worst}"
        );
    }
    // Which ones have more than 2048 triangles then, or more pieces than anybody may ask for. Of the simple hills none.
    let count = |what: &str| refused.iter().filter(|r| r.starts_with(what)).count();
    let counts = LIFTS.map(|(what, _)| count(what));
    println!("refused {counts:?}, all of it: {}", hex(&sha1(&sums)));
    assert_eq!(counts, [0, 0, 60, 54, 0]);
    let names = hex(&sha1(refused.join("\n").as_bytes()));
    assert_eq!(names, "93243f75d585a5b5a9e7cd2d6a713539bc57443c");
    // **Never changes,** as the files in `tests/data` do not: all shapes of all blocks, one behind the other.
    assert_eq!(
        hex(&sha1(&sums)),
        "46472bdedf690e3ec2d5dc47d6fec9794c359f13"
    );
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// The way from what somebody has passed on, and what the person is told.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_told_and_what_is_refused() {
    let path = std::env::var_os("TMDS_ROM").map(PathBuf::from);
    let bytes = std::fs::read(path.expect("TMDS_ROM is not set")).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let read = |name: &str| match vfs.read_path(name) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    use Environment::{Desert, Rally, Stadium};
    let lifted = |rule, env, id, cells, cm| {
        let cm = heights(cells, cm);
        lift_block(rule, &library.catalog, env, id, &cm, &read)
    };
    let hill: Heights = |k, n| round(k[0], n[0]) / 10;
    let told = |env, id, cells, cm| lifted(1, env, id, cells, cm).unwrap().told;
    // Two forms, one that is the same at both heights, and one that is always raised.
    let has = |env, id| {
        let made = lifted(1, env, id, [1, 1], hill).unwrap();
        (made.ground.is_some(), made.raised.is_some())
    };
    assert_eq!(
        [has(Stadium, 2), has(Rally, 2)],
        [(true, true), (true, false)]
    );
    // The straight lies at 0, with kerbs of 1.15 m. At 11 m it is low enough for the game by itself, and its kerbs are not.
    let t = told(Stadium, 2, [1, 1], |k, n| round(k[0], n[0]));
    assert_eq!((t.highest, t.lowest, t.is_too_high), (1115, 0, false));
    let t = told(Stadium, 2, [1, 1], |k, n| round(k[0], n[0]) * 11 / 10);
    assert!(t.is_too_high && t.highest == 1215);
    // A dip is there one level up only. Rally's castle road is 3 m above its pillar.
    let t = told(Stadium, 2, [1, 1], |k, n| -round(k[0], n[0]) / 5);
    assert_eq!((t.lowest, t.is_in_its_pillar), (-200, false));
    let castle = |deep: Heights| told(Rally, 0x2d, [1, 1], deep).is_in_its_pillar;
    assert!(!castle(|k, n| -round(k[0], n[0]) / 5) && castle(|k, n| -round(k[0], n[0]) / 2));
    // So a dip is there for the first two of these and not for Rally's plain road, which is the same at both heights.
    let dips = |env, id| {
        let piece = &library.catalog.env(env).pieces[&id];
        can_dip(env, piece)
    };
    assert_eq!(
        [dips(Stadium, 2), dips(Rally, 0x2d), dips(Rally, 2)],
        [true, true, false]
    );
    // What it does not know, and what does not fit.
    let refused = |r: Result<_, LiftError>| r.map(|_: Lifted| ()).unwrap_err();
    assert_eq!(
        refused(lifted(2, Stadium, 2, [1, 1], hill)),
        LiftError::Rule(2)
    );
    assert_eq!(
        refused(lifted(0, Desert, 2, [1, 1], hill)),
        LiftError::Rule(0)
    );
    assert_eq!(
        refused(lifted(1, Stadium, 254, [1, 1], hill)),
        LiftError::NoSuchBlock(254)
    );
    let of_two = refused(lifted(1, Stadium, 2, [2, 1], hill));
    assert_eq!(
        of_two,
        LiftError::Points {
            cells: [1, 1],
            found: 153
        }
    );
}

/// Another ground on the fields of every block: strips, single fields, and something else on each.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_can_have_another_ground() {
    let path = std::env::var_os("TMDS_ROM").map(PathBuf::from);
    let bytes = std::fs::read(path.expect("TMDS_ROM is not set")).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let catalog = &library.catalog;
    let read = |name: &str| match vfs.read_path(name) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    type Fields = fn(usize, usize) -> Option<Ground>;
    let patterns: [(&str, Fields); 3] = [
        ("a strip", |i, _| (i % 8 == 3).then_some(Ground::Boost)),
        ("one field", |i, j| {
            ((i, j) == (3, 4)).then_some(Ground::Sand)
        }),
        ("mixed", |i, j| {
            Ground::ALL.get((i * 5 + j * 3) % 8).copied()
        }),
    ];
    let (mut sums, mut refused) = (Vec::new(), Vec::new());
    for (what, of) in patterns {
        for env in Environment::ALL {
            let (mut before, mut triangles, mut near) = (Vec::new(), Vec::new(), Vec::new());
            // How much is seen with another ground, how much is driven on, in m2, and the block.
            let mut together: Vec<(i64, i64, u8)> = Vec::new();
            let all = catalog.env(env).pieces_in_walk_order().into_iter();
            for p in all.filter(|p| p.list == PieceList::TopFolder) {
                let shape = catalog.shape(p).expect("a footprint");
                let cells = [shape.sx(), shape.sz()];
                let wide = usize::from(cells[1]) * FIELDS;
                let of: Vec<_> = (0..fields(cells)).map(|n| of(n / wide, n % wide)).collect();
                let level = vec![0; points(cells)];
                let change = Change {
                    lift_rule: 1,
                    cm: &level,
                    grounds: Some((1, &of)),
                    holes: None,
                };
                let made = match change_block(&change, catalog, env, p.id, &read) {
                    Ok(made) => made,
                    Err(LiftError::Shape(ShapeError::TooManyTriangles(_)) | LiftError::TooMany) => {
                        refused.push(format!("{what}: {env:?} {:#04x}", p.id));
                        continue;
                    }
                    Err(e) => panic!("{what}, {env:?} {:#04x}: {e}", p.id),
                };
                let lift = Lift::new(cells, &level).unwrap();
                let grounds = Grounds::new(cells, &of).unwrap();
                for (shape, form) in [&made.ground, &made.raised].into_iter().zip(forms(env, p)) {
                    let (Some(shape), Some(form)) = (shape, form) else {
                        continue;
                    };
                    sums.extend(shape.sum());
                    assert_eq!(shape.missing_in_grid(), Some(0), "{form:?}");
                    let crack = crack_in(shape, &lift);
                    assert!(crack <= 8, "{what}, {form:?}: {crack}");
                    let base = read(&collision_file(&form.model)).unwrap();
                    let base = Hzc::parse(&base).unwrap();
                    before.push(base.triangles.len());
                    triangles.push(shape.mesh().triangles.len());
                    let Ok(look) = read(&model_file(&form.model)) else {
                        continue;
                    };
                    let look = look_pieces(&Nsbmd::parse(&look).unwrap()).unwrap();
                    let look = change_look(
                        &look,
                        &base,
                        &lift,
                        (&grounds).into(),
                        form.is_on_the_ground,
                    );
                    let look = look.unwrap();
                    near.push(look.len());
                    let driven = changed(shape, &grounds_of(&of, cells));
                    together.push((painted(&look), driven, p.id));
                }
            }
            let sum = |k: fn(&(i64, i64, u8)) -> i64| together.iter().map(k).sum::<i64>();
            let (driven, seen) = (sum(|t| t.1), sum(|t| t.0));
            // In some blocks the game shows the road somewhere else than it is driven on.
            let mut hidden: Vec<u8> = together
                .iter()
                .filter(|t| t.0 * 10 < t.1 * 9)
                .map(|t| t.2)
                .collect();
            hidden.dedup();
            println!(
                "{what}, {env:?}: triangles half {} of {} before, most {}; seen half {}, most {}; driven on {driven} m2, seen {seen} m2; not seen everywhere in {} blocks: {hidden:02x?}",
                half(&mut triangles),
                half(&mut before),
                largest(&triangles),
                half(&mut near),
                largest(&near),
                hidden.len()
            );
            assert!(seen * 100 > driven * 85);
        }
    }
    let count = |what: &str| refused.iter().filter(|r| r.starts_with(what)).count();
    let counts = patterns.map(|(what, _)| count(what));
    let names = hex(&sha1(refused.join("\n").as_bytes()));
    println!(
        "grounds refused {counts:?} {names}, all of it {}",
        hex(&sha1(&sums))
    );
    // Only with something else on each field, and only large ones.
    assert_eq!(counts, [0, 0, 23]);
    assert_eq!(names, "1d029a17c6a75a8f2555efad9ab3cad28596cc63");
    // **Never changes.**
    assert_eq!(
        hex(&sha1(&sums)),
        "1a5c34caac095ed589f22f2ea8953c1d6b49b40c"
    );
    // Every picture is there, and as large as somebody has said.
    for env in Environment::ALL {
        for ground in Ground::ALL {
            let p = GroundPicture::of(env, ground);
            assert!(read(&model_file(p.model)).is_ok(), "{}", p.model);
        }
    }
}

/// By its place in m: the ground of a field.
fn grounds_of(all: &[Option<Ground>], cells: [u8; 2]) -> impl Fn(f64, f64) -> Option<Ground> {
    let n = cells.map(|c| usize::from(c) * FIELDS);
    let from = 16.0 - 32.0 * f64::from(cells[0]);
    move |x, z| {
        let k = |p: f64, n: usize| ((p / 4.0).floor().max(0.0) as usize).min(n - 1);
        all[k(x - from, n[0]) * n[1] + k(z + 16.0, n[1])]
    }
}

/// How much of a shape has the ground of its field, in m2 as seen from above. Everything that is flatter than 60 degrees and looks up has to have it, and nothing that is steeper.
fn changed(shape: &Shape, of: &dyn Fn(f64, f64) -> Option<Ground>) -> i64 {
    let mesh = shape.mesh();
    let mut sum = 0.0;
    for (t, s) in mesh.triangles.iter().zip(&mesh.surfaces) {
        let [a, b, c] = t.map(|c| mesh.vertices[usize::from(c)].map(|v| f64::from(v) / 4096.0));
        let [u, v]: [[f64; 3]; 2] = [b, c].map(|p| std::array::from_fn(|k| p[k] - a[k]));
        let front: [f64; 3] = std::array::from_fn(|k| {
            let (l, m) = ((k + 1) % 3, (k + 2) % 3);
            u[l] * v[m] - u[m] * v[l]
        });
        let long = front.iter().map(|v| v * v).sum::<f64>().sqrt();
        let here = of((a[0] + b[0] + c[0]) / 3.0, (a[2] + b[2] + c[2]) / 3.0);
        // Slivers can lie on the other side of a line, by 2 cm.
        let (Some(here), true) = (here, long > 0.1) else {
            continue;
        };
        if front[1] > 0.51 * long && !matches!(s, 9 | 10) {
            assert_eq!(*s, here.surface(), "{a:?} {b:?} {c:?}");
            sum += front[1] / 2.0;
        }
    }
    sum.round() as i64
}

fn painted(look: &[tmds_core::blocks::lift::LookPiece]) -> i64 {
    let mut sum = 0.0;
    for p in look.iter().filter(|p| p.ground.is_some()) {
        let c = |k: usize| p.corners[k].at.map(|v| f64::from(v) / 4096.0);
        for k in 1..p.corners.len() - 1 {
            let (a, b, d) = (c(0), c(k), c(k + 1));
            sum += ((b[2] - a[2]) * (d[0] - a[0]) - (b[0] - a[0]) * (d[2] - a[2])) / 2.0;
        }
    }
    sum.round() as i64
}

/// Holes in every block that has a form one level up: across, in the middle, and at a border.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_can_have_holes() {
    let path = std::env::var_os("TMDS_ROM").map(PathBuf::from);
    let bytes = std::fs::read(path.expect("TMDS_ROM is not set")).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let catalog = &library.catalog;
    let read = |name: &str| match vfs.read_path(name) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    type Taken = fn(usize, usize) -> bool;
    let patterns: [(&str, Taken); 3] = [
        ("across", |i, _| i == 3 || i == 4),
        ("four fields", |i, j| {
            (3..5).contains(&i) && (3..5).contains(&j)
        }),
        ("at a border", |i, j| i == 0 && j % 2 == 0),
    ];
    let mut sums = Vec::new();
    let mut nothing_left = Vec::new();
    for (what, of) in patterns {
        let (mut forms_with, mut in_pillars) = (0, 0);
        for env in Environment::ALL {
            let all = catalog.env(env).pieces_in_walk_order().into_iter();
            for p in all.filter(|p| p.list == PieceList::TopFolder) {
                let shape = catalog.shape(p).expect("a footprint");
                let cells = [shape.sx(), shape.sz()];
                let wide = usize::from(cells[1]) * FIELDS;
                let of: Vec<bool> = (0..fields(cells)).map(|n| of(n / wide, n % wide)).collect();
                let level = vec![0; points(cells)];
                let whole = lift_block(1, catalog, env, p.id, &level, &read).unwrap();
                let change = Change {
                    lift_rule: 1,
                    cm: &level,
                    grounds: None,
                    holes: Some((1, &of)),
                };
                let made = match change_block(&change, catalog, env, p.id, &read) {
                    Ok(made) => made,
                    Err(LiftError::NothingLeft) => {
                        nothing_left.push(format!("{what} {env:?} {:#04x}", p.id));
                        continue;
                    }
                    Err(e) => panic!("{what}, {env:?} {:#04x}: {e}", p.id),
                };
                in_pillars += usize::from(p.combo_parts.is_some() && made.raised.is_some());
                let holes = Holes::new(cells, &of).unwrap();
                for (k, form) in forms(env, p).into_iter().enumerate() {
                    let Some(form) = form else { continue };
                    let shapes =
                        |l: &Lifted| [l.ground.clone(), l.raised.clone()][k].clone().unwrap();
                    let (made, whole) = (shapes(&made), shapes(&whole));
                    if form.is_on_the_ground {
                        assert!(made.bytes() == whole.bytes(), "{what}, {form:?}");
                        continue;
                    }
                    forms_with += 1;
                    sums.extend(made.sum());
                    assert_eq!(made.missing_in_grid(), Some(0), "{form:?}");
                    let lift = Lift::new(cells, &level).unwrap();
                    // Nothing reaches into a hole by more than the 2 cm that count as its line, and the rest is as much as before.
                    let of_hole = |x: f64, z: f64| {
                        let k = |p: f64, n: u8| {
                            ((p / 4.0).floor().max(0.0) as usize).min(usize::from(n) * FIELDS - 1)
                        };
                        let x = k(x - 16.0 + 32.0 * f64::from(cells[0]), cells[0]);
                        of[x * wide + k(z + 16.0, cells[1])]
                    };
                    let mesh = made.mesh();
                    for t in &mesh.triangles {
                        let c =
                            t.map(|c| mesh.vertices[usize::from(c)].map(|v| f64::from(v) / 4096.0));
                        let m = [0, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
                        let near = |p: f64| (p / 4.0 - (p / 4.0).round()).abs() * 4.0 < 0.021;
                        assert!(
                            near(m[0]) || near(m[1]) || !of_hole(m[0], m[1]),
                            "{form:?} {c:?}"
                        );
                    }
                    assert!(crack_in(&made, &lift) <= 8, "{what}, {form:?}");
                    // The look has a rim of 30 cm, and nothing else is new in it.
                    let Ok(look) = read(&model_file(&form.model)) else {
                        continue;
                    };
                    let before = look_pieces(&Nsbmd::parse(&look).unwrap()).unwrap();
                    let base = Hzc::parse(&read(&collision_file(&form.model)).unwrap()).unwrap();
                    let fields = Fields {
                        grounds: None,
                        holes: Some(&holes),
                    };
                    let look = change_look(&before, &base, &lift, fields, false).unwrap();
                    for p in look.iter().filter(|p| p.is_side) {
                        let y = |k: usize| p.corners[k].at[1];
                        assert_eq!([y(1) - y(2), y(0) - y(3)], [1228, 1228]);
                    }
                }
            }
        }
        println!("holes, {what}: {forms_with} forms, {in_pillars} blocks with a pillar under them");
    }
    assert!(nothing_left.is_empty());
    println!(
        "holes: nothing left of {nothing_left:?}, all of it {}",
        hex(&sha1(&sums))
    );
    // **Never changes.**
    assert_eq!(
        hex(&sha1(&sums)),
        "5e6274e5f6533821006711a276067e37a1ede029"
    );
}
