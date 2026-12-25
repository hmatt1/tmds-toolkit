//! Tracks on Lua chunks and catalogs built in-test (no ROM bytes): placement on a synthetic catalog (positions,
//! models, matrices, pillars and the Rally piece 45 rule, the piece 57 order, dup variants, roles, triggers, the
//! start and its drop), every fail-closed rule of `docs/formats/tracks.md` §3.6 as a typed error, and
//! truncated/mutated chunks that never panic.

mod common;

use common::Rng;
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{
    Catalog, CodeTables, Environment, ModelOffsetTable, Role, RoleSets, Shape,
};
use tmds_core::tracks::{
    self, Chase1Params, DropSurface, DupOutcome, HudTime, MAX_PIECES, MAX_ROWS, Mtx43,
    PlaceOptions, Placement, Progression, TimeOfDay, TrackCode, TrackError, TrackTable,
    TriggerKind, fx,
};

// ---- A tiny Lua 5.0 chunk writer (as in pieces_robustness.rs). ----

#[derive(Clone)]
enum L {
    N(i32),
    S(Vec<u8>),
    T(Vec<(L, L)>),
    /// A table made with NEWTABLE's raw array-size operand (Lua's `fb2int` form), then the entries.
    Sized(u32, Vec<(L, L)>),
    /// The value of a global assigned earlier (a shared table).
    G(&'static str),
}

fn n(v: i32) -> L {
    L::N(v << 12)
}
fn s(v: &str) -> L {
    L::S(v.as_bytes().to_vec())
}
fn arr(items: Vec<L>) -> L {
    L::T(
        items
            .into_iter()
            .enumerate()
            .map(|(i, v)| (n(i as i32 + 1), v))
            .collect(),
    )
}

const LOADK: u32 = 1;
const GETGLOBAL: u32 = 5;
const SETGLOBAL: u32 = 7;
const SETTABLE: u32 = 9;
const NEWTABLE: u32 = 10;
const RETURN: u32 = 27;

fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
    op | (c << 6) | (b << 15) | (a << 24)
}
fn abx(op: u32, a: u32, bx: u32) -> u32 {
    op | (bx << 6) | (a << 24)
}

#[derive(PartialEq)]
enum K {
    Num(i32),
    Str(Vec<u8>),
}

struct Writer {
    consts: Vec<K>,
    code: Vec<u32>,
}

impl Writer {
    fn k(&mut self, k: K) -> u32 {
        if let Some(i) = self.consts.iter().position(|c| *c == k) {
            return i as u32;
        }
        self.consts.push(k);
        (self.consts.len() - 1) as u32
    }

    fn emit(&mut self, v: &L, reg: u32) {
        match v {
            L::N(x) => {
                let k = self.k(K::Num(*x));
                self.code.push(abx(LOADK, reg, k));
            }
            L::S(x) => {
                let k = self.k(K::Str(x.clone()));
                self.code.push(abx(LOADK, reg, k));
            }
            L::G(name) => {
                let k = self.k(K::Str(name.as_bytes().to_vec()));
                self.code.push(abx(GETGLOBAL, reg, k));
            }
            L::T(entries) | L::Sized(_, entries) => {
                let size = if let L::Sized(b, _) = v { *b } else { 0 };
                self.code.push(abc(NEWTABLE, reg, size, 0));
                for (key, val) in entries {
                    self.emit(key, reg + 1);
                    self.emit(val, reg + 2);
                    self.code.push(abc(SETTABLE, reg, reg + 1, reg + 2));
                }
            }
        }
    }
}

fn chunk(globals: &[(&str, L)]) -> Vec<u8> {
    let mut w = Writer {
        consts: Vec::new(),
        code: Vec::new(),
    };
    for (name, v) in globals {
        w.emit(v, 0);
        let k = w.k(K::Str(name.as_bytes().to_vec()));
        w.code.push(abx(SETGLOBAL, 0, k));
    }
    w.code.push(abc(RETURN, 0, 1, 0));
    let mut out = vec![
        0x1B, 0x4C, 0x75, 0x61, 0x50, 0x01, 4, 4, 4, 6, 8, 9, 9, 4, 0x76, 0x5E, 0xDF, 0x01,
    ];
    let put = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    let put_str = |out: &mut Vec<u8>, s: &[u8]| {
        out.extend_from_slice(&(s.len() as u32 + 1).to_le_bytes());
        out.extend_from_slice(s);
        out.push(0);
    };
    put_str(&mut out, b"=(none)");
    put(&mut out, 0);
    out.extend_from_slice(&[0, 0, 0, 64]);
    put(&mut out, 0);
    put(&mut out, 0);
    put(&mut out, 0);
    put(&mut out, w.consts.len() as u32);
    for k in &w.consts {
        match k {
            K::Num(x) => {
                out.push(3);
                put(&mut out, *x as u32);
            }
            K::Str(x) => {
                out.push(4);
                put_str(&mut out, x);
            }
        }
    }
    put(&mut out, 0);
    put(&mut out, w.code.len() as u32);
    for &i in &w.code {
        put(&mut out, i);
    }
    out
}

// ---- A synthetic catalog. ----
//
// Stadium: 1 Road (1×1, raised RoadAir), 2 Wide (2×1×1), 4 Start, 7 Finish, 23 Multilap, 24 Checkpoint,
//          0x81 tilted checkpoint, 9 Balloon (raised `Balloon`), 50 Corners (the four corners of 5×1×5).
// Desert:  1 DesRoad.
// Rally:   0x39 Base57, 0x2D P45 (raised P45Air, pillars 0x80..0x83), 31 RalStart, 0x80..0x83 pillar parts.

fn code_tables() -> CodeTables {
    let shape = |id: u8, size: [u8; 3], grid: Vec<u8>| Shape {
        id,
        size,
        unk_0b: u8::from(grid.contains(&0)),
        grid_address: 0,
        grid,
    };
    let mut sta = RoleSets::default();
    sta.start.insert(4);
    sta.finish.insert(7);
    sta.multilap.insert(23);
    sta.checkpoint.extend([24, 0x81]);
    let mut ral = RoleSets::default();
    ral.start.insert(31);
    CodeTables {
        shapes: vec![
            shape(0, [1, 1, 1], vec![1]),
            shape(1, [2, 1, 1], vec![1, 1]),
            shape(
                2,
                [5, 1, 5],
                (0..25)
                    .map(|i| u8::from([0, 4, 20, 24].contains(&i)))
                    .collect(),
            ),
        ],
        roles: [sta, RoleSets::default(), ral],
        model_offsets: vec![ModelOffsetTable {
            index: 3,
            sx: 2,
            sz: 1,
            offsets: [[0; 3], [0; 3], [-131071, 0, 0], [0, 0, 131072]],
        }],
    }
}

fn piece(id: &str, shape: i32, names: &[&str]) -> L {
    let mut v = vec![s(id), n(shape)];
    v.extend(names.iter().map(|x| s(x)));
    arr(v)
}

fn layout(pieces: Vec<L>, pillars: Vec<L>) -> Vec<u8> {
    let top = arr(pieces.into_iter().map(|p| arr(vec![n(0), p])).collect());
    let pil = arr(pillars.into_iter().map(|p| arr(vec![n(0), p])).collect());
    chunk(&[
        ("TopFolder", top),
        ("PillarList", pil),
        ("TPV_1x1x1", n(0)),
        ("TPV_2x1x1", n(1)),
    ])
}

fn marker(id: &str, nums: &[i32]) -> L {
    let mut v = vec![s(id)];
    v.extend(nums.iter().map(|&x| L::N(x)));
    arr(v)
}

fn piece_data(combos: Vec<L>, starts: Vec<L>, checkpoints: Vec<L>, finishes: Vec<L>) -> Vec<u8> {
    chunk(&[
        ("PieceDataCombo", arr(combos)),
        ("PieceDataStart", arr(starts)),
        ("PieceDataCheckpoint", arr(checkpoints)),
        ("PieceDataFinish", arr(finishes)),
    ])
}

fn catalog() -> Catalog {
    catalog_with(&["Pil2"], vec![arr(vec![s("0x2D"), s("0x80")])])
}

/// The catalog with these names for Rally's pillar part 0x81 and these Rally `PieceDataCombo` rows.
fn catalog_with(pillar_81: &[&str], rally_combos: Vec<L>) -> Catalog {
    let sta = layout(
        vec![
            piece("1", 0, &["Road", "RoadAir"]),
            piece("2", 1, &["Wide"]),
            piece("4", 0, &["Start", "StartAir"]),
            piece("7", 0, &["Finish"]),
            piece("23", 0, &["Lap"]),
            piece("24", 0, &["Cp"]),
            piece("0x81", 0, &["CpTilt"]),
            piece("9", 0, &["Base", "Balloon"]),
            piece("50", 2, &["Corners"]),
        ],
        vec![],
    );
    let des = layout(vec![piece("1", 0, &["DesRoad"])], vec![]);
    let ral = layout(
        vec![
            piece("0x39", 0, &["Base57"]),
            piece("0x2D", 0, &["P45", "P45Air"]),
            piece("31", 0, &["RalStart"]),
        ],
        vec![
            piece("0x80", 0, &["Pil1"]),
            piece("0x81", 0, pillar_81),
            piece("0x82", 0, &["Pil4"]),
            piece("0x83", 0, &["Pil8"]),
        ],
    );
    // Ground offset (0, 1, 0), raised offset (0, 2, 0), direction (0, 0, −0xFFF).
    let dir = [0, 1 << 12, 0, 0, 2 << 12, 0, 0, 0, -0xFFF];
    let sta_pd = piece_data(
        vec![],
        vec![marker("4", &dir), marker("23", &dir)],
        vec![marker(
            "24",
            &[
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                -0xFFF,
                2 << 12,
                1 << 12,
                0x10000,
                0x8000,
            ],
        )],
        // Finish 7: trigger offset z 2, y 1, scales 16 and 8.
        vec![marker(
            "7",
            &[
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                -0xFFF,
                2 << 12,
                1 << 12,
                0x10000,
                0x8000,
            ],
        )],
    );
    let des_pd = piece_data(vec![], vec![], vec![], vec![]);
    let ral_pd = piece_data(rally_combos, vec![marker("31", &dir)], vec![], vec![]);
    let shop = chunk(&[("BlockShop", arr(vec![]))]);
    Catalog::from_chunks(
        code_tables(),
        &[&sta, &des, &ral],
        &[&sta_pd, &des_pd, &ral_pd],
        &shop,
    )
    .unwrap_or_else(|e| panic!("synthetic catalog: {e}"))
}

fn code() -> TrackCode {
    TrackCode {
        y_offset: [0xCD, 0, 0],
        rotation_angles: [0, 0x1922, 0x3244, 0x4B66],
        pillar_heights: [1, 2, 4, 8],
    }
}

fn row(t: &str, v: i32) -> L {
    arr(vec![s(t), n(v)])
}

fn tp(id: i32, rot: i32, x: i32, y: i32, z: i32) -> L {
    arr(vec![s("TrackPiece"), n(id), n(rot), n(x), n(y), n(z)])
}

fn track(rows: Vec<L>) -> Vec<u8> {
    chunk(&[("Track", arr(rows))])
}

fn read(bytes: &[u8]) -> Result<TrackTable, TrackError> {
    let ev = tracks::evaluate_chunk("t", bytes)?;
    tracks::read_track_table(&ev, "t")
}

fn place_with(
    bytes: &[u8],
    cat: &Catalog,
    exists: &dyn Fn(&str) -> bool,
) -> Result<Placement, TrackError> {
    let t = read(bytes)?;
    tracks::place("t", &t, cat, &code(), PlaceOptions::default(), exists)
}

fn place(bytes: &[u8], cat: &Catalog) -> Result<Placement, TrackError> {
    place_with(bytes, cat, &|_| false)
}

fn stadium(pieces: Vec<L>) -> Vec<u8> {
    let mut rows = vec![
        row("Environment", 0),
        row("TimeOfDay", 2),
        row("LapCount", 1),
    ];
    rows.extend(pieces);
    track(rows)
}

/// The grid of a `.hzc`: cells (first link each), dims, min, size, links (triangle, next).
struct GridData {
    cells: Vec<u16>,
    dims: [u32; 3],
    min: [i32; 3],
    size: [i32; 3],
    links: Vec<(u16, u16)>,
}

fn hzc(verts: &[[i32; 3]], tris: &[[u16; 3]], grid: Option<&GridData>) -> Hzc {
    let mut o = Vec::new();
    for v in [0x010C, verts.len() as u16, tris.len() as u16, 0] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    for c in verts.iter().flatten() {
        o.extend_from_slice(&c.to_le_bytes());
    }
    for i in tris.iter().flatten() {
        o.extend_from_slice(&i.to_le_bytes());
    }
    match grid {
        None => o.extend_from_slice(&0u32.to_le_bytes()),
        Some(g) => {
            o.extend_from_slice(&(g.cells.len() as u32).to_le_bytes());
            for c in &g.cells {
                o.extend_from_slice(&c.to_le_bytes());
            }
            for d in g.dims {
                o.extend_from_slice(&d.to_le_bytes());
            }
            for c in g.min.iter().chain(&g.size) {
                o.extend_from_slice(&c.to_le_bytes());
            }
            o.extend_from_slice(&(g.links.len() as u32).to_le_bytes());
            for (t, next) in &g.links {
                o.extend_from_slice(&t.to_le_bytes());
                o.extend_from_slice(&next.to_le_bytes());
            }
        }
    }
    Hzc::parse(&o).unwrap()
}

/// The corners of an upward-facing triangle at y = `y`, well around the origin.
fn face(y: i32) -> [[i32; 3]; 3] {
    [
        [-0x10000, y, -0x10000],
        [-0x10000, y, 0x30000],
        [0x30000, y, -0x10000],
    ]
}

/// A one-triangle collision mesh without a grid.
fn floor_hzc(y: i32) -> Hzc {
    hzc(&face(y), &[[0, 1, 2]], None)
}

/// Upward faces at these heights, in a grid of three 8-unit layers from y = −12 to 12, each face linked in its
/// layer. `chain` gives the order the faces are linked in (a later one is ahead in its cell's chain).
fn layered_hzc(heights: &[i32], chain: &[u16]) -> Hzc {
    let verts: Vec<[i32; 3]> = heights.iter().flat_map(|&y| face(y)).collect();
    let tris: Vec<[u16; 3]> = (0..heights.len() as u16)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    let mut cells = vec![0xFFFF; 3];
    let mut links = Vec::new();
    for &t in chain {
        let layer = ((heights[usize::from(t)] + (12 << 12)) / (8 << 12)) as usize;
        links.push((t, cells[layer]));
        cells[layer] = links.len() as u16 - 1;
    }
    let g = GridData {
        cells,
        dims: [1, 3, 1],
        min: [-0x20000, -(12 << 12), -0x20000],
        size: [0x60000, 24 << 12, 0x60000],
        links,
    };
    hzc(&verts, &tris, Some(&g))
}

#[test]
fn stadium_track_is_placed_like_the_game() {
    let cat = catalog();
    let bytes = stadium(vec![
        tp(4, 0, 10, 0, 10),
        tp(1, 1, 10, 2, 11),
        tp(2, 2, 5, 0, 5),
        tp(24, 0, 10, 0, 12),
        tp(7, 3, 10, 0, 13),
        tp(9, 0, 3, 3, 3),
        tp(0x81, 0, 1, 0, 1),
    ]);
    let p = place_with(&bytes, &cat, &|m| m == "Tracks/sta/RoadAir_low").unwrap();
    assert_eq!(p.pieces.len(), 7);
    let start = &p.pieces[0];
    assert_eq!(start.position, [10 << 17, 0x59A + 0xCD, 10 << 17]);
    assert_eq!(start.model, "Tracks/sta/Start");
    assert!(!start.raised);
    assert_eq!(start.matrix, {
        let mut m = fx::Mtx43::rot_y(0, 4096);
        m.m[3] = start.position;
        m
    });
    let road = &p.pieces[1];
    assert_eq!(road.position[1], 2 * 0x8000 + 0x59A + 0xCD);
    assert!(road.raised);
    assert_eq!(road.model, "Tracks/sta/RoadAir");
    assert_eq!(road.low_model.as_deref(), Some("Tracks/sta/RoadAir_low"));
    // Rotation 1 uses the table entry one short of the quarter: (sin, cos) = (4096, 6).
    assert_eq!(road.matrix.m[0], [6, 0, -4096]);
    assert!(road.pillars.is_empty(), "Stadium road has no combo");
    // The 2×1×1 piece at rotation 2: model offset (−131071, 0, 0), footprint x 4..5 (rotated grid extends −x).
    let wide = &p.pieces[2];
    assert_eq!(wide.matrix.m[3][0], (5 << 17) - 131071);
    assert_eq!(wide.footprint_cells, vec![[4, 0, 5], [5, 0, 5]]);
    // Balloon raised: variant 0.
    assert_eq!(p.pieces[5].model, "Tracks/sta/balloon");
    // Roles, numbering, triggers: finish lines first, then cp0, cp1.
    assert_eq!(p.start, Some(0));
    assert_eq!(p.finish, vec![4]);
    assert_eq!(p.checkpoints, vec![3, 6]);
    assert_eq!(p.checkpoint_count, 2);
    assert_eq!(p.pieces[3].checkpoint_number, Some(0));
    assert_eq!(p.pieces[6].checkpoint_number, Some(1));
    let names: Vec<&str> = p.triggers.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["finish", "cp0", "cp1"]);
    // Checkpoint 24's trigger: scales 16 and 8, offset z 2 (unrotated) and y 1.
    let cp = &p.triggers[1];
    assert_eq!(cp.kind, TriggerKind::Checkpoint { number: 0 });
    assert_eq!(cp.matrix.m[0], [0x10000, 0, 0]);
    assert_eq!(cp.matrix.m[1], [0, 0x8000, 0]);
    let pos = p.pieces[3].position;
    assert_eq!(cp.matrix.m[3], [pos[0], pos[1] + 0x1000, pos[2] + 0x2000]);
    // 0x81's trigger is tilted about −X regardless of the piece's rotation.
    let tilt = &p.triggers[2];
    assert!(tilt.matrix.m[1][2].abs() > 0x10000);
    // Bounds and a clean grid.
    assert_eq!(p.bounds(), Some(([1, 0, 1], [10, 3, 13])));
    assert!(p.overlaps.is_empty());
    assert_eq!(p.max_dup_index(), 0);
    assert!(p.pieces.iter().all(|x| x.dup.outcome == DupOutcome::Unique));
    assert_eq!(
        p.pieces[0].collision_name.as_deref(),
        Some("Tracks/sta/Start0_dup")
    );
}

#[test]
fn balloon_variants_and_low_models() {
    let cat = catalog();
    let t = read(&stadium(vec![tp(9, 0, 3, 3, 3), tp(4, 0, 0, 0, 0)])).unwrap();
    for (v, want) in [
        (0, "balloon"),
        (1, "balloonF"),
        (2, "balloonFB"),
        (7, "balloon"),
    ] {
        let p = tracks::place(
            "t",
            &t,
            &cat,
            &code(),
            PlaceOptions { balloon_variant: v },
            &|_| true,
        )
        .unwrap();
        assert_eq!(p.pieces[0].model, format!("Tracks/sta/{want}"));
        assert_eq!(
            p.pieces[0].low_model,
            Some(format!("Tracks/sta/{want}_low"))
        );
    }
}

#[test]
fn start_point_drop_and_camera() {
    let cat = catalog();
    let p = place(&stadium(vec![tp(4, 1, 10, 0, 10)]), &cat).unwrap();
    let sp = tracks::start_point(&p, &cat).unwrap().unwrap();
    // Ground offset (0, 1, 0) rotated stays (0, 1, 0); direction (0, 0, −0xFFF) turned by rotation 1.
    assert_eq!(sp.point, [10 << 17, 0x59A + 0xCD + 0x1000, 10 << 17]);
    assert_eq!(
        sp.direction,
        fx::Mtx43::rot_y(4096, 6).mul_vec33([0, 0, -0xFFF])
    );
    let bodies = tracks::start_bodies(&p, sp.piece);
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].hzc_path, "graphics/Tracks/sta/Start.hzc");
    // A floor 0.25 above the piece position: the drop hits it, not the ground plane.
    let mesh = floor_hzc(0x400);
    let d = tracks::drop_start(sp.point, &[(bodies[0].matrix, &mesh)]).unwrap();
    let hit = d.hit.unwrap();
    assert!(matches!(
        hit.surface,
        DropSurface::Mesh {
            body: 0,
            triangle: 0
        }
    ));
    assert!(
        (hit.point[1] - (sp.piece_position[1] + 0x400)).abs() <= 2,
        "{hit:?}"
    );
    assert_eq!(d.point[1], hit.point[1] - tracks::DROP_LIFT);
    // Without meshes: the ground plane.
    assert_eq!(
        tracks::drop_start(sp.point, &[])
            .unwrap()
            .hit
            .map(|h| h.surface),
        Some(DropSurface::Ground)
    );
    let m = tracks::start_matrix(d.point, sp.direction).unwrap();
    let cam = tracks::chase1_at_rest(&Chase1Params::default(), &m).unwrap();
    assert_eq!(cam.fov, 0x32000);
    assert!(cam.target[1] >= 0x59A && cam.eye[1] >= 0xD9A);
}

#[test]
fn rally_order_pillars_and_piece_45_over_57() {
    let cat = catalog();
    let bytes = track(vec![
        row("Environment", 2),
        tp(31, 0, 0, 0, 0),
        // A piece 45 at row 5: pillars 1 + 4 cells (bits 0 and 2).
        tp(0x2D, 0, 5, 5, 5),
        // A piece 45 at row 4 over 57s in rows 0..3: the rule leaves it without pillars.
        tp(0x2D, 0, 8, 4, 8),
        tp(0x39, 0, 8, 0, 8),
        tp(0x39, 0, 8, 1, 8),
        tp(0x39, 0, 8, 2, 8),
        tp(0x39, 0, 8, 3, 8),
        // A piece 45 at row 6 with a 57 at row 2: pillars from row 3, height 6 − 2 − 1 = 3 (1 + 2).
        tp(0x2D, 0, 12, 6, 12),
        tp(0x39, 0, 12, 2, 12),
    ]);
    let p = place(&bytes, &cat).unwrap();
    let ids: Vec<u8> = p.pieces.iter().map(|x| x.id).collect();
    assert_eq!(ids, [0x39, 0x39, 0x39, 0x39, 0x39, 31, 0x2D, 0x2D, 0x2D]);
    assert_eq!(p.pieces[5].file_index, 0);
    let p1 = &p.pieces[6];
    assert!(p1.raised && p1.pillar_layers);
    let parts: Vec<(u8, i32, u8)> = p1
        .pillars
        .iter()
        .map(|x| (x.id, x.base, x.height))
        .collect();
    assert_eq!(parts, [(0x80, 0, 1), (0x82, 1, 4)]);
    assert_eq!(p1.pillars[1].position, [5 << 17, 0x8000 + 0x59A, 5 << 17]);
    assert_eq!(p1.pillars[0].model, "Tracks/ral/Pil1");
    assert_eq!(p1.pillar_cells.len(), 5);
    assert_eq!(
        p1.pillars[0].collision_name.as_deref(),
        Some("Tracks/ral/Pil10_dup")
    );
    let p2 = &p.pieces[7];
    assert!(p2.pillar_layers);
    assert!(
        p2.pillars.is_empty(),
        "45 directly over a 57 column has no pillars"
    );
    assert_eq!(
        p2.cells_over_57,
        vec![[8, 0, 8], [8, 1, 8], [8, 2, 8], [8, 3, 8]]
    );
    assert!(p2.pillar_cells.is_empty());
    assert_eq!(p2.pillar_rebuilds, 4);
    let p3 = &p.pieces[8];
    let parts: Vec<(u8, i32, u8)> = p3
        .pillars
        .iter()
        .map(|x| (x.id, x.base, x.height))
        .collect();
    assert_eq!(parts, [(0x80, 3, 1), (0x81, 4, 2)]);
    // Its 57 cell is kept; the other pillar-layer cells are still written (rows 0, 1, 3, 4, 5).
    assert_eq!(p3.cells_over_57, vec![[12, 2, 12]]);
    assert_eq!(p3.pillar_cells.len(), 5);
    assert_eq!(p.grid.get(12, 2, 12), Some(4));
    // Dup variants: the four stacked 57s are on different rows (no neighbours on their own row).
    assert!(p.pieces[..4].iter().all(|x| x.dup.index == 0));
}

#[test]
fn dup_indices_and_the_index_zero_quirk() {
    let cat = catalog();
    // Four roads in a row on row 0: index 0 never finds its neighbours (variant 0); 1 sees 0's variant 0 and
    // 2's constructor 0 → 1; 2 sees 1 (1) and 3 (0) → 2; 3 sees 2 (2) → 0.
    let p = place(
        &stadium(vec![
            tp(1, 0, 3, 0, 3),
            tp(1, 0, 4, 0, 3),
            tp(1, 0, 5, 0, 3),
            tp(1, 0, 6, 0, 3),
            tp(4, 0, 0, 0, 0),
        ]),
        &cat,
    )
    .unwrap();
    let d: Vec<(u8, DupOutcome)> = p
        .pieces
        .iter()
        .map(|x| (x.dup.index, x.dup.outcome))
        .collect();
    assert_eq!(
        d,
        [
            (0, DupOutcome::NoNeighbour),
            (1, DupOutcome::Chosen),
            (2, DupOutcome::Chosen),
            (0, DupOutcome::Chosen),
            (0, DupOutcome::Unique),
        ]
    );
    assert!(p.index0_has_same_id_neighbour);
    assert_eq!(
        p.pieces[1].collision_name.as_deref(),
        Some("Tracks/sta/Road1_dup")
    );
    // Every empty cell of the layer is a modelled pieces[255] read: 400 cells − 5 pieces.
    assert_eq!(p.pieces[1].dup.phantom.reads, 395);
    assert_eq!(p.pieces[4].dup.phantom.reads, 0, "unique ids never scan");
    assert!(!p.phantom_could_alias());
    // Overlapping copies: reported, not rejected.
    let p = place(
        &stadium(vec![
            tp(1, 0, 3, 0, 3),
            tp(1, 2, 3, 0, 3),
            tp(4, 0, 0, 0, 0),
        ]),
        &cat,
    )
    .unwrap();
    assert_eq!(p.overlaps.len(), 1);
    assert_eq!(p.overlaps[0].pieces, vec![0, 1]);
}

#[test]
fn table_defaults_and_order() {
    // No header rows: Stadium, day, 1 lap, no author time.
    let t = read(&track(vec![tp(4, 0, 0, 0, 0)])).unwrap();
    assert_eq!(t.environment, Environment::Stadium);
    assert_eq!(t.time_of_day, TimeOfDay::Day);
    assert_eq!((t.lap_count, t.has_lap_count_row), (1, false));
    assert_eq!(t.author_time, None);
    // A piece before the Environment row keeps Stadium's Y offset; later rows overwrite earlier ones.
    let cat = catalog();
    let bytes = track(vec![
        tp(1, 0, 0, 0, 0),
        row("Environment", 1),
        row("Environment", 1),
        tp(1, 0, 1, 0, 0),
        arr(vec![s("AuthorName"), s("abcdefghijkl")]),
        row("AuthorTime", 3),
        L::T(vec![(n(1), s("AuthorTime")), (n(2), L::N(-5))]),
    ]);
    let t = read(&bytes).unwrap();
    assert!(t.has_piece_before_environment());
    assert_eq!(t.author_name.as_deref(), Some(&b"abcdefghi"[..]));
    assert_eq!(t.author_time, Some(-5));
    let p = tracks::place("t", &t, &cat, &code(), PlaceOptions::default(), &|_| false).unwrap();
    assert_eq!(p.pieces[0].position[1], 0x59A + 0xCD);
    assert_eq!(p.pieces[1].position[1], 0x59A);
    assert_eq!(p.pieces[0].model, "Tracks/des/DesRoad");
}

fn expect_schema(bytes: &[u8], needle: &str) {
    match read(bytes) {
        Err(TrackError::Schema { reason, .. }) => {
            assert!(reason.contains(needle), "{reason:?} lacks {needle:?}")
        }
        other => panic!("expected a schema error with {needle:?}, got {other:?}"),
    }
}

fn expect_placement(bytes: &[u8], needle: &str) {
    match place(bytes, &catalog()) {
        Err(TrackError::Placement { reason, .. }) => {
            assert!(reason.contains(needle), "{reason:?} lacks {needle:?}")
        }
        other => panic!("expected a placement error with {needle:?}, got {other:?}"),
    }
}

#[test]
fn hostile_tables_are_typed_errors() {
    expect_schema(&chunk(&[("Other", n(1))]), "missing");
    expect_schema(&chunk(&[("Track", n(1))]), "expected a table");
    expect_schema(&track(vec![n(1)]), "row is a number");
    expect_schema(&track(vec![row("Environmen", 0)]), "row type");
    expect_schema(&track(vec![row("TrackPieces", 0)]), "row type");
    expect_schema(&track(vec![arr(vec![n(1), n(1)])]), "row type");
    expect_schema(
        &track(vec![arr(vec![s("TrackPiece"), n(1), n(0), n(0), n(0)])]),
        "exactly 6 fields",
    );
    expect_schema(
        &track(vec![arr(vec![
            s("TrackPiece"),
            n(1),
            n(0),
            n(0),
            n(0),
            n(0),
            n(0),
        ])]),
        "exactly 6 fields",
    );
    expect_schema(&track(vec![arr(vec![s("LapCount")])]), "exactly 2 fields");
    expect_schema(
        &track(vec![L::T(vec![(n(1), s("LapCount")), (n(3), n(1))])]),
        "exactly 2 fields",
    );
    expect_schema(
        &track(vec![arr(vec![
            s("TrackPiece"),
            s("1"),
            n(0),
            n(0),
            n(0),
            n(0),
        ])]),
        "expected a number",
    );
    expect_schema(
        &track(vec![arr(vec![s("AuthorName"), n(1)])]),
        "author name",
    );
    expect_schema(&track(vec![row("Environment", 3)]), "environment 3");
    expect_schema(&track(vec![row("Environment", -1)]), "environment -1");
    expect_schema(&track(vec![row("TimeOfDay", 3)]), "time of day 3");
    expect_schema(&track(vec![row("LapCount", 0)]), "lap count 0");
    expect_schema(&track(vec![row("LapCount", 256)]), "lap count 256");
    expect_schema(&track(vec![tp(0, 0, 0, 0, 0)]), "piece id 0");
    expect_schema(&track(vec![tp(256, 0, 0, 0, 0)]), "piece id 256");
    expect_schema(&track(vec![tp(1, 4, 0, 0, 0)]), "rotation 4");
    expect_schema(&track(vec![tp(1, -1, 0, 0, 0)]), "rotation -1");
    expect_schema(&track(vec![tp(1, 0, 20, 0, 0)]), "outside 0..19");
    expect_schema(&track(vec![tp(1, 0, 0, -1, 0)]), "outside 0..19");
    expect_schema(
        &track(vec![arr(vec![
            s("TrackPiece"),
            n(1),
            n(0),
            L::N(0x1800),
            n(0),
            n(0),
        ])]),
        "not a whole number",
    );
    // Too many pieces / rows: limits before storing.
    let many: Vec<L> = (0..=MAX_PIECES as i32)
        .map(|i| tp(1, 0, i % 20, 0, i / 20))
        .collect();
    assert!(
        matches!(read(&track(many)), Err(TrackError::Limit { limit, .. }) if limit == MAX_PIECES)
    );
    let rows: Vec<L> = (0..=MAX_ROWS).map(|_| row("LapCount", 1)).collect();
    assert!(
        matches!(read(&track(rows)), Err(TrackError::Limit { limit, .. }) if limit == MAX_ROWS)
    );
    // Exactly 127 pieces is fine.
    let ok: Vec<L> = (0..MAX_PIECES as i32)
        .map(|i| tp(1, 0, i % 20, 0, i / 20))
        .collect();
    assert_eq!(read(&track(ok)).unwrap().pieces.len(), MAX_PIECES);
    // Catalog-dependent checks.
    expect_placement(
        &stadium(vec![tp(5, 0, 0, 0, 0)]),
        "not in the Stadium catalog",
    );
    expect_placement(
        &track(vec![row("Environment", 1), tp(4, 0, 0, 0, 0)]),
        "not in the Desert catalog",
    );
    // The 2×1×1 piece at x = 0, rotation 0, covers x = −1.
    expect_placement(&stadium(vec![tp(2, 0, 0, 0, 0)]), "outside the grid");
    // Rotated by 1 it extends +z instead: z = 19 covers z = 20.
    expect_placement(&stadium(vec![tp(2, 1, 5, 0, 19)]), "outside the grid");
    // A raised piece 45 at row 19 never gets pillars (G > 15), but at the top row is fine.
    let p = place(
        &track(vec![row("Environment", 2), tp(0x2D, 0, 5, 19, 5)]),
        &catalog(),
    )
    .unwrap();
    assert!(p.pieces[0].pillars.is_empty() && !p.pieces[0].pillar_layers);
}

#[test]
fn truncated_and_mutated_tracks_never_panic() {
    let cat = catalog();
    let good = stadium(vec![
        tp(4, 0, 10, 0, 10),
        tp(1, 1, 10, 2, 11),
        tp(2, 2, 5, 0, 5),
        tp(24, 0, 10, 0, 12),
    ]);
    place(&good, &cat).unwrap();
    let mut outcomes = [0usize; 2];
    for len in 0..good.len() {
        outcomes[usize::from(place(&good[..len], &cat).is_ok())] += 1;
    }
    let mut rng = Rng::new(0x7EAC);
    for _ in 0..3000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(b.len());
            b[at] = rng.next_u64() as u8;
        }
        if let Ok(t) = read(&b) {
            for v in 0..3 {
                let r = tracks::place(
                    "t",
                    &t,
                    &cat,
                    &code(),
                    PlaceOptions { balloon_variant: v },
                    &|_| true,
                );
                outcomes[usize::from(r.is_ok())] += 1;
                if let Ok(p) = r {
                    let _ = tracks::start_point(&p, &cat);
                }
            }
        } else {
            outcomes[0] += 1;
        }
    }
    assert!(outcomes[0] > 0 && outcomes[1] > 0, "{outcomes:?}");
    eprintln!(
        "mutations: {} rejected, {} placed",
        outcomes[0], outcomes[1]
    );
}

#[test]
fn placement_code_and_configs() {
    // Overlay 2 of the wrong size is rejected; a zero image reads zeros.
    assert!(matches!(
        TrackCode::from_overlay(&[0; 16]),
        Err(TrackError::Overlay(_))
    ));
    let zero = vec![0u8; tmds_core::pieces::code::OVERLAY2_SIZE as usize];
    let c = TrackCode::from_overlay(&zero).unwrap();
    assert_eq!(c.y_offset, [0; 3]);
    // config/tracks: the key matches ignoring case, nil reads 0, no entry → the defaults.
    let entry = |v: i32| arr((0..26).map(|i| L::N(v + i)).collect());
    let cfg = chunk(&[(
        "tracks",
        L::T(vec![
            (s("STA_DAY"), entry(200)),
            (s("des_set"), arr(vec![n(1)])),
        ]),
    )]);
    let ev = tracks::evaluate_chunk("cfg", &cfg).unwrap();
    let p = tracks::read_preset(&ev, Environment::Stadium, TimeOfDay::Day).unwrap();
    assert!(p.from_config);
    assert_eq!(p.fog_color, [200, 201, 202]);
    assert_eq!(p.sky_spin_raw, 224);
    assert_eq!(p.sky_spin_speed, fx::mul(224, 0x29));
    assert_eq!(p.sky_angle, 225);
    assert_eq!(p.numbers()[25], 225);
    let d = tracks::read_preset(&ev, Environment::Desert, TimeOfDay::Set).unwrap();
    assert_eq!(d.fog_color, [1 << 12, 0, 0]);
    assert_eq!(d.ground_color, [0; 3]);
    let r = tracks::read_preset(&ev, Environment::Rally, TimeOfDay::Rise).unwrap();
    assert!(!r.from_config);
    assert_eq!(r.fog_color, [0xE14, 0xD9A, 0xFD7]);
    let bad = chunk(&[("tracks", L::T(vec![(s("sta_rise"), n(1))]))]);
    let ev = tracks::evaluate_chunk("cfg", &bad).unwrap();
    assert!(matches!(
        tracks::read_preset(&ev, Environment::Stadium, TimeOfDay::Rise),
        Err(TrackError::Schema { .. })
    ));
    // config/cameras: a found entry with a missing key reads 0 for it.
    let cams = chunk(&[(
        "cameras",
        L::T(vec![(
            s("STA"),
            L::T(vec![(s("Chase1Height"), n(3)), (s("Chase1FOV"), n(70))]),
        )]),
    )]);
    let ev = tracks::evaluate_chunk("cams", &cams).unwrap();
    let c = tracks::read_chase1_params(&ev, Environment::Stadium).unwrap();
    assert_eq!((c.height, c.fov, c.distance), (3 << 12, 70 << 12, 0));
    assert_eq!(
        tracks::read_chase1_params(&ev, Environment::Desert).unwrap(),
        Chase1Params::default()
    );
    // Progression: rows at their index; an index outside 1..15 is rejected.
    let prow = |idx: i32| {
        arr(vec![
            s("easy"),
            n(idx),
            n(0),
            n(0),
            n(0),
            n(3),
            n(5),
            n(8),
            n(10),
        ])
    };
    let pla = chunk(&[("PlatformProgression", arr(vec![prow(4)]))]);
    let puz = chunk(&[("PuzzleProgression", arr(vec![prow(15)]))]);
    let prog = Progression::read(
        &tracks::evaluate_chunk("p", &pla).unwrap(),
        &tracks::evaluate_chunk("q", &puz).unwrap(),
    )
    .unwrap();
    let r = prog.platform(tracks::Difficulty::Easy, 0).unwrap();
    assert_eq!((r.difficulty, r.retries), (1, [3, 5, 8]));
    assert_eq!(
        prog.puzzle(tracks::Difficulty::Extreme, 2).unwrap().times,
        [3 << 12, 5 << 12, 8 << 12]
    );
    let bad = chunk(&[("PlatformProgression", arr(vec![prow(16)]))]);
    assert!(matches!(
        Progression::read(
            &tracks::evaluate_chunk("p", &bad).unwrap(),
            &tracks::evaluate_chunk("q", &puz).unwrap()
        ),
        Err(TrackError::Schema { .. })
    ));
}

#[test]
fn roles_follow_the_environment() {
    let cat = catalog();
    // A multilap start gets the number after the checkpoints and counts.
    let p = place(
        &stadium(vec![
            tp(24, 0, 1, 0, 1),
            tp(23, 0, 3, 0, 3),
            tp(4, 0, 5, 0, 5),
        ]),
        &cat,
    )
    .unwrap();
    assert_eq!(p.start, Some(1), "the first start-or-multilap piece");
    assert_eq!(p.pieces[1].roles, vec![Role::Multilap]);
    assert_eq!(p.pieces[1].checkpoint_number, Some(1));
    assert_eq!(p.checkpoint_count, 2);
    assert_eq!(p.finish, vec![1], "a multilap piece is a finish line");
    // No start piece: no start point.
    let p = place(&stadium(vec![tp(1, 0, 1, 0, 1)]), &cat).unwrap();
    assert_eq!(p.start, None);
    assert_eq!(tracks::start_point(&p, &cat).unwrap(), None);
}

// ---- The start drop (§5.3). ----

/// The drop from the origin onto one mesh at the origin: (triangle, distance).
fn drop_on(mesh: &Hzc) -> Option<(usize, i32)> {
    let hit = tracks::drop_start([0; 3], &[(Mtx43::IDENTITY, mesh)])
        .unwrap()
        .hit?;
    match hit.surface {
        DropSurface::Mesh { body: 0, triangle } => Some((triangle, hit.distance)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_drop_only_sees_the_grid_cells_along_the_segment() {
    // The road 1 below S and a face 8 above it: |distance| ≤ 10 for both and the face's is smaller (−8), but its
    // grid layer (4..12) is above S's (−4..4), where the walk starts.
    let mesh = layered_hzc(&[-(1 << 12), 8 << 12], &[0, 1]);
    let (t, d) = drop_on(&mesh).expect("a hit");
    assert_eq!(t, 0, "the road, not the face above");
    assert!((d - (1 << 12)).abs() <= 2, "{d}");
    // Without its grid the same mesh offers every triangle, as the game does, and the face above wins.
    let mut open = mesh.clone();
    open.grid = None;
    let (t, d) = drop_on(&open).expect("a hit");
    assert_eq!(t, 1);
    assert!((d + (8 << 12)).abs() <= 8, "{d}");
    // A face above S in S's own cell is a candidate and wins with its negative distance.
    let (t, d) = drop_on(&layered_hzc(&[-(1 << 12), 2 << 12], &[0, 1])).expect("a hit");
    assert_eq!(t, 1);
    assert!((d + (2 << 12)).abs() <= 2, "{d}");
    // Layers below S are walked down to S − 10. The segment's direction is −0xFFF, not −1.0: 9 units read 9.002.
    let (t, d) = drop_on(&layered_hzc(&[8 << 12, -(9 << 12)], &[0, 1])).expect("a hit");
    assert_eq!(t, 1);
    assert!((d - (9 << 12)).abs() <= 10, "{d}");
}

#[test]
fn equal_distances_follow_the_cell_chain() {
    // Two coincident faces: the one ahead in the cell's chain wins, not the lower triangle index.
    let y = -(1 << 12);
    assert_eq!(
        drop_on(&layered_hzc(&[y, y], &[0, 1])).map(|h| h.0),
        Some(1)
    );
    assert_eq!(
        drop_on(&layered_hzc(&[y, y], &[1, 0])).map(|h| h.0),
        Some(0)
    );
}

#[test]
fn the_drop_follows_a_moved_and_turned_body() {
    // The query goes through the inverse matrix: the same mesh, turned a quarter and moved.
    let mesh = layered_hzc(&[-(1 << 12), 8 << 12], &[0, 1]);
    let mut m = Mtx43::rot_y(4096, 6);
    m.m[3] = [300 << 12, 40 << 12, 500 << 12];
    let d = tracks::drop_start(m.m[3], &[(m, &mesh)]).unwrap();
    let hit = d.hit.expect("a hit");
    assert_eq!(
        hit.surface,
        DropSurface::Mesh {
            body: 0,
            triangle: 0
        }
    );
    assert!((hit.point[1] - (39 << 12)).abs() <= 2, "{hit:?}");
    let inv = m.inverse().expect("invertible");
    for v in inv.mul_vec43(m.m[3]) {
        assert!(v.abs() <= 0x800, "{v}");
    }
}

#[test]
fn the_last_added_body_hit_wins() {
    // castSegment tests the last added shape first and hits[0] is the first hit, not the nearest.
    let near = floor_hzc(-(1 << 12));
    let far = floor_hzc(-(5 << 12));
    let below = floor_hzc(-(50 << 12));
    let id = Mtx43::IDENTITY;
    let surface = |meshes: &[(Mtx43, &Hzc)]| {
        tracks::drop_start([0; 3], meshes)
            .unwrap()
            .hit
            .map(|h| h.surface)
    };
    let body = |body| Some(DropSurface::Mesh { body, triangle: 0 });
    assert_eq!(surface(&[(id, &near), (id, &far)]), body(1));
    assert_eq!(surface(&[(id, &far), (id, &near)]), body(1));
    // A body out of reach is passed over.
    assert_eq!(surface(&[(id, &near), (id, &far), (id, &below)]), body(1));
    assert_eq!(surface(&[(id, &near), (id, &below)]), body(0));
}

#[test]
fn raised_start_uses_the_raised_offset() {
    let cat = catalog();
    let p = place(&stadium(vec![tp(4, 0, 10, 1, 10)]), &cat).unwrap();
    assert!(p.pieces[0].raised);
    let sp = tracks::start_point(&p, &cat).unwrap().unwrap();
    assert_eq!(sp.offset, [0, 2 << 12, 0]);
    assert_eq!(sp.point[1], 0x8000 + 0x59A + 0xCD + (2 << 12));
}

#[test]
fn a_start_index_outside_the_pieces_is_an_error() {
    let cat = catalog();
    let mut p = place(&stadium(vec![tp(4, 0, 10, 0, 10)]), &cat).unwrap();
    p.start = Some(99);
    assert!(matches!(
        tracks::start_point(&p, &cat),
        Err(TrackError::Math(_))
    ));
    assert!(tracks::start_bodies(&p, 99).is_empty());
}

#[test]
fn camera_up_starts_from_the_cars_up() {
    // A car rolled 30° to the right-hand side: up = (0.5, 0.866, 0), forward +Z.
    let car = Mtx43 {
        m: [
            [3547, -2048, 0],
            [2048, 3547, 0],
            [0, 0, 4096],
            [0, 100 << 12, 0],
        ],
    };
    let p = Chase1Params::default();
    let cam = tracks::chase1_at_rest(&p, &car).unwrap();
    // up = car up + (normalise(up with x and z halved) − car up) / 2 (upDamp 2.0), normalised.
    let (ux, uy) = (0.5f64, 0.75f64.sqrt());
    let n = (ux * ux / 4.0 + uy * uy).sqrt();
    let (x, y) = (ux + (ux / 2.0 / n - ux) / 2.0, uy + (uy / n - uy) / 2.0);
    let len = (x * x + y * y).sqrt();
    for (got, want) in cam.up.iter().zip([x / len, y / len, 0.0]) {
        assert!(
            (f64::from(*got) / 4096.0 - want).abs() < 0.002,
            "{:?} vs {want}",
            cam.up
        );
    }
}

// ---- Placement limits and rare outcomes. ----

#[test]
fn place_checks_hand_built_tables() {
    let cat = catalog();
    let good = read(&stadium(vec![tp(1, 1, 3, 0, 4)])).unwrap();
    let try_place =
        |t: &TrackTable| tracks::place("t", t, &cat, &code(), PlaceOptions::default(), &|_| false);
    assert!(try_place(&good).is_ok());
    // 128 and 256 rows: the typed limit, before anything is placed.
    for n in [MAX_PIECES + 1, 256, 5000] {
        let mut t = good.clone();
        t.pieces = vec![good.pieces[0].clone(); n];
        assert!(
            matches!(try_place(&t), Err(TrackError::Limit { limit, .. }) if limit == MAX_PIECES),
            "{n}"
        );
    }
    // Fields that disagree with the raw numbers. 0x0800_0000 · 32 wraps to world 0.
    let edits: [fn(&mut tracks::PieceRow); 7] = [
        |r| r.raw[2] = 0x0800_0000,
        |r| r.cell[0] = 7,
        |r| r.cell = [255; 3],
        |r| r.id = 2,
        |r| r.raw[0] = 0x101 << 12,
        |r| r.rotation = 2,
        |r| r.raw[4] += 1,
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut t = good.clone();
        edit(&mut t.pieces[0]);
        match try_place(&t) {
            Err(TrackError::Placement { reason, .. }) => {
                assert!(reason.contains("raw numbers"), "{i}: {reason}")
            }
            other => panic!("edit {i}: {other:?}"),
        }
    }
}

#[test]
fn exhausted_dup_variants_leave_no_collision() {
    // Piece 50 covers four cells five apart, so it can touch many others; a dense random layer soon holds one
    // whose neighbours use all nine variants.
    let cat = catalog();
    let mut rng = Rng::new(0x5EED);
    let mut found = 0;
    for _ in 0..40 {
        let rows = (0..MAX_PIECES)
            .map(|_| tp(50, 0, 4 + rng.below(12) as i32, 0, rng.below(12) as i32))
            .collect();
        let p = place(&stadium(rows), &cat).unwrap();
        for x in &p.pieces {
            assert_eq!(
                x.dup.outcome == DupOutcome::Exhausted,
                x.dup.seen.iter().all(|&s| s)
            );
            if x.dup.outcome == DupOutcome::Exhausted {
                assert_eq!((x.dup.index, &x.collision_name), (0, &None));
                found += 1;
            } else {
                assert!(x.collision_name.is_some());
            }
        }
    }
    assert!(found > 0, "no exhausted piece in 40 layers");
}

#[test]
fn a_pillar_part_with_its_own_pillars_is_rejected() {
    // Rally part 0x81 with a raised model and a combo of its own; at row 3 a 45 stacks 0x80 then 0x81 at row 1.
    let combos = || {
        vec![
            arr(vec![s("0x2D"), s("0x80")]),
            arr(vec![s("0x81"), s("0x80")]),
        ]
    };
    let bytes = |y| track(vec![row("Environment", 2), tp(0x2D, 0, 5, y, 5)]);
    let cat = catalog_with(&["Pil2", "Pil2Air"], combos());
    match place(&bytes(3), &cat) {
        Err(TrackError::Placement { reason, .. }) => {
            assert!(reason.contains("recurse"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    // Not raised (no second name), or at the ground: no recursion.
    assert!(place(&bytes(3), &catalog_with(&["Pil2"], combos())).is_ok());
    assert!(place(&bytes(2), &cat).is_ok());
}

#[test]
fn finish_trigger_offset_turns_with_the_piece() {
    // A finish trigger's Z offset is turned with the piece; a checkpoint's is added to z as it is (§5.2).
    let cat = catalog();
    let p = place(
        &stadium(vec![
            tp(7, 1, 10, 0, 10),
            tp(24, 1, 5, 0, 5),
            tp(4, 0, 0, 0, 0),
        ]),
        &cat,
    )
    .unwrap();
    let offset = |i: usize| -> [i32; 3] {
        let t = &p.triggers[i];
        let base = p.pieces[t.piece].position;
        std::array::from_fn(|a| t.matrix.m[3][a] - base[a])
    };
    // Row 2 at rotation 1 is (4096, 0, 6): offset z 2 → (2.0, 1.0, 12 raw).
    assert_eq!(p.triggers[0].kind, TriggerKind::Finish);
    assert_eq!(offset(0), [0x2000, 0x1000, 12]);
    assert_eq!(offset(1), [0x2000, 0x1000, 0x2000]);
}

// ---- Hostile tables. ----

#[test]
fn rows_sharing_an_oversized_table_are_rejected_before_the_scan() {
    // NEWTABLE with 4 << 14 = 65536 array slots, two of them used: a valid LapCount row but for its size.
    let big = || L::Sized((14 << 3) | 4, vec![(n(1), s("LapCount")), (n(2), n(1))]);
    let rows = (0..1000).map(|_| L::G("Big")).collect();
    let bytes = chunk(&[("Big", big()), ("Track", arr(rows))]);
    expect_schema(&bytes, "slots");
    let progression = chunk(&[
        ("Big", big()),
        (
            "PlatformProgression",
            arr((0..1000).map(|_| L::G("Big")).collect()),
        ),
    ]);
    let ev = tracks::evaluate_chunk("p", &progression).unwrap();
    match Progression::read(&ev, &ev) {
        Err(TrackError::Schema { reason, .. }) => assert!(reason.contains("slots"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn long_keys_are_cut_in_errors() {
    let long = "k".repeat(60_000);
    for bytes in [
        chunk(&[("Track", L::T(vec![(s(&long), n(1))]))]),
        track(vec![L::T(vec![(s(&long), n(1))])]),
    ] {
        let text = read(&bytes).unwrap_err().to_string();
        assert!(text.len() < 600, "{} bytes", text.len());
        assert!(text.contains("kkkk"), "{text}");
    }
}

#[test]
fn progression_counts_are_bytes() {
    // PlatformProgressionEntry::medals is u8: 259 is stored as 3, 256 as 0; coppers are s16.
    let prow = arr(vec![
        s("easy"),
        n(4),
        n(258),
        n(1),
        n(2),
        n(259),
        n(256),
        n(255),
        n(40_000),
    ]);
    let chunk = chunk(&[
        ("PlatformProgression", arr(vec![prow.clone()])),
        ("PuzzleProgression", arr(vec![prow])),
    ]);
    let ev = tracks::evaluate_chunk("p", &chunk).unwrap();
    let prog = Progression::read(&ev, &ev).unwrap();
    let r = prog.platform(tracks::Difficulty::Easy, 0).unwrap();
    assert_eq!(r.retries, [3, 0, 255]);
    assert_eq!(r.required_medals, [2, 1, 2]);
    assert_eq!(r.coppers, 40_000 - 65_536);
    // Puzzle times are s32 and keep every bit.
    let z = prog.puzzle(tracks::Difficulty::Easy, 0).unwrap();
    assert_eq!(z.times, [259 << 12, 256 << 12, 255 << 12]);
    assert_eq!(z.required_medals, [2, 1, 2]);
}

// ---- Lights and sky. ----

#[test]
fn lights_point_where_the_scene_code_aims_them() {
    let near = |got: [i32; 3], want: [f64; 3]| {
        let len = want.iter().map(|v| v * v).sum::<f64>().sqrt();
        for (g, w) in got.iter().zip(want) {
            assert!(
                (f64::from(*g) - 4096.0 * w / len).abs() <= 2.0,
                "{got:?} vs {want:?}"
            );
        }
    };
    let l = tracks::fixed_lights().unwrap();
    assert_eq!((l[0], l[2]), (l[1], l[3]));
    near(l[0], [-4095.0, -5119.0, 0.0]);
    near(l[2], [2048.0, -6757.0, 2048.0]);
    // A camera looking along (3, −4, 4) · k: only the horizontal part (0.6, 0.8) counts.
    let mut cam = Mtx43::IDENTITY;
    cam.m[2] = [1500, -3000, 2000];
    let [(d1, c1), (d2, c2)] = tracks::camera_lights(&cam).unwrap();
    assert_eq!((c1, c2), (0x385, 0x68F));
    near(d1, [0.6 * 4096.0, -9829.0, 0.8 * 4096.0]);
    near(d2, [0.6 * 4096.0, -1637.0, 0.8 * 4096.0]);
    // Straight down: the game's normalize gives +Z for the zero vector.
    cam.m[2] = [0, -4096, 0];
    near(
        tracks::camera_lights(&cam).unwrap()[1].0,
        [0.0, -1637.0, 4096.0],
    );
}

#[test]
fn sky_angle_and_matrix() {
    let preset = tracks::ScenePreset {
        sky_angle: 0x6488 - 5,
        sky_spin_speed: 2,
        ..Default::default()
    };
    let sky = tracks::Sky::new(Environment::Desert, TimeOfDay::Set, &preset);
    assert_eq!(sky.model, "Sky/des/sky_set");
    // −5, −3, −1 from the wrap, then back to exactly 0 (not the overshoot), then on by 2.
    let angles: Vec<i32> = (0..5).map(|n| sky.angle_after(n)).collect();
    assert_eq!(angles, [0x6483, 0x6485, 0x6487, 0, 2]);
    assert_eq!(sky.next_angle(0x6487), 0);
    // angle_after is next_angle repeated, up to its cap.
    let mut a = sky.start_angle;
    for n in 1..=20_000u32 {
        a = sky.next_angle(a);
        if n % 997 == 0 {
            assert_eq!(a, sky.angle_after(n), "{n}");
        }
    }
    assert_eq!(
        sky.angle_after(u32::MAX),
        sky.angle_after(tracks::Sky::MAX_FRAMES)
    );
    // The matrix: turned about Y by the table, at the camera's x and z, y = 0.
    let m = tracks::Sky::matrix(0x1922, [5, 6, 7]).unwrap();
    assert_eq!(m.m, [[6, 0, -4096], [0, 4096, 0], [4096, 0, 6], [5, 0, 7]]);
}

// ---- Extreme values: nothing may panic (these tests run in a debug build, with overflow checks). ----

const EXTREMES: [i32; 6] = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX];

/// Every combination of [`EXTREMES`] on three axes, then `n` random vectors of mixed magnitudes.
fn hostile_vectors(rng: &mut Rng, n: usize) -> Vec<[i32; 3]> {
    let mut v = Vec::new();
    for x in EXTREMES {
        for y in EXTREMES {
            for z in EXTREMES {
                v.push([x, y, z]);
            }
        }
    }
    v.extend((0..n).map(|_| std::array::from_fn(|_| hostile_i32(rng))));
    v
}

fn hostile_i32(rng: &mut Rng) -> i32 {
    if rng.below(5) == 0 {
        EXTREMES[rng.below(6)]
    } else {
        (rng.next_u64() as i32) >> rng.below(32)
    }
}

fn hostile_matrix(rng: &mut Rng) -> Mtx43 {
    Mtx43 {
        m: std::array::from_fn(|_| std::array::from_fn(|_| hostile_i32(rng))),
    }
}

#[test]
fn extreme_vectors_never_panic() {
    let mut rng = Rng::new(0xC4);
    let vs = hostile_vectors(&mut rng, 3000);
    let mut some = 0usize;
    for (i, &a) in vs.iter().enumerate() {
        let b = vs[(i * 7 + 3) % vs.len()];
        let c = vs[(i * 13 + 5) % vs.len()];
        let _ = (fx::mag(a), fx::cross(a, b), fx::scale3(a, b[0]));
        some += usize::from(fx::normalize(a).is_some());
        some += usize::from(fx::look_at(a, b, c).is_some());
        some += usize::from(fx::basis_from_direction(a, b, c).is_some());
        some += usize::from(tracks::start_matrix(a, b).is_some());
        some += usize::from(tracks::Sky::matrix(a[0], b).is_some());
        assert_eq!(tracks::Ground::quads(a[1]).len(), 25);
        for v in a {
            let _ = (
                fx::round(v),
                fx::trunc_half(v),
                fx::floor(v),
                fx::mul(v, b[0]),
            );
            let _ = (fx::div(v, b[1]), fx::mod_s32(v, b[1]), fx::sin_cos(v));
            let _ = (fx::sin_cos_folded(v), fx::sin_cos_idx(v), tracks::color5(v));
            let _ = (HudTime::from_raw(v).digits(), tracks::custom_medal_times(v));
        }
        let m = hostile_matrix(&mut rng);
        let _ = (tracks::camera_lights(&m), m.inverse(), m.mul_vec43(a));
        let _ = Mtx43::rot_axis(a, b[0], b[1]);
        let sky = tracks::Sky {
            start_angle: a[0],
            spin_per_frame: a[1],
            ..tracks::Sky::new(
                Environment::Rally,
                TimeOfDay::Day,
                &tracks::ScenePreset::default(),
            )
        };
        let _ = sky.angle_after(5);
    }
    assert!(some > vs.len(), "{some} of the results exist");
}

#[test]
fn extreme_cameras_and_starts_never_panic() {
    let mut rng = Rng::new(0xC44);
    let vs = hostile_vectors(&mut rng, 3000);
    let mut posed = 0usize;
    for (i, &a) in vs.iter().enumerate() {
        let p = Chase1Params {
            height: a[0],
            distance: a[1],
            fov: a[2],
            direction_damp: hostile_i32(&mut rng),
            direction_damp_in_air: hostile_i32(&mut rng),
            up_damp: hostile_i32(&mut rng),
            roll_damp: hostile_i32(&mut rng),
            distance_multiplier: hostile_i32(&mut rng),
            look_at_offset: hostile_i32(&mut rng),
        };
        posed += usize::from(tracks::chase1_at_rest(&p, &hostile_matrix(&mut rng)).is_some());
        let car = tracks::start_matrix(a, vs[(i * 5 + 1) % vs.len()]);
        if let Some(car) = car {
            posed += usize::from(tracks::chase1_at_rest(&Chase1Params::default(), &car).is_some());
        }
    }
    assert!(posed > 1000, "{posed}");
    // The start point of a placement and catalog holding anything.
    let mut cat = catalog();
    let good = place(&stadium(vec![tp(4, 1, 10, 1, 10)]), &cat).unwrap();
    for &a in &vs {
        let mut p = good.clone();
        p.pieces[0].position = a;
        p.pieces[0].rotation = rng.next_u64() as u8;
        p.pieces[0].raised = rng.below(2) == 0;
        let info = cat.envs[0].pieces.get_mut(&4).unwrap();
        info.ground_offset = std::array::from_fn(|_| hostile_i32(&mut rng));
        info.raised_offset = std::array::from_fn(|_| hostile_i32(&mut rng));
        info.direction = std::array::from_fn(|_| hostile_i32(&mut rng));
        assert!(tracks::start_point(&p, &cat).unwrap().is_some());
    }
}

#[test]
fn extreme_drops_never_panic() {
    let mut rng = Rng::new(0xD409);
    let base = layered_hzc(&[-(1 << 12), 8 << 12, -(9 << 12)], &[0, 1, 2]);
    let mut points = hostile_vectors(&mut rng, 600);
    points.push([0; 3]);
    let mut too_many = 0;
    let (mut meshes, mut grounds) = (0usize, 0usize);
    for (i, &point) in points.iter().enumerate() {
        for hostility in 0..4 {
            let mut mesh = base.clone();
            if hostility >= 1 {
                for v in &mut mesh.vertices {
                    v[rng.below(3)] = hostile_i32(&mut rng);
                }
            }
            if hostility >= 2
                && let Some(g) = &mut mesh.grid
            {
                g.min[rng.below(3)] = hostile_i32(&mut rng);
                g.size[rng.below(3)] = hostile_i32(&mut rng);
            }
            if hostility >= 3 {
                // What `Hzc::parse` would reject: indices out of range, a chain with a cycle, dims that do not
                // match the cells.
                mesh.triangles[rng.below(3)][rng.below(3)] = rng.next_u64() as u16;
                if let Some(g) = &mut mesh.grid {
                    g.links[rng.below(3)].next = rng.below(4) as u16;
                    g.links[rng.below(3)].triangle = rng.next_u64() as u16;
                    g.cells[rng.below(3)] = rng.below(5) as u16;
                    if rng.below(2) == 0 {
                        g.dims[rng.below(3)] = rng.next_u64() as u32;
                    } else {
                        g.dims = std::array::from_fn(|_| rng.next_u64() as u32 | 1 << 31);
                    }
                }
            }
            // Mostly near the mesh, so that hits happen too.
            let p = if i % 3 == 0 {
                point
            } else {
                point.map(|v| v % 0x8000)
            };
            let m = if rng.below(2) == 0 {
                Mtx43::IDENTITY
            } else {
                hostile_matrix(&mut rng)
            };
            match tracks::drop_start(p, &[(m, &mesh), (Mtx43::IDENTITY, &base)]).map(|d| d.hit) {
                Ok(Some(h)) if h.surface == DropSurface::Ground => grounds += 1,
                Ok(Some(_)) => meshes += 1,
                Ok(None) => {}
                Err(tracks::TooManyCells) => too_many += 1,
            }
        }
    }
    assert!(meshes > 100 && grounds > 0, "{meshes} {grounds}");
    eprintln!("{too_many} through too many cells");
}
