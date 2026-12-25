//! The lifting rule on all 314 blocks of the editor (`docs/studio/block-editor.md` 2). Ignored by default: it needs the ROM, `TMDS_ROM=<rom> cargo test -p tmds-core --test
//! lift_corpus -- --include-ignored --nocapture`.

use std::path::PathBuf;

use tmds_core::blocks::lift::{Corner, FIELDS, LookPiece, Piece, look_pieces, points};
use tmds_core::blocks::{Lift, MAX_TRIANGLES, lift_ground, lift_look};
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Environment, PieceList, collision_file, low_model, model_file};
use tmds_core::rom::{Rom, sha1};
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;

/// Heights by where a point is, 0 to 1 along each side of the footprint.
fn lift(cells: [u8; 2], cm: &dyn Fn(f64, f64) -> f64) -> Lift {
    let n = cells.map(|c| usize::from(c) * FIELDS);
    let at = |k: usize, n: usize| k as f64 / n as f64;
    let all = (0..=n[0]).flat_map(|i| (0..=n[1]).map(move |j| (i, j)));
    let all: Vec<i16> = all
        .map(|(i, j)| cm(at(i, n[0]), at(j, n[1])).round() as i16)
        .collect();
    assert_eq!(all.len(), points(cells));
    Lift::new(cells, &all).unwrap()
}

fn round(t: f64) -> f64 {
    0.5 - 0.5 * (2.0 * std::f64::consts::PI * t).cos()
}

type Heights = fn(f64, f64) -> f64;
/// Along each of the two ways, in both ways at once, and one side up.
const LIFTS: [(&str, Heights); 4] = [
    ("hill along x, 1 m", |x, _| 100.0 * round(x)),
    ("hill along z, 3 m", |_, z| 300.0 * round(z)),
    ("round hill, 2 m", |x, z| 200.0 * round(x) * round(z)),
    ("bank, 2 m", |x, z| {
        (25.0 * round(x)).round() * 8.0 * (z * 8.0).floor() / 8.0
    }),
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

#[derive(Default)]
struct Numbers {
    done: usize,
    refused: Vec<String>,
    cracks: Vec<(i64, String)>,
    triangles: Vec<(usize, String)>,
    polygons: Vec<usize>,
    far: Vec<usize>,
    missing: usize,
    /// In what is driven on.
    ground: Vec<(i64, String)>,
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_can_be_lifted() {
    let path = std::env::var_os("TMDS_ROM")
        .map(PathBuf::from)
        .expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let read = |name: &str| vfs.read_path(name).ok();
    let mut sums = Vec::new();
    for (what, heights) in LIFTS {
        for env in Environment::ALL {
            let mut n = Numbers::default();
            let mut blocks = 0;
            let all = library.catalog.env(env).pieces_in_walk_order();
            for p in all.into_iter().filter(|p| p.list == PieceList::TopFolder) {
                blocks += 1;
                let shape = library.catalog.shape(p).expect("a footprint");
                let full = lift([shape.sx(), shape.sz()], &heights);
                let ground = p.ground_model(env).map(|m| (m, true));
                let raised = p.raised_models(env).into_iter().map(|m| (m, false));
                for (m, stands) in ground.into_iter().chain(raised) {
                    let name = format!("{:#04x} {m}", p.id);
                    if let Some(b) = read(&collision_file(&m)) {
                        let base = Hzc::parse(&b).unwrap();
                        match lift_ground(&base, &full, stands, None) {
                            Ok((made, _)) => {
                                sums.extend(made.sum());
                                let mesh = made.mesh();
                                let corner = |c: &u16| Corner {
                                    at: mesh.vertices[usize::from(*c)],
                                    with: [],
                                };
                                let pieces = mesh.triangles.iter().map(|t| Piece::<0> {
                                    of: 0,
                                    corners: t.iter().map(corner).collect(),
                                    is_side: false,
                                });
                                let pieces: Vec<_> = pieces.collect();
                                n.ground.push((widest_crack(&pieces, &full), name.clone()));
                                n.missing += made.missing_in_grid().unwrap_or(usize::MAX);
                                n.triangles
                                    .push((made.mesh().triangles.len(), name.clone()));
                            }
                            Err(e) => n.refused.push(format!("{name}: {e}")),
                        }
                    }
                    let look = |m: &str, lift: &Lift| -> Option<Vec<LookPiece>> {
                        let file = Nsbmd::parse(&read(&model_file(m))?).unwrap();
                        let before = look_pieces(&file).unwrap_or_else(|e| panic!("{m}: {e}"));
                        Some(lift_look(&before, lift, stands).expect("few enough"))
                    };
                    let near = look(&m, &full).expect("its model");
                    n.cracks.push((widest_crack(&near, &full), name.clone()));
                    n.polygons.push(near.len());
                    if let Some(far) = look(&low_model(&m), &full.for_the_distance()) {
                        n.far.push(far.len());
                    }
                    n.done += 1;
                }
            }
            for v in [&mut n.polygons, &mut n.far] {
                v.sort_unstable();
            }
            n.triangles.sort();
            n.cracks.sort();
            n.ground.sort();
            let half = |v: &[usize]| v[v.len() / 2];
            let few = |most: usize| n.triangles.iter().filter(|t| t.0 <= most).count();
            // What is driven on has no crack through which a wheel could look, and nothing is missing where a wheel looks for it. The look may have some of 5 cm, where a fold is
            // left out that nobody sees.
            assert!(n.ground.last().unwrap().0 <= 8 && n.missing == 0, "{what}");
            assert!(n.cracks.last().unwrap().0 <= 205, "{what}");
            println!(
                "{what}, {env:?}: {blocks} blocks, {} forms; refused {}",
                n.done,
                n.refused.len()
            );
            println!(
                "  to drive on: half have up to {}, most {:?}; up to 372: {}, up to {MAX_TRIANGLES}: {}; missing in the grid {}",
                n.triangles[n.triangles.len() / 2].0,
                n.triangles.last().unwrap(),
                few(372),
                few(MAX_TRIANGLES),
                n.missing
            );
            println!(
                "  seen: half {}, most {}; up to 120: {}; far: half {}, most {}; widest cracks, 1/4096 m: {:?}, in the ground {:?}",
                half(&n.polygons),
                n.polygons.last().unwrap(),
                n.polygons.iter().filter(|p| **p <= 120).count(),
                half(&n.far),
                n.far.last().unwrap(),
                &n.cracks[n.cracks.len() - 3..],
                &n.ground[n.ground.len() - 4..]
            );
        }
    }
    // **Never changes,** as the files in `tests/data` do not: all shapes of all blocks, one behind the other.
    let sum: String = sha1(&sums).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(sum, "6661d246fdc886956ba65ac695d699503a16252f");
}
