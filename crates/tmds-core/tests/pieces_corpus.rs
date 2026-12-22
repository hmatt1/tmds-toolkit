//! Track-piece corpus tests against the user's own ROM: overlay 2's code tables extracted by the ARM interpreter,
//! the three catalogs, and the census of `docs/formats/track-pieces.md`. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test pieces_corpus -- --include-ignored`. When included and
//! `TMDS_ROM` is missing they fail, never pass. No value read from the ROM is written into this file except the
//! census counts and ranges the spec states.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::lua::{self, Value};
use tmds_core::pieces::{
    Catalog, CodeTables, Environment, FolderEntry, PieceList, Role, collision_file, low_model,
    model_file,
};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

fn rom_bytes() -> &'static [u8] {
    static ROM: OnceLock<Vec<u8>> = OnceLock::new();
    ROM.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {}: {e}", path.display()))
    })
}

fn rom() -> Rom<'static> {
    Rom::open(rom_bytes()).expect("TMDS_ROM is the supported ROM")
}

fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| {
        let rom = rom();
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        Catalog::from_rom(&rom, &vfs).unwrap_or_else(|e| panic!("catalog: {e}"))
    })
}

const ENVS: [Environment; 3] = Environment::ALL;

#[test]
#[ignore = "needs TMDS_ROM"]
fn code_tables_reproduce_the_census() {
    let code = CodeTables::from_rom(&rom()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(code.shapes.len(), 58);
    for (n, s) in code.shapes.iter().enumerate() {
        assert_eq!(usize::from(s.id), n);
        assert_eq!(
            s.grid.len(),
            s.size.iter().map(|&v| usize::from(v)).product::<usize>()
        );
        // unk_0b is 1 exactly when the grid has a hole.
        assert_eq!(s.unk_0b == 1, s.has_holes(), "shape {n}");
        for rot in 0..4 {
            let r = s.rotate(rot).unwrap();
            assert_eq!(r.cells.len(), s.grid.len());
            let mut a = r.cells.clone();
            let mut b = s.grid.clone();
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(a, b, "shape {n} rotation {rot} permutes the cells");
        }
    }
    assert_eq!(code.shapes.iter().filter(|s| s.unk_0b == 1).count(), 6);
    let bytes: BTreeSet<u8> = code
        .shapes
        .iter()
        .flat_map(|s| s.grid.iter().copied())
        .collect();
    assert_eq!(bytes, BTreeSet::from([0, 1, 3, 6]));
    // 3 and 6 only in four single-column shapes.
    let odd: Vec<&tmds_core::pieces::Shape> = code
        .shapes
        .iter()
        .filter(|s| s.grid.iter().any(|&b| b == 3 || b == 6))
        .collect();
    assert_eq!(odd.len(), 4);
    assert!(odd.iter().all(|s| s.sx() == 1 && s.sz() == 1));
    assert_eq!(code.shapes.iter().map(|s| s.grid.len()).max(), Some(168));

    // Roles: Start 1/1/4, Finish 1/1/4, Multilap 1/1/2, Checkpoint 15/4/5.
    let sizes =
        |r: Role| -> Vec<usize> { ENVS.iter().map(|&e| code.roles(e).get(r).len()).collect() };
    assert_eq!(sizes(Role::Start), [1, 1, 4]);
    assert_eq!(sizes(Role::Finish), [1, 1, 4]);
    assert_eq!(sizes(Role::Multilap), [1, 1, 2]);
    assert_eq!(sizes(Role::Checkpoint), [15, 4, 5]);

    // Model offsets: 14 tables, rotation 0 zero, y zero, every value within one raw unit of the cell formula
    // (rot 1: x = −32(sz−1); rot 2: x = −32(sx−1), z = 32(sz−1); rot 3: z = 32(sx−1)).
    assert_eq!(code.model_offsets.len(), 14);
    let mut off_by_one = 0;
    for t in &code.model_offsets {
        let (sx, sz) = (i32::from(t.sx) - 1, i32::from(t.sz) - 1);
        let cell = 32 * 4096;
        let expected = [
            [0, 0, 0],
            [-cell * sz, 0, 0],
            [-cell * sx, 0, cell * sz],
            [0, 0, cell * sx],
        ];
        for (r, (got, want)) in t.offsets.iter().zip(&expected).enumerate() {
            for (c, (g, w)) in got.iter().zip(want).enumerate() {
                let d = g - w;
                assert!(
                    d == 0 || d == 1,
                    "s_off_{:02} rot {r} axis {c}: {d}",
                    t.index
                );
                off_by_one += usize::from(d == 1);
            }
        }
    }
    assert!(
        off_by_one > 0,
        "the tables have values one raw unit off a multiple of 32"
    );
    // Exactly one shape has an (sx, sz) pair without a table (1 × 1 needs none).
    let missing: Vec<u8> = code
        .shapes
        .iter()
        .filter(|s| !(s.sx() == 1 && s.sz() == 1))
        .filter(|s| {
            !code
                .model_offsets
                .iter()
                .any(|t| t.sx == s.sx() && t.sz == s.sz())
        })
        .map(|s| s.id)
        .collect();
    assert_eq!(missing.len(), 1, "{missing:?}");
    eprintln!(
        "model offsets: {off_by_one} values one raw unit off; shape without a table: {missing:?}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn catalog_census() {
    let c = catalog();
    let per =
        |f: &dyn Fn(Environment) -> usize| -> Vec<usize> { ENVS.iter().map(|&e| f(e)).collect() };
    assert_eq!(per(&|e| c.env(e).pieces.len()), [124, 104, 174]);
    assert_eq!(
        per(&|e| c
            .env(e)
            .pieces
            .values()
            .filter(|p| p.list == PieceList::PillarList)
            .count()),
        [0, 0, 88]
    );
    let id_range = |e: Environment| {
        let p = &c.env(e).pieces;
        (*p.keys().next().unwrap(), *p.keys().last().unwrap())
    };
    assert_eq!(id_range(Environment::Stadium), (1, 202));
    assert_eq!(id_range(Environment::Desert), (1, 107));
    assert_eq!(id_range(Environment::Rally), (1, 215));
    // Editor folders, TopFolder included; each folder global is reached once.
    assert_eq!(per(&|e| c.env(e).folders.len()), [54, 46, 42]);
    assert_eq!(
        per(&|e| c
            .env(e)
            .folders
            .iter()
            .map(|f| &f.name)
            .collect::<BTreeSet<_>>()
            .len()),
        [54, 46, 42]
    );
    let shapes_used = |e: Environment| -> BTreeSet<u8> {
        c.env(e)
            .pieces
            .values()
            .filter_map(|p| c.shape(p))
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(per(&|e| shapes_used(e).len()), [23, 23, 35]);
    let all_used: BTreeSet<u8> = ENVS.iter().flat_map(|&e| shapes_used(e)).collect();
    assert_eq!(all_used.len(), 55);
    // Every shape id is a real shape (no getShape fallback).
    for e in ENVS {
        for p in c.env(e).pieces.values() {
            assert!((0..58).contains(&p.shape_id), "{e:?} piece {}", p.id);
        }
    }
    assert_eq!(
        per(&|e| c
            .env(e)
            .pieces
            .values()
            .filter(|p| p.combo_parts.is_some())
            .count()),
        [0, 0, 27]
    );
    let rally = c.env(Environment::Rally);
    let parts: BTreeSet<u8> = rally
        .pieces
        .values()
        .filter_map(|p| p.combo_parts)
        .flatten()
        .collect();
    let pillars: BTreeSet<u8> = rally
        .pieces
        .values()
        .filter(|p| p.list == PieceList::PillarList)
        .map(|p| p.id)
        .collect();
    assert_eq!(parts, pillars);
    assert_eq!(
        per(&|e| c
            .env(e)
            .pieces
            .values()
            .filter(|p| p.name2.is_some())
            .count()),
        [120, 77, 39]
    );
    let named = |e: Environment, w: &str| {
        c.env(e)
            .pieces
            .values()
            .filter(|p| {
                p.name2
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(w))
            })
            .count()
    };
    assert_eq!(
        (
            named(Environment::Stadium, "zeppelin"),
            named(Environment::Stadium, "balloon")
        ),
        (1, 0)
    );
    assert_eq!(
        (
            named(Environment::Desert, "zeppelin"),
            named(Environment::Desert, "balloon")
        ),
        (0, 0)
    );
    assert_eq!(
        (
            named(Environment::Rally, "zeppelin"),
            named(Environment::Rally, "balloon")
        ),
        (0, 1)
    );

    // TPV_: 58 per environment, every size checked against the code (Catalog::from_rom fails otherwise).
    assert_eq!(
        per(&|e| c.env(e).shape_names.values().map(Vec::len).sum()),
        [58, 58, 58]
    );
    // TP_: every TopFolder piece has a name; unreached TP_ tables 78 / 4 / 9.
    for e in ENVS {
        for p in c.env(e).pieces.values() {
            assert_eq!(
                p.tp_name.is_some(),
                p.list == PieceList::TopFolder,
                "{e:?} piece {}",
                p.id
            );
        }
    }
    assert_eq!(per(&|e| c.env(e).unreached_tp.len()), [78, 4, 9]);

    // Folder tree: at most three levels below TopFolder, 1-5 entries, slots 0..n−1 in order, no mixing.
    for e in ENVS {
        let env = c.env(e);
        for (i, f) in env.folders.iter().enumerate() {
            let mut depth = 0;
            let mut p = f.parent;
            while let Some(q) = p {
                depth += 1;
                p = env.folders[q].parent;
            }
            assert!(depth <= 3, "{e:?} {}", f.name);
            assert!((1..=5).contains(&f.entries.len()), "{e:?} {}", f.name);
            let slots: Vec<u8> = f.entries.iter().map(|(s, _)| *s).collect();
            assert_eq!(
                slots,
                (0..f.entries.len() as u8).collect::<Vec<_>>(),
                "{e:?} {}",
                f.name
            );
            let subs = f
                .entries
                .iter()
                .filter(|(_, x)| matches!(x, FolderEntry::Folder { .. }))
                .count();
            assert!(
                subs == 0 || subs == f.entries.len(),
                "{e:?} {} mixes",
                f.name
            );
            assert_eq!(i == 0, f.parent.is_none());
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn limits_hold_with_margin() {
    use tmds_core::pieces::{MAX_ENTRY_VISITS, MAX_FOLDER_DEPTH, MAX_FOLDER_VISITS, MAX_NAME_LEN};
    let c = catalog();
    let (mut depth_max, mut visits_max, mut entries_max, mut name_max) = (0, 0, 0, 0);
    for e in ENVS {
        let env = c.env(e);
        for f in &env.folders {
            let mut d = 0;
            let mut p = f.parent;
            while let Some(q) = p {
                d += 1;
                p = env.folders[q].parent;
            }
            depth_max = depth_max.max(d);
        }
        visits_max = visits_max.max(env.folders.len());
        let pillars = env
            .pieces
            .values()
            .filter(|p| p.list == PieceList::PillarList)
            .count();
        let entries: usize = env.folders.iter().map(|f| f.entries.len()).sum::<usize>() + pillars;
        entries_max = entries_max.max(entries);
        for p in env.pieces.values() {
            for n in [&p.name1, &p.name2, &p.tp_name].into_iter().flatten() {
                name_max = name_max.max(n.len());
            }
        }
        for s in &env.shop {
            name_max = name_max.max(s.name.len());
        }
    }
    eprintln!(
        "ROM maxima: folder depth {depth_max}, folder walks {visits_max}, entries {entries_max}, name {name_max}"
    );
    assert_eq!(depth_max, 3);
    assert!(depth_max * 2 < MAX_FOLDER_DEPTH);
    assert!(visits_max + 1 < MAX_FOLDER_VISITS / 4);
    assert!(entries_max < MAX_ENTRY_VISITS / 4);
    assert!(name_max < MAX_NAME_LEN);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn roles_markers_and_triggers() {
    let c = catalog();
    for e in ENVS {
        let env = c.env(e);
        let role_ids: BTreeSet<u8> = Role::ALL
            .iter()
            .flat_map(|&r| env.roles.get(r).iter().copied())
            .collect();
        let not_in_catalog: Vec<u8> = role_ids
            .iter()
            .copied()
            .filter(|id| !env.pieces.contains_key(id))
            .collect();
        if e == Environment::Stadium {
            assert_eq!(not_in_catalog, [55, 56]);
            assert!(
                not_in_catalog
                    .iter()
                    .all(|id| env.roles.checkpoint.contains(id))
            );
        } else {
            assert!(not_in_catalog.is_empty(), "{e:?}: {not_in_catalog:?}");
        }
        // Every catalog role piece has exactly one marker entry, and no other piece has one.
        for p in env.pieces.values() {
            let expected = usize::from(role_ids.contains(&p.id));
            assert_eq!(p.marker_entries, expected, "{e:?} piece {}", p.id);
        }
    }
    let markers: Vec<usize> = ENVS
        .iter()
        .map(|&e| c.env(e).pieces.values().map(|p| p.marker_entries).sum())
        .collect();
    assert_eq!(markers, [16, 7, 15]);

    // Trigger values over the marker entries (fx32 raw).
    let fx = |v: f64| (v * 4096.0) as i32;
    let entries: Vec<_> = ENVS
        .iter()
        .flat_map(|&e| c.env(e).pieces.values().filter(|p| p.marker_entries > 0))
        .collect();
    let range = |f: &dyn Fn(&&tmds_core::pieces::Piece) -> i32| {
        (
            entries.iter().map(f).min().unwrap(),
            entries.iter().map(f).max().unwrap(),
        )
    };
    let (zmin, zmax) = range(&|p| p.trigger.offset_z);
    let (ymin, ymax) = range(&|p| p.trigger.offset_y);
    let (sxmin, sxmax) = range(&|p| p.trigger.scale_x);
    let (symin, symax) = range(&|p| p.trigger.scale_y);
    eprintln!(
        "trigger raw: offset z {zmin}..{zmax}, offset y {ymin}..{ymax}, scale x {sxmin}..{sxmax}, scale y {symin}..{symax}"
    );
    // Negative constants are stored as −(N × 4096) + 1.
    assert_eq!((zmin, zmax), (fx(-7.0) + 1, fx(12.0)));
    assert_eq!((ymin, ymax), (0, fx(16.0)));
    assert_eq!((sxmin, sxmax), (fx(16.0), fx(32.0)));
    assert_eq!((symin, symax), (fx(8.0), fx(24.0)));
    // The 16.0 offset Y is Stadium's checkpoint 0x80.
    let sta = c.env(Environment::Stadium);
    assert_eq!(sta.pieces[&0x80].trigger.offset_y, fx(16.0));
    assert!(sta.roles.checkpoint.contains(&0x80));

    // Every checkpoint/finish/multilap catalog piece gets trigger boxes in every rotation.
    for e in ENVS {
        let env = c.env(e);
        for p in env.pieces.values() {
            let roles = env.roles_of(p.id);
            let n = usize::from(roles.contains(&Role::Checkpoint))
                + usize::from(roles.contains(&Role::Finish) || roles.contains(&Role::Multilap));
            for rot in 0..4 {
                assert_eq!(c.trigger_boxes(e, p, rot).len(), n);
            }
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_model_and_collision_file_exists() {
    let c = catalog();
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let mut ground_low = Vec::new();
    let (mut raised, mut raised_low) = (0, 0);
    for e in ENVS {
        let mut low = 0;
        assert!(
            vfs.find(&model_file(&e.texture_batch_model())).is_some(),
            "{e:?} textureBatch"
        );
        for p in c.env(e).pieces.values() {
            let g = p.ground_model(e).expect("ground model");
            for m in p.models(e) {
                assert!(vfs.find(&model_file(&m)).is_some(), "{m}.nsbmd");
                assert!(vfs.find(&collision_file(&m)).is_some(), "{m}.hzc");
                // `_dup` collision names resolve to the same file.
                assert_eq!(collision_file(&format!("{m}3_dup")), collision_file(&m));
            }
            low += usize::from(vfs.find(&model_file(&low_model(&g))).is_some());
            for m in p.raised_models(e) {
                raised += 1;
                raised_low += usize::from(vfs.find(&model_file(&low_model(&m))).is_some());
            }
            if let Some(m) = p.shop_model(e) {
                assert!(vfs.find(&model_file(&m)).is_some(), "{m} (shop)");
            }
        }
        ground_low.push(low);
    }
    assert_eq!(ground_low, [124, 98, 139]);
    assert_eq!((raised, raised_low), (240, 238));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn shop_census() {
    let c = catalog();
    let counts: Vec<usize> = ENVS.iter().map(|&e| c.env(e).shop.len()).collect();
    assert_eq!(counts, [45, 34, 27]);
    let mut prices = BTreeMap::new();
    for e in ENVS {
        let env = c.env(e);
        let mut seen = BTreeSet::new();
        for (i, s) in env.shop.iter().enumerate() {
            assert_eq!(s.lock_index, i);
            assert_eq!(s.environment, e);
            assert_eq!(s.unk_02, 0);
            assert!(
                env.pieces.contains_key(&s.piece_id),
                "{e:?} shop piece {}",
                s.piece_id
            );
            assert!(seen.insert(s.piece_id), "{e:?} repeats {}", s.piece_id);
            assert!(
                (20..=180).contains(&s.model_scale),
                "scale {}",
                s.model_scale
            );
            // The raw key is ASCII on the ROM, so its Latin-1 rendering is the same bytes.
            assert_eq!(s.key, s.name.as_bytes());
            // Keys are `<ENV>_` + the piece's TP_ global, case-insensitively.
            let tp = env.pieces[&s.piece_id]
                .tp_name
                .as_deref()
                .expect("TP_ name");
            let key_tail = s.name.split_once('_').map(|(_, t)| t).unwrap_or("");
            assert!(tp.eq_ignore_ascii_case(key_tail), "{} vs {tp}", s.name);
            let r = prices.entry(e).or_insert((i16::MAX, i16::MIN));
            r.0 = r.0.min(s.price);
            r.1 = r.1.max(s.price);
        }
        let not_in_shop = env
            .pieces
            .keys()
            .filter(|id| env.shop_entry(**id).is_none())
            .count();
        let expected = match e {
            Environment::Stadium => 79,
            Environment::Desert => 70,
            Environment::Rally => 147,
        };
        assert_eq!(not_in_shop, expected, "{e:?}");
    }
    assert_eq!(prices[&Environment::Stadium], (25, 100));
    assert_eq!(prices[&Environment::Desert], (25, 100));
    assert_eq!(prices[&Environment::Rally], (10, 100));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn built_in_tracks_resolve() {
    let c = catalog();
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let mut tracks = 0;
    let mut used: BTreeMap<Environment, BTreeSet<u32>> = BTreeMap::new();
    for node in vfs.files().collect::<Vec<_>>() {
        let path = vfs.index().path(node);
        // Tracks (`.dcsc`) and the editor's blank tracks (`Scripts/tracks/prebuild*.luac`).
        if !path.ends_with(".dcsc") && !path.starts_with("scripts/tracks/") {
            continue;
        }
        let bytes = vfs.read(node).unwrap();
        let ev = lua::evaluate(&lua::Chunk::parse(&bytes).unwrap()).unwrap();
        let Some(Value::Table(track)) = ev.global(b"Track") else {
            continue;
        };
        tracks += 1;
        let mut env = None;
        let mut ids = Vec::new();
        for (_, v) in ev.entries(track) {
            let Value::Table(t) = v else {
                panic!("{path}: entry is not a table")
            };
            let fields: BTreeMap<i32, Value> = ev
                .entries(t)
                .map(|(k, v)| match k {
                    Value::Number(n) => (n >> 12, v),
                    _ => panic!("{path}: key"),
                })
                .collect();
            let Some(Value::String(kind)) = fields.get(&1) else {
                panic!("{path}: kind")
            };
            let num = |i| match fields.get(&i) {
                Some(Value::Number(n)) => *n,
                _ => panic!("{path}: field {i}"),
            };
            match ev.str(*kind) {
                k if k.starts_with(b"TrackPiece") => {
                    // The loader places each piece with the environment set so far.
                    assert!(env.is_some(), "{path}: piece before the Environment row");
                    ids.push((num(2) >> 12) as u32);
                }
                k if k.starts_with(b"Environment") => {
                    env = Environment::from_index(i64::from(num(2) >> 12))
                }
                _ => {}
            }
        }
        let env = env.unwrap_or_else(|| panic!("{path}: no environment"));
        for id in ids {
            let ok = u8::try_from(id)
                .ok()
                .is_some_and(|id| c.env(env).pieces.contains_key(&id));
            assert!(ok, "{path}: piece {id} not in the {env:?} catalog");
            used.entry(env).or_default().insert(id);
        }
    }
    assert_eq!(tracks, 123);
    let counts: Vec<usize> = ENVS.iter().map(|e| used[e].len()).collect();
    assert_eq!(counts, [117, 91, 82]);
}
