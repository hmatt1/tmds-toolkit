//! Blocks of one's own beside those of the game (`docs/studio/own-blocks.md` 5): `TMDS_ROM=<rom> cargo test -p tmds-core --test blocks_corpus -- --include-ignored`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use tmds_core::blocks::*;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

fn with_game<T>(f: impl FnOnce(&Vfs<'_>, &TrackLibrary) -> T) -> T {
    let path = std::env::var_os("TMDS_ROM").filter(|v| !v.is_empty());
    let path =
        path.expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    f(&vfs, &TrackLibrary::from_rom(&rom, &vfs).expect("library"))
}

type Given = (Vec<[i32; 3]>, Vec<([u32; 3], i16)>);

/// A field of n x n squares over a cell, with a hill in it.
fn field(n: i32, seed: i32) -> Given {
    let at = |i: i32| (2 * i - n) * 65_536 / n;
    let high = |x: i32, z: i32| (x * (n - x) * z * (n - z)) % 241 * 97 + seed;
    let corners = (0..=n).flat_map(|x| (0..=n).map(move |z| [at(x), high(x, z), at(z)]));
    let mut triangles = Vec::new();
    for x in 0..n {
        for z in 0..n {
            let a = (x * (n + 1) + z) as u32;
            let (b, c, d) = (a + 1, a + n as u32 + 2, a + n as u32 + 1);
            triangles.extend([([a, b, c], 0), ([a, c, d], 1)]);
        }
    }
    (corners.collect(), triangles)
}

/// The findings are worth something only if the game's own blocks have few. **Its blocks with a hole in them are found by it.**
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_own_shapes_have_little_to_say() {
    with_game(|vfs, library| {
        let catalog = &library.catalog;
        let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut shapes = 0;
        let mut counted = [Vec::new(), Vec::new(), Vec::new()];
        for e in Environment::ALL {
            for p in catalog.env(e).pieces.values() {
                let all = games_shapes(vfs, p, e);
                counted[e.index()].extend(all.iter().map(|m| m.1.triangles.len()));
            }
            let pieces = catalog.env(e).pieces.values();
            for p in pieces.filter(|p| p.list == PieceList::TopFolder) {
                let on = Footprint::of(catalog, p).expect("its cells");
                for (_, mesh) in games_shapes(vfs, p, e) {
                    shapes += 1;
                    for f in findings_of(&mesh, &on, e) {
                        let name = p.tp_name.clone().unwrap_or_default();
                        found.entry(f.code()).or_default().push(name);
                    }
                }
            }
        }
        let counts: Vec<(&str, usize)> = found.iter().map(|(k, v)| (*k, v.len())).collect();
        eprintln!("{shapes} shapes: {counts:?}");
        assert_eq!(shapes, 474);
        assert!(!found.contains_key("outside") && !found.contains_key("many_triangles"));
        // The numbers that a shape is told beside.
        for (i, all) in counted.iter_mut().enumerate() {
            all.sort_unstable();
            assert_eq!(
                (all[all.len() - 1], all[all.len() / 2]),
                (MOST_TRIANGLES[i], HALF_HAVE[i])
            );
        }
        assert!(found["too_high"].len() <= 3 && found["only_from_below"].len() <= 12);
        assert!(found["cracks"].len() <= 15);
        let holes = &found["holes"];
        for e in Environment::ALL {
            let pieces = catalog.env(e).pieces.values();
            let names = pieces.filter_map(|p| p.tp_name.as_deref());
            for name in names.filter(|n| n.contains("ObstacleHole") && !n.contains("Slope")) {
                assert!(holes.iter().any(|h| h == name), "{name}: {holes:?}");
            }
        }
    });
}

/// Which triangles are the game's: every shape of the game is told as its own block's, and made-up ones never are.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_made_from_the_games_is_told() {
    with_game(|vfs, library| {
        let catalog = &library.catalog;
        let games = GamesShapes::read(vfs, catalog);
        let (mut told, mut refused, mut small, mut hills, mut lifted) = (0, 0, 0, 0, 0);
        for e in Environment::ALL {
            for p in catalog.env(e).pieces.values() {
                let block = BlockName {
                    environment: e,
                    id: p.id,
                };
                for (_, mesh) in games_shapes(vfs, p, e) {
                    let triangles = mesh.triangles.iter().zip(0..);
                    let triangles =
                        triangles.map(|(t, i)| (t.map(u32::from), mesh.surface(i).max(-1)));
                    // Some of the game's are odd, with one triangle twice.
                    let Ok((shape, _)) =
                        Shape::build(&mesh.vertices, &triangles.collect::<Vec<_>>(), None)
                    else {
                        refused += 1;
                        continue;
                    };
                    let copied = games.copied_from(&shape, block);
                    // A flat square is nobody's.
                    if shape.mesh().triangles.len() < COPIED_FROM {
                        assert_eq!(copied, None);
                        small += 1;
                        continue;
                    }
                    let c = copied.unwrap_or_else(|| panic!("{block}"));
                    assert_eq!((c.block, c.same), (block, c.of));
                    told += 1;
                    // A hill made of it: every corner at another height, and each triangle folded into four. No triangle is left as it was.
                    let mut corners = mesh.vertices.clone();
                    let mut folded = Vec::new();
                    for (t, s) in mesh.triangles.iter().zip(0..) {
                        let middle = |a: u16, b: u16| -> [i32; 3] {
                            let (a, b) =
                                (mesh.vertices[usize::from(a)], mesh.vertices[usize::from(b)]);
                            std::array::from_fn(|k| (a[k] + b[k]) / 2)
                        };
                        let from = corners.len() as u32;
                        corners.extend([
                            middle(t[0], t[1]),
                            middle(t[1], t[2]),
                            middle(t[2], t[0]),
                        ]);
                        let [a, b, c] = t.map(u32::from);
                        let (d, e, f) = (from, from + 1, from + 2);
                        let surface = mesh.surface(s).max(-1);
                        folded.extend(
                            [[a, d, f], [d, b, e], [f, e, c], [d, e, f]].map(|t| (t, surface)),
                        );
                    }
                    for c in &mut corners {
                        c[1] += 8192 + (c[0] / 7 + c[2] / 5) % 9000;
                    }
                    if let Ok((hill, _)) = Shape::build(&corners, &folded, None) {
                        hills += 1;
                        if let Some(c) = games.copied_from(&hill, block) {
                            assert!(!c.is_exact() && c.is_lifted(), "{block}");
                            lifted += 1;
                        }
                    }
                }
            }
        }
        eprintln!(
            "{told} shapes of the game told, {refused} cannot be made, {small} are too small"
        );
        eprintln!("{lifted} of {hills} are told when they are lifted and folded");
        assert!(told > 540 && refused < 20 && hills > 500 && 100 * lifted > 90 * hills);
        let first = BlockName {
            environment: Environment::Stadium,
            id: 2,
        };
        // What somebody makes without having seen a file of the game: round numbers, as every program gives them, flat, in steps, as boxes, and by chance.
        let mut made = 0;
        let mut most = 0;
        let mut look = |c: &[[i32; 3]], t: &[([u32; 3], i16)]| {
            let shape = Shape::build(c, t, None).unwrap().0;
            assert_eq!(games.copied_from(&shape, first), None);
            most = most.max(shape.mesh().triangles.len());
            made += 1;
        };
        for n in 1..=32 {
            for height in [0, 1, 2] {
                let (mut c, mut t) = field(n, 0);
                c.iter_mut()
                    .enumerate()
                    .for_each(|(i, c)| c[1] = i as i32 % (height + 1) * 4096);
                look(&c, &t);
                // The squares cut the other way.
                for two in t.as_chunks_mut::<2>().0 {
                    let [a, b, c, d] = [two[0].0[0], two[0].0[1], two[0].0[2], two[1].0[2]];
                    (two[0].0, two[1].0) = ([a, b, d], [b, c, d]);
                }
                look(&c, &t);
            }
        }
        for size in 1..=16 {
            for high in 1..=8 {
                let c: Vec<[i32; 3]> = (0..8)
                    .map(|i| {
                        [
                            if i & 1 == 0 { -size } else { size },
                            if i & 2 == 0 { 0 } else { high },
                            if i & 4 == 0 { -size } else { size },
                        ]
                        .map(|v| v * 4096)
                    })
                    .collect();
                let faces = [
                    [0, 1, 3, 2],
                    [4, 6, 7, 5],
                    [0, 4, 5, 1],
                    [2, 3, 7, 6],
                    [0, 2, 6, 4],
                    [1, 5, 7, 3],
                ];
                let t: Vec<_> = faces
                    .iter()
                    .flat_map(|&[a, b, c, d]| [([a, b, c], 0), ([a, c, d], 0)])
                    .collect();
                look(&c, &t);
            }
        }
        let mut seed = 9u64;
        for step in [4096 * 8, 4096 * 4, 4096, 1024] {
            for _ in 0..200 {
                let mut next = |n: i32| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    (seed >> 33) as i32 % n
                };
                let c: Vec<[i32; 3]> = (0..60)
                    .map(|_| {
                        [
                            next(131_073) / step * step - 65_536,
                            next(32_769) / step * step,
                            next(131_073) / step * step - 65_536,
                        ]
                    })
                    .collect();
                let t: Vec<_> = (0..20)
                    .map(|i| ([3 * i, 3 * i + 1, 3 * i + 2], 0))
                    .collect();
                look(&c, &t);
            }
        }
        eprintln!("{made} made-up shapes, up to {most} triangles: none is the game's");
    });
}

/// A file for each of the editor's 314 blocks fits, and not with another size, for a pillar, or raised where there is only one shape.
#[test]
#[ignore = "needs TMDS_ROM"]
fn files_fit_the_editors_blocks() {
    with_game(|_, library| {
        let catalog = &library.catalog;
        let (c, t) = field(2, 0);
        let part = Part {
            shape: Some(Shape::build(&c, &t, None).unwrap().0),
            ..Part::default()
        };
        let (mut fit, mut one, mut same) = (0, 0, 0);
        for environment in Environment::ALL {
            for p in catalog.env(environment).pieces.values() {
                let own = OwnBlock {
                    environment,
                    stands_for: p.id,
                    ground: part.clone(),
                    raised: Part::default(),
                };
                let size = catalog.shape(p).unwrap().size;
                let file = BlockFile::new(own, BlockId([0; 8]), "A", size);
                assert_eq!(BlockFile::read(&file.write().unwrap()).as_ref(), Ok(&file));
                if p.list != PieceList::TopFolder {
                    assert!(matches!(file.fits(catalog), Err(FileError::NoSuchBlock(_))));
                    continue;
                }
                assert_eq!(file.fits(catalog), Ok(()));
                fit += 1;
                // From the size alone the cells are the same, but for those that some forms leave free.
                let (exact, whole) = (Footprint::of(catalog, p).unwrap(), Footprint::of_size(size));
                let has_free = catalog.shape(p).unwrap().has_holes();
                assert!(whole.holds_all_of(&exact), "{environment:?} {:#x}", p.id);
                same += usize::from(exact.holds_all_of(&whole));
                assert!(
                    has_free || exact.holds_all_of(&whole),
                    "{environment:?} {:#x}",
                    p.id
                );
                let mut other = file.clone();
                other.size[1] += 1;
                assert!(matches!(
                    other.fits(catalog),
                    Err(FileError::OtherSize { .. })
                ));
                let mut both = file.clone();
                both.block = Arc::new(OwnBlock {
                    raised: part.clone(),
                    ..OwnBlock::clone(&file.block)
                });
                assert_eq!(both.fits(catalog).is_err(), p.has_one_shape());
                one += usize::from(p.has_one_shape());
            }
        }
        assert_eq!((fit, one), (314, 314 - 155));
        eprintln!("{same} of 314 have every cell of their size");
    });
}

/// How long the steps take that an editor does while somebody drags a hill. Prints; the bounds are loose, for a busy computer.
#[test]
#[ignore = "needs TMDS_ROM"]
fn how_long_a_change_takes() {
    with_game(|vfs, library| {
        let source = TrackSource::with_track_table().into_iter().find(|s| {
            let t = library.load(vfs, s, PlaceOptions::default()).unwrap();
            let p = &t.placement;
            p.environment == Environment::Stadium && p.pieces.iter().any(|p| p.id == 2 && !p.raised)
        });
        let track = library
            .load(vfs, &source.unwrap(), PlaceOptions::default())
            .unwrap();
        for n in [7, 22, 32] {
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            let mut count = 0;
            for seed in 0..30 {
                let (c, t) = field(n, seed);
                count = t.len();
                let at = Instant::now();
                let shape = Shape::build(&c, &t, None).unwrap().0;
                times[0].push(at.elapsed());
                let at = Instant::now();
                let _ = findings(&shape, &Footprint::of_size([1, 1, 1]), Environment::Stadium);
                times[1].push(at.elapsed());
                let ground = Part {
                    shape: Some(shape),
                    ..Part::default()
                };
                let own = OwnBlock {
                    environment: Environment::Stadium,
                    stands_for: 2,
                    ground,
                    raised: Part::default(),
                };
                let at = Instant::now();
                let worn = track.wearing(library, vfs, &[Arc::new(own)]).unwrap();
                times[2].push(at.elapsed());
                assert!(worn.placement.has_own_ground());
            }
            let [build, find, wear] = times.map(|mut t| {
                t.sort_unstable();
                (t[t.len() / 2], t[t.len() - 1])
            });
            eprintln!(
                "{count} triangles: build {build:?}, findings {find:?}, wearing {wear:?} on {} pieces (half take less, all less)",
                track.placement.pieces.len()
            );
            assert!(build.0.as_millis() < 200 && wear.0.as_millis() < 200);
        }
    });
}
