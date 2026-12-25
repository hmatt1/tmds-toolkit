//! Custom tracks made from the ROM's own 123 `Track` tables by the test-only encoder: decoded, placed and compared with
//! the built-in track they came from, bare and out of a save image. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test custom_corpus -- --include-ignored`. When included and `TMDS_ROM` is
//! missing they fail, never pass. No value read from the ROM is written into this file.

#[path = "common/custom.rs"]
mod custom;

use std::path::PathBuf;
use std::sync::OnceLock;

use custom::{Image, Packed};
use tmds_core::custom::{CustomTrack, Missing, PackedTrack, missing};
use tmds_core::pieces::Role;
use tmds_core::rom::Rom;
use tmds_core::save::SaveFile;
use tmds_core::tracks::{
    CustomSource, Medals, PlaceOptions, Placement, TimeOfDay, Track, TrackKind, TrackLibrary,
    TrackSource,
};
use tmds_core::vfs::Vfs;

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        let bytes = BYTES.get_or_init(|| {
            let path = std::env::var_os("TMDS_ROM")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
            std::fs::read(path).expect("reading TMDS_ROM")
        });
        Rom::open(bytes).expect("TMDS_ROM is the supported ROM")
    })
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).expect("VFS")
}

fn library() -> &'static TrackLibrary {
    static L: OnceLock<TrackLibrary> = OnceLock::new();
    L.get_or_init(|| TrackLibrary::from_rom(rom(), &vfs()).expect("library"))
}

fn tracks() -> &'static Vec<Track> {
    static T: OnceLock<Vec<Track>> = OnceLock::new();
    T.get_or_init(|| {
        let vfs = vfs();
        let all: Vec<Track> = TrackSource::with_track_table()
            .iter()
            .map(|s| {
                library()
                    .load(&vfs, s, PlaceOptions::default())
                    .unwrap_or_else(|e| panic!("{}: {e}", s.name()))
            })
            .collect();
        assert_eq!(all.len(), 123);
        all
    })
}

/// A built-in track as its author would have saved it, with goals of its own.
fn saved(t: &Track) -> Packed {
    let author = t.table.author_time_or_zero().max(1 << 12);
    Packed {
        platform: t.source.kind == TrackKind::Platform,
        laps: t.table.lap_count,
        environment: t.table.environment.index() as u8,
        time_of_day: t.table.time_of_day.index(),
        times: [author, author + 7, author + 900, author + 50_000],
        retries: [3, 5, 8, 200],
        pieces: t
            .table
            .pieces
            .iter()
            .map(|p| {
                let [x, y, z] = p.cell;
                [p.id, p.rotation, x, y, z]
            })
            .collect(),
        ..Packed::race()
    }
}

/// A placement without the one thing that must differ: where a piece's row was among the script's other rows.
fn without_rows(p: &Placement) -> Placement {
    let mut p = p.clone();
    for x in &mut p.pieces {
        x.row = x.file_index;
    }
    p
}

fn compare(vfs: &Vfs<'_>, built_in: &Track, packed: &PackedTrack, source: CustomSource) {
    let name = built_in.source.name();
    let options = PlaceOptions::default();
    let c = CustomTrack::load(library(), vfs, source, packed, None, options)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(
        without_rows(&c.track.placement) == without_rows(&built_in.placement),
        "{name}: placed elsewhere"
    );
    assert!(c.track.start == built_in.start, "{name}: another start");
    assert_eq!(c.track.source.as_custom(), Some(source));
    let (a, b) = (&c.track.table, &built_in.table);
    assert_eq!(
        (a.environment, a.time_of_day, a.lap_count),
        (b.environment, b.time_of_day, b.lap_count),
        "{name}"
    );
    // Every built-in track passes the game's check (custom-tracks.md 2.4).
    assert!(c.is_raceable(), "{name}: {:?}", c.missing);
    assert_eq!(c.laps, b.lap_count, "{name}");
    let goals = saved(built_in);
    let want = if goals.platform {
        Medals::Platform {
            gold_retries: Some(5),
            silver_retries: Some(8),
            bronze_retries: Some(200),
        }
    } else {
        let t = |k: usize| Some(goals.times[k] as u32);
        Medals::Race {
            author: goals.times[0],
            gold: t(1),
            silver: t(2),
            bronze: t(3),
        }
    };
    assert_eq!(c.track.medals, want, "{name}");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn packed_tables_are_placed_like_the_built_in_tracks() {
    let vfs = vfs();
    let mut pieces = 0;
    for t in tracks() {
        let packed = PackedTrack::decode(&saved(t).pack()).expect("decodes");
        assert!(packed.problems().is_empty() && packed.notes().is_empty());
        compare(&vfs, t, &packed, CustomSource::PackedFile);
        pieces += packed.pieces.len();
    }
    assert_eq!(pieces, 6478);
    println!("custom tracks: 123 tables packed, decoded and placed alike, {pieces} pieces");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_same_out_of_save_images() {
    let vfs = vfs();
    let (mut count, mut images) = (0, 0);
    for chunk in tracks().chunks(50) {
        // With free slots between them, and every third read from its second copy.
        let mut image = Image::default();
        let slot = |i: usize| i + i / 5;
        for (i, t) in chunk.iter().enumerate() {
            image.save(slot(i), &saved(t).pack());
            if i % 3 == 0 {
                image.bytes[custom::slot_at(slot(i), 1) + 33] ^= 1;
            }
        }
        let save = SaveFile::parse(&image.build()).expect("a save");
        assert_eq!(save.used_slots().count(), chunk.len());
        assert!(!save.is_damaged());
        for (i, t) in chunk.iter().enumerate() {
            let n = slot(i) as u8;
            let second = save.slots()[slot(i)].copy_used() == Some(2);
            assert_eq!(second, i % 3 == 0);
            compare(
                &vfs,
                t,
                save.track(n).expect("a track"),
                CustomSource::Slot(n),
            );
            count += 1;
        }
        images += 1;
    }
    assert_eq!((count, images), (123, 3));
    println!("save images: {count} tracks in {images} images placed alike");
}

/// The game's check on the ROM's tracks with their starts, finishes and checkpoints taken away (5).
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_missing_when_blocks_are_taken_away() {
    let catalog = &library().catalog;
    let (mut multilap, mut plain) = (0, 0);
    for t in tracks() {
        let name = t.source.name();
        let env = t.table.environment;
        let full = PackedTrack::decode(&saved(t).pack()).expect("decodes");
        let without = |roles: &[Role]| {
            let mut x = full.clone();
            x.pieces.retain(|p| {
                !roles
                    .iter()
                    .any(|&r| catalog.env(env).roles.get(r).contains(&p.id))
            });
            missing(&x, catalog)
        };
        assert_eq!(missing(&full, catalog), [], "{name}");
        let is_multilap = t.placement.pieces[t.placement.start.unwrap()].has_role(Role::Multilap);
        let no_start = without(&[Role::Start, Role::Multilap]);
        if is_multilap {
            multilap += 1;
            // Its start is its finish as well.
            assert_eq!(no_start, [Missing::Start, Missing::Finish], "{name}");
            let no_checkpoint = without(&[Role::Checkpoint]);
            assert_eq!(no_checkpoint, [Missing::Checkpoint], "{name}");
        } else {
            plain += 1;
            assert_eq!(no_start, [Missing::Start], "{name}");
            assert_eq!(without(&[Role::Finish]), [Missing::Finish], "{name}");
            assert_eq!(without(&[Role::Checkpoint]), [], "{name}");
        }
        let mut no_run = full.clone();
        no_run.header.times.author = 0;
        no_run.header.retries.author = 0xFF;
        assert_eq!(missing(&no_run, catalog), [Missing::AuthorRun], "{name}");
    }
    // custom-tracks.md 2.6 counts the multilap tracks.
    assert_eq!((multilap, plain), (25, 98));
    println!("check: {multilap} multilap and {plain} other tracks");
}

/// Every id in every environment, in the middle, high up, at two corners and outside: an answer for each, and what is
/// refused names the piece.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_id_in_every_environment() {
    let vfs = vfs();
    let (mut good, mut bad) = (0, 0);
    for environment in 0..3u8 {
        let pieces = &library().catalog.envs[usize::from(environment)].pieces;
        for id in 0..=255u8 {
            for [x, y, z] in [
                [10, 0, 10],
                [10, 6, 10],
                [0, 0, 19],
                [19, 19, 0],
                [10, 20, 10],
            ] {
                let p = Packed {
                    environment,
                    pieces: vec![[id, 1, x, y, z]],
                    ..Packed::race()
                };
                let t = PackedTrack::decode(&p.pack()).expect("decodes");
                let c = CustomTrack::load(
                    library(),
                    &vfs,
                    CustomSource::Slot(7),
                    &t,
                    Some(TimeOfDay::Set),
                    PlaceOptions::default(),
                );
                match c {
                    Ok(c) => {
                        assert!(pieces.contains_key(&id) && y < 20, "id {id}");
                        assert_eq!(c.track.placement.pieces.len(), 1);
                        good += 1;
                    }
                    Err(e) => {
                        let e = e.to_string();
                        assert!(e.starts_with("slot 7: piece 0 "), "{e}");
                        bad += 1;
                    }
                }
            }
        }
    }
    assert_eq!(good + bad, 3 * 256 * 5);
    assert!(good > 500 && bad > 1500, "{good} placed, {bad} refused");
    println!("ids: {good} pieces placed, {bad} refused by name");
}

/// One that somebody has built can be placed with other balloons out of itself alone, without the save it is from. It stays the same track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn other_balloons_need_nothing_but_the_track() {
    let vfs = vfs();
    let mut others = 0;
    for t in tracks() {
        let name = t.source.name();
        assert_eq!(t.identity(), t.source);
        let packed = PackedTrack::decode(&saved(t).pack()).expect("decodes");
        let load = |balloon_variant| {
            let options = PlaceOptions { balloon_variant };
            let from = CustomSource::Slot(7);
            let own = CustomTrack::load(library(), &vfs, from, &packed, None, options);
            own.unwrap_or_else(|e| panic!("{name}: {e}")).track
        };
        let shown = load(1);
        let is = shown.identity();
        assert_eq!(packed.identity(), Some(is), "{name}");
        assert!(matches!(is.as_custom(), Some(CustomSource::Layout(_))));
        for balloon in 0..3 {
            let (own, want) = (shown.with_balloons(library(), &vfs, balloon), load(balloon));
            let own = own.unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                without_rows(&own.placement) == without_rows(&want.placement),
                "{name}"
            );
            assert!(own.start == want.start && own.table == want.table, "{name}");
            assert_eq!(
                (own.source, own.medals),
                (want.source, want.medals),
                "{name}"
            );
            assert_eq!(own.identity(), is, "{name}");
            others += usize::from(own.placement != shown.placement);
            let built_in = t
                .with_balloons(library(), &vfs, balloon)
                .expect("the game's");
            assert!(
                without_rows(&built_in.placement) == without_rows(&want.placement),
                "{name}"
            );
        }
    }
    assert!(others > 0, "no track has balloons");
}

/// The game's own tracks are far from what it may not load any more.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_tracks_are_loaded_easily() {
    let vfs = vfs();
    let size = |path: &str| {
        let file = vfs.read_path(path);
        file.unwrap_or_else(|e| panic!("{path}: {e}")).len()
    };
    let all = tracks().iter().map(|t| t.placement.bytes_to_load(&size));
    let (least, most) = (all.clone().min().unwrap(), all.max().unwrap());
    println!("{} to {} KB", least / 1024, most / 1024);
    assert!(least > 20 * 1024 && most < 600 * 1024);
    let left = tracks()
        .iter()
        .map(|t| t.placement.game_memory(&size).left_kb)
        .min();
    println!("at least {left:?} KB left in the game");
    assert!(left.is_some_and(|l| l > 300));
    assert!(
        tracks()
            .iter()
            .all(|t| !t.placement.has_block_without_shape())
    );
}

/// Whether a block can be left without a shape because its neighbours of the same kind have all nine variants. Not in 24,000 heaps of one kind, in each other and
/// as dense as there is room: the ninth variant was needed once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn heaps_of_one_kind_have_shapes_enough() {
    let vfs = vfs();
    let mut seed = 5u64;
    let mut chance = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut found, mut made) = (0, 0);
    let mut most = std::collections::BTreeMap::new();
    for (e, env) in library().catalog.envs.iter().enumerate() {
        for id in env.pieces.keys().copied() {
            for _ in 0..60 {
                let count = 20 + chance(105);
                let side = 5 + chance(8);
                let pieces = (0..count)
                    .map(|_| {
                        [
                            id,
                            chance(4) as u8,
                            (4 + chance(side)) as u8,
                            0,
                            (4 + chance(side)) as u8,
                        ]
                    })
                    .collect();
                let p = Packed {
                    pieces,
                    environment: e as u8,
                    ..Packed::race()
                };
                let packed = PackedTrack::decode(&p.pack()).expect("decodes");
                let (from, options) = (CustomSource::PackedFile, PlaceOptions::default());
                let own = CustomTrack::load(library(), &vfs, from, &packed, None, options);
                let Ok(own) = own else { continue };
                made += 1;
                let pl = &own.track.placement;
                *most.entry(pl.max_dup_index()).or_insert(0) += 1;
                found += usize::from(pl.has_block_without_shape());
            }
        }
    }
    println!("{found} found of {made}, highest {most:?}");
    assert!(made > 20_000 && found == 0 && most.contains_key(&8));
}

/// **The fingerprints of the game's own tracks never change:** every stored drive hangs on them. The sum is that of a list which was made before there were blocks of
/// one's own, by another program: a line with name and fingerprint for each of the 123, sorted.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_tracks_keep_their_fingerprints() {
    let mut lines: Vec<String> = Vec::new();
    for source in TrackSource::with_track_table() {
        let track = library()
            .load(&vfs(), &source, PlaceOptions::default())
            .unwrap();
        let layout = tmds_core::ghosts::TrackLayout::of(&track);
        assert_eq!(layout.plain(), layout);
        let print: String = layout
            .fingerprint()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        lines.push(format!("{} {print}\n", source.name()));
    }
    lines.sort();
    let sum = tmds_core::rom::sha1(lines.concat().as_bytes());
    let sum: String = sum.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        (lines.len(), &sum[..]),
        (123, "8f5fc639c0c0257280e7f33c7af61e50f7eedf28")
    );
}

/// What makes another track of one, and what does not (`docs/studio/own-blocks.md` 4.1), on Stadium's plain straight, with made-up shapes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn only_what_is_driven_on_makes_another_track() {
    use std::sync::Arc;
    use tmds_core::blocks::{Look, OwnBlock, Part, Shape};
    use tmds_core::ghosts::TrackLayout;
    use tmds_core::pieces::Environment;

    const STRAIGHT: u8 = 0x02;
    let square = |height: i32, surface: i16| {
        let at = |x: i32, z: i32| [x * 16 * 4096, height, z * 16 * 4096];
        let corners = [at(-1, -1), at(-1, 1), at(1, 1), at(1, -1)];
        Shape::build(&corners, &[([0, 1, 2], surface), ([0, 2, 3], 0)], None)
            .unwrap()
            .0
    };
    let part = |shape: Option<Shape>, look: Option<&[u8]>| Part {
        shape,
        look: look.map(Look::new),
        far: None,
    };
    let block = |ground: Part, raised: Part| {
        Arc::new(OwnBlock {
            environment: Environment::Stadium,
            stands_for: STRAIGHT,
            ground,
            raised,
        })
    };
    let vfs = vfs();
    // A start, and plain straights: these on the ground, and those raised.
    let track = |heights: &[u8]| -> Track {
        let mut pieces = vec![[4, 0, 5, 0, 5]];
        pieces.extend(
            heights
                .iter()
                .enumerate()
                .map(|(i, y)| [STRAIGHT, 0, 5, *y, 6 + i as u8]),
        );
        let packed = Packed {
            pieces,
            ..Packed::race()
        };
        let packed = PackedTrack::decode(&packed.pack()).unwrap();
        let from = CustomSource::Slot(3);
        let options = PlaceOptions::default();
        CustomTrack::load(library(), &vfs, from, &packed, None, options)
            .unwrap()
            .track
    };
    let print = |t: &Track, blocks: &[Arc<OwnBlock>]| {
        let worn = t.wearing(library(), &vfs, blocks).unwrap();
        TrackLayout::of(&worn).fingerprint()
    };
    let (on_the_ground, mixed) = (track(&[0, 0, 0]), track(&[0, 0, 3]));
    let plain = TrackLayout::of(&on_the_ground).fingerprint();
    let hill = block(part(Some(square(4096, 0)), None), Part::default());
    let with_hill = print(&on_the_ground, std::slice::from_ref(&hill));
    assert_ne!(with_hill, plain);

    // The same ground: another look, or a new version that only adds what nobody drives on here.
    let painted = block(
        part(Some(square(4096, 0)), Some(b"glTF blue")),
        part(None, Some(b"glTF")),
    );
    let more = block(
        part(Some(square(4096, 0)), None),
        part(Some(square(0, 6)), None),
    );
    assert_eq!(print(&on_the_ground, &[painted]), with_hill);
    assert_eq!(print(&on_the_ground, &[Arc::clone(&more)]), with_hill);
    // Where one of them stands raised that is another matter.
    assert_ne!(
        print(&mixed, &[Arc::clone(&more)]),
        print(&mixed, &[Arc::clone(&hill)])
    );
    // The same corners, triangles and surfaces with other cells in the grid: which triangles the game looks at, and in which order, decides a drive as well.
    let same = square(4096, 0);
    let m = same.mesh();
    let write = |grid: &tmds_core::hzc::Grid| {
        let parts = tmds_core::hzc::Parts {
            vertices: &m.vertices,
            triangles: &m.triangles,
            grid: Some(grid),
            surfaces: &m.surfaces,
            materials: &[(b"own", b"")],
        };
        Shape::read(&tmds_core::hzc::write(&parts).unwrap()).unwrap()
    };
    assert_eq!(write(m.grid.as_ref().unwrap()), same);
    let grid = tmds_core::hzc::Grid::build(&m.vertices, &m.triangles, [3, 1, 4]).unwrap();
    let other_grid = write(&grid);
    assert!(other_grid.is_same_ground(&same));
    let other_grid = block(part(Some(other_grid), None), Part::default());
    assert_ne!(print(&on_the_ground, &[other_grid]), with_hill);
    // Another surface under one triangle, or another height.
    let surface = block(part(Some(square(4096, 7)), None), Part::default());
    let height = block(part(Some(square(4097, 0)), None), Part::default());
    assert_ne!(print(&on_the_ground, &[surface]), with_hill);
    assert_ne!(print(&on_the_ground, &[height]), with_hill);

    // With another look alone it is the same track, wherever it came from; and so with a shape for a height at which none of them stands.
    let look = block(part(None, Some(b"glTF red")), Part::default());
    let raised_only = block(Part::default(), part(Some(square(0, 6)), None));
    assert_eq!(print(&on_the_ground, &[Arc::clone(&look)]), plain);
    assert_eq!(print(&on_the_ground, &[raised_only]), plain);
    let stands_there = |t: &Track| {
        t.placement
            .pieces
            .iter()
            .any(|p| p.id == STRAIGHT && !p.raised)
    };
    let race = TrackSource::with_track_table()
        .into_iter()
        .find_map(|source| {
            let t = library()
                .load(&vfs, &source, PlaceOptions::default())
                .unwrap();
            let is_right =
                t.placement.environment == Environment::Stadium && t.medals != Medals::None;
            (is_right && stands_there(&t)).then_some(t)
        });
    let race = race.expect("a race of Stadium with a plain straight on the ground");
    let seen = race.wearing(library(), &vfs, &[look]).unwrap();
    assert_eq!(
        (seen.source, &seen.medals, seen.identity()),
        (race.source, &race.medals, race.source)
    );
    let piece = seen
        .placement
        .pieces
        .iter()
        .find(|p| p.wears.is_some() && !p.raised)
        .unwrap();
    let (of, look) = seen.placement.own_look(&piece.model).expect("its look");
    assert_eq!(
        (of.stands_for, look.bytes(), &piece.low_model),
        (STRAIGHT, &b"glTF red"[..], &None)
    );
    assert!(!seen.models().iter().any(|m| m.contains("own-")));
    // Which part each piece wears, and what the game has there.
    for (p, was) in seen.placement.pieces.iter().zip(&race.placement.pieces) {
        assert_eq!(p.games_models(), (&was.model, &was.low_model));
        assert_eq!(race.placement.own_part(was), None);
        let part = seen.placement.own_part(p).map(|(_, part)| part);
        let is_it = p.id == STRAIGHT;
        assert_eq!(part.is_some(), is_it);
        // The look is only for the ground.
        let has_look = part.is_some_and(|part| part.look.is_some());
        assert_eq!(has_look, is_it && !p.is_on_raised_shape);
        assert_eq!(p.instead_of.is_some(), has_look);
    }

    // With the hill it is not that race any more: no medals, and a name by its layout. And with the game's blocks it is that race again.
    let driven = race.wearing(library(), &vfs, &[hill]).unwrap();
    assert_eq!(
        (driven.source.as_custom().is_some(), &driven.medals),
        (true, &Medals::None)
    );
    assert_eq!(driven.identity(), driven.source);
    assert_ne!(driven.identity(), race.identity());
    let layout = TrackLayout::of(&driven);
    assert_eq!(layout.plain(), TrackLayout::of(&race));
    assert_eq!(
        driven
            .with_balloons(library(), &vfs, 1)
            .unwrap()
            .placement
            .own,
        driven.placement.own
    );
    assert!(!driven.collision_files().iter().any(|f| f.contains("own-")));
}
