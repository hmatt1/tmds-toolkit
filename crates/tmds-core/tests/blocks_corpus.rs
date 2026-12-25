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
        for e in Environment::ALL {
            let pieces = catalog.env(e).pieces.values();
            for p in pieces.filter(|p| p.list == PieceList::TopFolder) {
                let on = Footprint::of(catalog, p).expect("its cells");
                for (_, mesh) in games_shapes(vfs, p, e) {
                    shapes += 1;
                    for f in findings_of(&mesh, Some(&on), 372) {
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
        assert_eq!(
            Environment::ALL.map(|e| games.triangles(e).0),
            [360, 372, 197]
        );
        let (mut told, mut refused, mut small) = (0, 0, 0);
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
                }
            }
        }
        eprintln!(
            "{told} shapes of the game told, {refused} cannot be made, {small} are too small"
        );
        assert!(told > 540 && refused < 20);
        let first = BlockName {
            environment: Environment::Stadium,
            id: 2,
        };
        for n in 1..24 {
            let (c, t) = field(n, 0);
            let shape = Shape::build(&c, &t, None).unwrap().0;
            assert_eq!(games.copied_from(&shape, first), None, "{n}");
        }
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
        let (mut fit, mut one) = (0, 0);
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
                let _ = findings(&shape, None, 372);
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
