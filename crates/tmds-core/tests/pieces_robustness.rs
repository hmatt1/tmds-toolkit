//! The piece catalog on Lua chunks built in-test (no ROM bytes): the schema rules of
//! `docs/formats/track-pieces.md` §1 and §6, typed errors for malformed catalogs, and truncated/mutated chunks
//! that never panic.

mod common;

use tmds_core::pieces::{
    Catalog, CodeTables, Environment, FolderEntry, ModelOffsetTable, PieceList, PiecesError, Role,
    RoleSets, Shape, Trigger,
};

// ---- A tiny Lua 5.0 chunk writer: globals assigned from constants, tables and other globals. ----

#[derive(Clone)]
enum L {
    N(i32),
    S(Vec<u8>),
    T(Vec<(L, L)>),
    /// The value of a global assigned earlier (shared table).
    G(&'static str),
}

fn n(v: i32) -> L {
    L::N(v << 12)
}
fn s(v: &str) -> L {
    L::S(v.as_bytes().to_vec())
}
/// An array `{v1, v2, ...}`.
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
            L::T(entries) => {
                self.code.push(abc(NEWTABLE, reg, 0, 0));
                for (key, val) in entries {
                    self.emit(key, reg + 1);
                    self.emit(val, reg + 2);
                    self.code.push(abc(SETTABLE, reg, reg + 1, reg + 2));
                }
            }
        }
    }
}

/// A chunk assigning `globals` in order.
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

// ---- The synthetic catalog. ----

fn code_tables() -> CodeTables {
    let shape = |id: u8, size: [u8; 3], grid: Vec<u8>| Shape {
        id,
        size,
        unk_0b: u8::from(grid.contains(&0)),
        grid_address: 0,
        grid,
    };
    let mut roles = RoleSets::default();
    roles.start.insert(3);
    roles.checkpoint.insert(5);
    roles.finish.insert(5);
    CodeTables {
        shapes: vec![
            shape(0, [1, 1, 1], vec![1]),
            shape(1, [2, 1, 1], vec![1, 0]),
        ],
        roles: [roles.clone(), RoleSets::default(), RoleSets::default()],
        model_offsets: vec![ModelOffsetTable {
            index: 3,
            sx: 2,
            sz: 1,
            offsets: [[0; 3], [0; 3], [-131071, 0, 0], [0, 0, 131072]],
        }],
    }
}

fn piece(id: &str, rest: Vec<L>) -> L {
    let mut v = vec![s(id)];
    v.extend(rest);
    arr(v)
}

fn sta_layout(extra: Vec<(&str, L)>) -> Vec<u8> {
    let mut g: Vec<(&str, L)> = vec![
        (
            "TP_Road",
            piece("0x01 ", vec![n(0), n(2), n(1), s("Road"), s("RoadAir")]),
        ),
        ("TP_Turn", piece("0X2", vec![n(1), s("Turn")])),
        (
            "TP_Start",
            piece(" 3 ", vec![n(0), n(1), n(1), s(""), s("StartAir")]),
        ),
        ("TP_Dup", piece("0x01", vec![n(1), n(1), n(1), s("Other")])),
        (
            "TP_Unused",
            piece("0x09", vec![n(0), n(1), n(1), s("Unused")]),
        ),
        (
            "Sub",
            arr(vec![
                arr(vec![n(0), L::G("TP_Road")]),
                arr(vec![n(1), L::G("TP_Turn")]),
                arr(vec![n(2), L::G("TP_Start")]),
                arr(vec![n(3), L::G("TP_Dup")]),
            ]),
        ),
        (
            "TopFolder",
            arr(vec![
                arr(vec![n(0), s("Sub"), s("0x34")]),
                arr(vec![n(1), piece("0x05", vec![n(1), n(1), n(1), s("Five")])]),
                arr(vec![n(2), s("Missing"), s("0x35")]),
            ]),
        ),
        (
            "PillarList",
            arr(vec![arr(vec![
                L::N(-4095),
                piece("0x80", vec![n(0), n(1), s("Pillar")]),
            ])]),
        ),
        ("TPV_1x1x1", n(0)),
        ("TPV_2x1x1", n(1)),
    ];
    g.extend(extra);
    chunk(&g)
}

fn marker(id: &str, nums: &[i32]) -> L {
    let mut v = vec![s(id)];
    v.extend(nums.iter().map(|&x| L::N(x)));
    arr(v)
}

fn sta_piece_data(extra: Vec<(&str, L)>) -> Vec<u8> {
    let mut g: Vec<(&str, L)> = vec![
        ("PieceDataCombo", arr(vec![arr(vec![s("0x01"), s("0x80")])])),
        (
            "PieceDataStart",
            arr(vec![marker("0x03", &[1, 2, 3, 4, 5, 6, 7, 8, 9])]),
        ),
        (
            "PieceDataCheckpoint",
            arr(vec![marker(
                "5",
                &[0, 0, 0, 0, 0, 0, 0, 0, -4095, 2 << 12, 1 << 12],
            )]),
        ),
        ("PieceDataFinish", arr(vec![])),
    ];
    g.extend(extra);
    chunk(&g)
}

fn small_layout(name: &str) -> Vec<u8> {
    chunk(&[
        (
            "TopFolder",
            arr(vec![arr(vec![n(0), piece("0x01", vec![n(0), s(name)])])]),
        ),
        ("TPV_1x1x1", n(0)),
    ])
}

fn empty_piece_data() -> Vec<u8> {
    chunk(&[
        ("PieceDataCombo", arr(vec![])),
        ("PieceDataStart", arr(vec![])),
        ("PieceDataCheckpoint", arr(vec![])),
        ("PieceDataFinish", arr(vec![])),
    ])
}

fn shop_row(id: &str, price: i32, env: i32, name: &str) -> L {
    shop_row_bytes(id, price, env, name.as_bytes())
}

fn shop_row_bytes(id: &str, price: i32, env: i32, name: &[u8]) -> L {
    arr(vec![
        s(id),
        n(price),
        n(env),
        n(0),
        L::S(name.to_vec()),
        n(100),
        L::N(-(2 << 12) + 1),
        n(0),
        n(3),
    ])
}

fn shop(rows: Vec<L>) -> Vec<u8> {
    chunk(&[("BlockShop", arr(rows))])
}

fn good_shop() -> Vec<u8> {
    shop(vec![
        shop_row("0x01", 50, 0, "STA_TP_Road"),
        // A Latin-1 key byte (0xE9) that is not UTF-8.
        shop_row_bytes("0x05", 75, 0, b"STA_Caf\xE9"),
        shop_row("0x01", 10, 1, "DES_X"),
    ])
}

struct Chunks {
    layouts: [Vec<u8>; 3],
    piece_data: [Vec<u8>; 3],
    shop: Vec<u8>,
}

fn good() -> Chunks {
    Chunks {
        layouts: [
            sta_layout(vec![]),
            small_layout("DesRoad"),
            small_layout("RalRoad"),
        ],
        piece_data: [
            sta_piece_data(vec![]),
            empty_piece_data(),
            empty_piece_data(),
        ],
        shop: good_shop(),
    }
}

fn build(c: &Chunks) -> Result<Catalog, PiecesError> {
    let l: Vec<&[u8]> = c.layouts.iter().map(Vec::as_slice).collect();
    let p: Vec<&[u8]> = c.piece_data.iter().map(Vec::as_slice).collect();
    Catalog::from_chunks(code_tables(), &l, &p, &c.shop)
}

#[test]
fn synthetic_catalog_follows_the_schema() {
    let cat = build(&good()).unwrap_or_else(|e| panic!("{e}"));
    let sta = cat.env(Environment::Stadium);
    assert_eq!(
        sta.pieces.keys().copied().collect::<Vec<_>>(),
        [1, 2, 3, 5, 0x80]
    );
    let order: Vec<u8> = sta.pieces_in_walk_order().iter().map(|p| p.id).collect();
    assert_eq!(order, [1, 2, 3, 5, 0x80]);

    // {id, shape, cost, envCost, name1, name2}; the later id-1 table loses (first wins).
    let p1 = &sta.pieces[&1];
    assert_eq!((p1.shape_id, p1.cost, p1.env_cost), (0, 2, 1));
    assert_eq!(
        (p1.name1.as_deref(), p1.name2.as_deref()),
        (Some("Road"), Some("RoadAir"))
    );
    assert_eq!(p1.tp_name.as_deref(), Some("TP_Road"));
    assert_eq!(p1.combo_parts, Some([0x80, 0x81, 0x82, 0x83]));
    assert_eq!(
        p1.ground_model(Environment::Stadium).as_deref(),
        Some("Tracks/Sta/Road")
    );
    assert_eq!(
        p1.raised_models(Environment::Stadium),
        ["Tracks/Sta/RoadAir"]
    );
    // {id, shape, name1}: cost and envCost default to 1; no name2 beyond luaL_getn.
    let p2 = &sta.pieces[&2];
    assert_eq!((p2.shape_id, p2.cost, p2.env_cost), (1, 1, 1));
    assert_eq!(
        (p2.name1.as_deref(), p2.name2.as_deref()),
        (Some("Turn"), None)
    );
    // An empty name1 is none: the ground model uses name2.
    let p3 = &sta.pieces[&3];
    assert_eq!(p3.name1, None);
    assert_eq!(
        p3.ground_model(Environment::Stadium).as_deref(),
        Some("Tracks/Sta/StartAir")
    );
    assert_eq!(
        (p3.ground_offset, p3.raised_offset, p3.direction),
        ([1, 2, 3], [4, 5, 6], [7, 8, 9])
    );
    assert_eq!(p3.trigger, Trigger::default());
    assert_eq!(p3.marker_entries, 1);
    // Trigger chain: offset Z and Y set, scales default (32.0, 24.0).
    let p5 = &sta.pieces[&5];
    assert_eq!(
        p5.trigger,
        Trigger {
            offset_z: 2 << 12,
            offset_y: 1 << 12,
            scale_x: 32 << 12,
            scale_y: 24 << 12
        }
    );
    assert_eq!(p5.direction, [0, 0, -4095]);
    assert_eq!(sta.pieces[&0x80].list, PieceList::PillarList);
    assert_eq!(sta.pieces[&0x80].tp_name, None);
    assert_eq!(sta.unreached_tp, ["TP_Unused"]);
    assert_eq!(sta.shape_names[&1], ["TPV_2x1x1"]);

    // Editor folders: the missing sub-folder global is skipped; slots and icon cells as read.
    assert_eq!(sta.folders.len(), 2);
    assert_eq!(sta.folders[0].name, "TopFolder");
    assert_eq!(
        sta.folders[0].entries,
        [
            (
                0,
                FolderEntry::Folder {
                    folder: 1,
                    icon_cell: 0x34
                }
            ),
            (1, FolderEntry::Piece { id: 5 })
        ]
    );
    assert_eq!(sta.folders[1].parent, Some(0));
    assert_eq!(sta.folders[1].entries.len(), 4);

    // Shop: per-environment lists in walk order; lock bit = position; >> 12 floors negatives.
    assert_eq!(sta.shop.len(), 2);
    assert_eq!(
        (
            sta.shop[1].piece_id,
            sta.shop[1].price,
            sta.shop[1].lock_index
        ),
        (5, 75, 1)
    );
    assert_eq!(
        (
            sta.shop[0].offset_z,
            sta.shop[0].offset_x,
            sta.shop[0].model_scale
        ),
        (-2, 3, 100)
    );
    // P3: the key keeps the chunk's bytes; `name` is only its Latin-1 rendering.
    assert_eq!(sta.shop[1].key, b"STA_Caf\xE9");
    assert_eq!(sta.shop[1].name, "STA_Caf\u{e9}");
    assert_eq!(sta.shop[0].key, b"STA_TP_Road");
    assert_eq!(cat.env(Environment::Desert).shop.len(), 1);
    assert!(tmds_core::pieces::is_locked(sta, 5, &[false, true]));
    assert!(!tmds_core::pieces::is_locked(sta, 2, &[true, true]));

    // Roles and triggers: piece 5 is checkpoint and finish.
    assert_eq!(sta.roles_of(5), [Role::Finish, Role::Checkpoint]);
    let boxes = cat.trigger_boxes(Environment::Stadium, p5, 1);
    assert_eq!(boxes.len(), 2);
    let cp = boxes.iter().find(|b| b.role == Role::Checkpoint).unwrap();
    let fin = boxes.iter().find(|b| b.role == Role::Finish).unwrap();
    // Checkpoint: z += offset Z unrotated; finish: z += (row 2 × offset Z).z. Rotation 1: row 2 = (1, 0, 0).
    assert!((cp.translation[2] - 2.0).abs() < 1e-9 && (cp.translation[0] - 2.0).abs() < 1e-9);
    assert!(fin.translation[2].abs() < 1e-9 && (fin.translation[1] - 1.0).abs() < 1e-9);
    assert!((cp.rows[0][0].abs() - 0.0).abs() < 1e-9 && (cp.rows[0][2] + 32.0).abs() < 1e-9);
    // Model offset by (sx, sz) and rotation.
    assert_eq!(cat.model_offset(p2, 2), [-131071, 0, 0]);
    assert_eq!(cat.model_offset(p1, 2), [0, 0, 0]);
}

fn expect_schema(c: &Chunks, needle: &str) {
    match build(c) {
        Err(PiecesError::Schema { reason, .. }) if reason.contains(needle) => {}
        other => panic!("expected a schema error with {needle:?}, got {other:?}"),
    }
}

fn with_top(entries: Vec<L>) -> Chunks {
    let mut c = good();
    c.layouts[1] = chunk(&[("TopFolder", arr(entries)), ("TPV_1x1x1", n(0))]);
    c
}

#[test]
fn malformed_catalogs_are_typed_errors() {
    let entry = |p: L| arr(vec![n(0), p]);
    // Ids: a number, an empty or bad string, out of 0..255.
    expect_schema(
        &with_top(vec![entry(arr(vec![n(1), n(0), s("A")]))]),
        "expected a string",
    );
    expect_schema(
        &with_top(vec![entry(piece("0x", vec![n(0), s("A")]))]),
        "not hex",
    );
    expect_schema(
        &with_top(vec![entry(piece("-1", vec![n(0), s("A")]))]),
        "not hex",
    );
    expect_schema(
        &with_top(vec![entry(piece("0x100", vec![n(0), s("A")]))]),
        "outside 0..255",
    );
    // name1 missing, both names empty, a path in a name.
    expect_schema(
        &with_top(vec![entry(piece("1", vec![n(0), n(1), n(1)]))]),
        "name1",
    );
    expect_schema(
        &with_top(vec![entry(piece("1", vec![n(0), s("")]))]),
        "neither name1 nor name2",
    );
    expect_schema(
        &with_top(vec![entry(piece("1", vec![n(0), s("a/b")]))]),
        "not a plain name",
    );
    // Entry tables: a string key, a key past MAX_FIELDS, a non-table entry, a slot outside 0..9.
    let keyed = L::T(vec![
        (n(1), n(0)),
        (s("n"), n(3)),
        (n(2), piece("1", vec![n(0), s("A")])),
    ]);
    expect_schema(&with_top(vec![keyed]), "key");
    let far = L::T(vec![
        (n(1), n(0)),
        (n(40), n(0)),
        (n(2), piece("1", vec![n(0), s("A")])),
    ]);
    expect_schema(&with_top(vec![far]), "key");
    expect_schema(&with_top(vec![s("x")]), "expected a table");
    expect_schema(
        &with_top(vec![arr(vec![n(10), piece("1", vec![n(0), s("A")])])]),
        "slot 10",
    );
    // TPV_ size disagreeing with the code, or naming no shape.
    let mut c = good();
    c.layouts[0] = sta_layout(vec![("TPV_3x1x1", n(1))]);
    expect_schema(&c, "in overlay 2's code");
    c.layouts[0] = sta_layout(vec![("TPV_1x1x1b", n(7))]);
    expect_schema(&c, "names no shape");
    // PieceData naming a piece that is not in the catalog; a missing global.
    let mut c = good();
    c.piece_data[0] = sta_piece_data(vec![(
        "PieceDataFinish",
        arr(vec![marker("0x44", &[0; 9])]),
    )]);
    expect_schema(&c, "not in the catalog");
    c.piece_data[1] = chunk(&[("PieceDataCombo", arr(vec![]))]);
    c.piece_data[0] = sta_piece_data(vec![]);
    expect_schema(&c, "missing");
    // BlockShop: environment list 3; more than 64 rows in an environment.
    let mut c = good();
    c.shop = shop(vec![shop_row("1", 5, 3, "X")]);
    expect_schema(&c, "environment list 3");
    c.shop = shop((0..65).map(|_| shop_row("1", 5, 2, "X")).collect());
    assert!(matches!(
        build(&c),
        Err(PiecesError::Limit { limit: 64, .. })
    ));
    // A folder cycle hits the depth limit instead of recursing forever.
    let mut c = good();
    c.layouts[2] = chunk(&[
        ("TopFolder", arr(vec![arr(vec![n(0), s("A"), s("1")])])),
        ("A", arr(vec![arr(vec![n(0), s("B"), s("1")])])),
        ("B", arr(vec![arr(vec![n(0), s("A"), s("1")])])),
    ]);
    assert!(matches!(build(&c), Err(PiecesError::Limit { .. })));
    // An editor piece slot whose id the catalog dropped never happens with one reader; a global of the wrong type.
    let mut c = good();
    c.layouts[1] = chunk(&[("TopFolder", s("oops"))]);
    expect_schema(&c, "expected a table");
    // Not a chunk at all.
    let mut c = good();
    c.shop = b"not lua".to_vec();
    assert!(matches!(build(&c), Err(PiecesError::Lua { .. })));
}

#[test]
fn truncated_and_mutated_chunks_never_panic() {
    let mut rng = common::Rng::new(0xB10C);
    let mut errors = 0usize;
    for which in 0..7 {
        let len = slot(&mut good(), which).len();
        for cut in (0..len).step_by(7) {
            let mut c = good();
            truncate(&mut c, which, cut);
            errors += usize::from(build(&c).is_err());
        }
        for _ in 0..150 {
            let mut c = good();
            for _ in 0..1 + rng.below(3) {
                let at = rng.below(len);
                let v = rng.next_u64() as u8;
                mutate(&mut c, which, at, v);
            }
            let _ = build(&c);
        }
    }
    assert!(errors > 0);
}

fn slot(c: &mut Chunks, which: usize) -> &mut Vec<u8> {
    match which {
        0..=2 => &mut c.layouts[which],
        3..=5 => &mut c.piece_data[which - 3],
        _ => &mut c.shop,
    }
}

fn truncate(c: &mut Chunks, which: usize, len: usize) {
    slot(c, which).truncate(len);
}

fn mutate(c: &mut Chunks, which: usize, at: usize, v: u8) {
    if let Some(b) = slot(c, which).get_mut(at) {
        *b = v;
    }
}
