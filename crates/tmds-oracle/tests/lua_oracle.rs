//! The game's Lua on the host (`tmds_oracle::lua`): every ROM chunk loads and runs in it, the dump is
//! deterministic and holds the globals each chunk sets; synthetic chunks (our own bytes) show the game's patched
//! behaviour; the NitroSDK FX shims against known values and the ROM's sine table.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and, for the ROM tests,
//! `TMDS_ROM`.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{rom_bytes, u32_at};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_oracle::lua::{
    GameGlobals, GameValue, Gate, OPCODE_NAMES, fx_shims, game_canonical_dump, game_run, inspect,
};
use tmds_oracle::{OracleError, game_code_built};

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// Every `.dcsc` and `.luac` in the ROM's VFS: (path, bytes), in VFS order.
fn rom_chunks(rom: &[u8]) -> Vec<(String, Vec<u8>)> {
    let rom = Rom::open(rom).unwrap_or_else(|e| panic!("ROM: {e}"));
    let vfs = Vfs::from_rom(&rom).unwrap_or_else(|e| panic!("VFS: {e}"));
    let mut chunks = Vec::new();
    for node in vfs.files() {
        let path = vfs.index().path(node);
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".dcsc") || lower.ends_with(".luac") {
            let bytes = vfs
                .read(node)
                .unwrap_or_else(|e| panic!("reading {path}: {e}"))
                .into_owned();
            chunks.push((path, bytes));
        }
    }
    chunks
}

/// Table references (from globals and from entries) per table index.
fn reference_counts(g: &GameGlobals) -> Vec<usize> {
    let mut refs = vec![0usize; g.tables().len()];
    let mut count = |v: &GameValue| {
        if let GameValue::Table(i) = v {
            refs[*i] += 1;
        }
    };
    for (_, v) in g.globals() {
        count(v);
    }
    for entries in g.tables() {
        for (k, v) in entries {
            count(k);
            count(v);
        }
    }
    refs
}

#[derive(Default)]
struct Census {
    opcodes: BTreeMap<&'static str, (u64, u64)>,
    setglobal_names: BTreeSet<Vec<u8>>,
    tables: usize,
    shared_tables: usize,
    chunks_with_shared: usize,
    string_keyed_tables: usize,
    mixed_tables: usize,
    entry_values: BTreeMap<&'static str, usize>,
    track_chunks: usize,
    globals: usize,
    max_globals: usize,
    max_peak_memory: usize,
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_rom_chunk_runs_in_game_lua() {
    built();
    let rom = rom_bytes();
    let chunks = rom_chunks(&rom);
    let dcsc = chunks.iter().filter(|(p, _)| p.ends_with(".dcsc")).count();
    let luac = chunks.iter().filter(|(p, _)| p.ends_with(".luac")).count();
    assert_eq!(
        (dcsc, luac),
        (135, 28),
        "chunk counts (docs/formats/lua-chunk.md section 1)"
    );

    let mut census = Census::default();
    for (path, bytes) in &chunks {
        let Ok(Gate::Runs(summary)) = inspect(bytes) else {
            panic!("{path}: the gate did not read it: {:?}", inspect(bytes));
        };
        assert_eq!(summary.prototypes, 1, "{path}: prototypes");
        assert_eq!(summary.trailing_bytes, 0, "{path}: trailing bytes");
        for (op, &n) in summary.opcode_counts.iter().enumerate() {
            if n > 0 {
                let e = census.opcodes.entry(OPCODE_NAMES[op]).or_default();
                e.0 += u64::from(n);
                e.1 += 1;
            }
        }

        let g = game_run(bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
        let again = game_run(bytes).unwrap_or_else(|e| panic!("{path} (second run): {e}"));
        let dump = g.canonical_dump();
        assert!(!dump.is_empty(), "{path}: empty dump");
        assert_eq!(g, again, "{path}: two runs differ");
        assert_eq!(
            dump,
            game_canonical_dump(bytes).unwrap_or_else(|e| panic!("{path}: {e}")),
            "{path}: dump not deterministic"
        );

        // The globals the walk found are exactly the SETGLOBAL targets of the code, each once.
        let found: BTreeSet<Vec<u8>> = g.globals().iter().map(|(n, _)| n.clone()).collect();
        let set: BTreeSet<Vec<u8>> = summary.main_setglobal_names.iter().cloned().collect();
        assert_eq!(found.len(), g.globals().len(), "{path}: a global twice");
        assert_eq!(found, set, "{path}: globals found vs SETGLOBAL targets");
        census.setglobal_names.extend(set);
        census.globals += g.globals().len();
        census.max_globals = census.max_globals.max(g.globals().len());
        census.max_peak_memory = census.max_peak_memory.max(g.peak_memory());
        if g.global(b"Track").is_some() {
            census.track_chunks += 1;
            assert!(
                matches!(g.global(b"Track"), Some(GameValue::Table(_))),
                "{path}: Track is not a table"
            );
        }

        census.tables += g.tables().len();
        let shared = reference_counts(&g).iter().filter(|&&r| r > 1).count();
        assert!(
            reference_counts(&g).iter().all(|&r| r > 0),
            "{path}: unreferenced table"
        );
        census.shared_tables += shared;
        census.chunks_with_shared += usize::from(shared > 0);
        for entries in g.tables() {
            let strings = entries
                .iter()
                .filter(|(k, _)| matches!(k, GameValue::String(_)))
                .count();
            let numbers: Vec<i32> = entries
                .iter()
                .filter_map(|(k, _)| match k {
                    GameValue::Number(n) => Some(*n),
                    _ => None,
                })
                .collect();
            assert_eq!(
                strings + numbers.len(),
                entries.len(),
                "{path}: a key that is neither string nor number"
            );
            census.string_keyed_tables += usize::from(strings > 0);
            census.mixed_tables += usize::from(strings > 0 && !numbers.is_empty());
            // Spec section 4.3/6.4 (model): every list is dense, keys 1..n, and lua_next gives them in index order.
            let expected: Vec<i32> = (1..=numbers.len() as i32).map(|k| k << 12).collect();
            assert_eq!(numbers, expected, "{path}: numeric keys not 1..n in order");
            for (_, v) in entries {
                let kind = match v {
                    GameValue::Nil => "nil",
                    GameValue::Boolean(_) => "boolean",
                    GameValue::Number(_) => "number",
                    GameValue::String(_) => "string",
                    GameValue::Table(_) => "table",
                    GameValue::Other(_) => "other",
                };
                *census.entry_values.entry(kind).or_default() += 1;
            }
        }
    }
    println!(
        "opcodes {:?}\ndistinct global names {}, tables {}, shared {} in {} chunks, string-keyed {}, mixed {}, \
         entry values {:?}, Track chunks {}, globals {} (max {} per chunk), peak Lua memory {} bytes",
        census.opcodes,
        census.setglobal_names.len(),
        census.tables,
        census.shared_tables,
        census.chunks_with_shared,
        census.string_keyed_tables,
        census.mixed_tables,
        census.entry_values,
        census.track_chunks,
        census.globals,
        census.max_globals,
        census.max_peak_memory
    );

    // docs/formats/lua-chunk.md section 4.2 (ROM): the opcode histogram, (instructions, chunks).
    let expected: BTreeMap<&str, (u64, u64)> = [
        ("LOADK", (54_622, 162)),
        ("SETLIST", (11_876, 163)),
        ("NEWTABLE", (11_763, 163)),
        ("SETGLOBAL", (3_211, 163)),
        ("GETGLOBAL", (2_839, 19)),
        ("SETTABLE", (756, 7)),
        ("RETURN", (163, 163)),
        ("LOADBOOL", (56, 3)),
    ]
    .into_iter()
    .collect();
    assert_eq!(census.opcodes, expected, "opcode histogram");
    assert_eq!(census.setglobal_names.len(), 674, "distinct global names");
    assert_eq!(
        census.globals, 3_211,
        "globals over all chunks (one per SETGLOBAL)"
    );
    assert_eq!(census.max_globals, 314, "most globals in one chunk");
    assert_eq!(census.track_chunks, 123, "chunks with a Track table");
    // Section 4.3 (model), now from the game's own Lua.
    assert_eq!(census.tables, 11_763, "tables reachable from the globals");
    assert_eq!(
        census.shared_tables, 503,
        "tables referenced more than once"
    );
    assert_eq!(census.chunks_with_shared, 18, "chunks with shared tables");
    assert_eq!(census.string_keyed_tables, 70, "tables with string keys");
    assert_eq!(
        census.mixed_tables, 0,
        "tables mixing string and numeric keys"
    );
    assert_eq!(census.entry_values.get("nil"), None, "nil values stored");
}

/// A main function in the ROM's shape (our own bytes): `constants` already encoded, `code` as instructions.
fn chunk(constants: &[Vec<u8>], code: &[u32], maxstack: u8) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"\x1bLua\x50\x01\x04\x04\x04\x06\x08\x09\x09\x04");
    b.extend_from_slice(&31_415_926i32.to_le_bytes());
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(b"=(none)\0");
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&[0, 0, 0, maxstack]);
    for _ in 0..3 {
        b.extend_from_slice(&0u32.to_le_bytes());
    }
    b.extend_from_slice(&(constants.len() as u32).to_le_bytes());
    for k in constants {
        b.extend_from_slice(k);
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&(code.len() as u32).to_le_bytes());
    for i in code {
        b.extend_from_slice(&i.to_le_bytes());
    }
    b
}

fn kstr(s: &str) -> Vec<u8> {
    let mut b = vec![4];
    b.extend_from_slice(&(s.len() as u32 + 1).to_le_bytes());
    b.extend_from_slice(s.as_bytes());
    b.push(0);
    b
}

fn knum(raw: i32) -> Vec<u8> {
    let mut b = vec![3];
    b.extend_from_slice(&raw.to_le_bytes());
    b
}

fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
    op | (c << 6) | (b << 15) | (a << 24)
}

fn abx(op: u32, a: u32, bx: u32) -> u32 {
    op | (bx << 6) | (a << 24)
}

const LOADK: u32 = 1;
const LOADBOOL: u32 = 2;
const GETGLOBAL: u32 = 5;
const SETGLOBAL: u32 = 7;
const SETTABLE: u32 = 9;
const NEWTABLE: u32 = 10;
const DIV: u32 = 15;
const UNM: u32 = 17;
const CALL: u32 = 25;
const SETLIST: u32 = 31;
const RETURN: u32 = 27 | (1 << 15);
/// RK operand for constant `k`.
const fn rk(k: u32) -> u32 {
    250 + k
}

fn dump(c: &[u8]) -> String {
    game_canonical_dump(c).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn game_lua_on_synthetic_chunks() {
    built();
    // Text: the game has no parser.
    match game_run(b"x = 1") {
        Err(OracleError::LuaLoad { message, .. }) => {
            assert!(message.contains("parser not loaded"), "{message}");
        }
        other => panic!("text chunk: {other:?}"),
    }
    // Header: version 0x51.
    let mut c = chunk(&[], &[RETURN], 2);
    c[4] = 0x51;
    match game_run(&c) {
        Err(OracleError::LuaLoad { message, .. }) => {
            assert!(message.contains("too new"), "{message}")
        }
        other => panic!("version 0x51: {other:?}"),
    }
    // Minimal.
    assert_eq!(
        dump(&chunk(
            &[kstr("x"), knum(0x1000)],
            &[abx(LOADK, 0, 1), abx(SETGLOBAL, 0, 0), RETURN],
            2
        )),
        "x=n:4096\n"
    );
    // No globals set.
    assert_eq!(dump(&chunk(&[], &[RETURN], 2)), "");
    // UNM is patched: -(x - 1) (lvm.c, TM change), so -1.0 is raw -0xfff.
    assert_eq!(
        dump(&chunk(
            &[kstr("y"), knum(0x1000)],
            &[
                abx(LOADK, 0, 1),
                abc(UNM, 1, 0, 0),
                abx(SETGLOBAL, 1, 0),
                RETURN
            ],
            2
        )),
        "y=n:-4095\n"
    );
    // DIV goes through FX_Div: 1.0 / 3.0 = 0x555.
    assert_eq!(
        dump(&chunk(
            &[kstr("d"), knum(0x1000), knum(0x3000)],
            &[abc(DIV, 0, rk(1), rk(2)), abx(SETGLOBAL, 0, 0), RETURN],
            2
        )),
        "d=n:1365\n"
    );
    // LOADBOOL stores B itself; B = 2 still reads as true.
    assert_eq!(
        dump(&chunk(
            &[kstr("a"), kstr("b")],
            &[
                abc(LOADBOOL, 0, 0, 0),
                abx(SETGLOBAL, 0, 0),
                abc(LOADBOOL, 0, 2, 0),
                abx(SETGLOBAL, 0, 1),
                RETURN
            ],
            2
        )),
        "a=false\nb=true\n"
    );
    // SETLIST: keys stored as (k << 12).
    assert_eq!(
        dump(&chunk(
            &[kstr("l"), kstr("p"), kstr("q"), kstr("r")],
            &[
                abc(NEWTABLE, 0, 3, 0),
                abx(LOADK, 1, 1),
                abx(LOADK, 2, 2),
                abx(LOADK, 3, 3),
                abx(SETLIST, 0, 2),
                abx(SETGLOBAL, 0, 0),
                RETURN,
            ],
            4
        )),
        "l=t1{n:4096=s:\"p\",n:8192=s:\"q\",n:12288=s:\"r\"}\n"
    );
    // String keys: four keys into four nodes, in the game's node order (a permutation of the inserts), shared
    // table through GETGLOBAL.
    let keyed = chunk(
        &[
            kstr("t"),
            kstr("a"),
            kstr("b"),
            kstr("c"),
            kstr("d"),
            kstr("u"),
        ],
        &[
            abc(NEWTABLE, 0, 0, 2),
            abc(SETTABLE, 0, rk(1), rk(1)),
            abc(SETTABLE, 0, rk(2), rk(2)),
            abc(SETTABLE, 0, rk(3), rk(3)),
            abc(SETTABLE, 0, rk(4), rk(4)),
            abx(SETGLOBAL, 0, 0),
            abc(NEWTABLE, 1, 0, 0),
            abx(GETGLOBAL, 2, 0),
            abc(SETTABLE, 1, rk(0), 2),
            abx(SETGLOBAL, 1, 5),
            RETURN,
        ],
        3,
    );
    let g = game_run(&keyed).unwrap_or_else(|e| panic!("{e}"));
    let t = g.global(b"t").cloned();
    let Some(GameValue::Table(ti)) = t else {
        panic!("t: {t:?}")
    };
    let mut keys: Vec<Vec<u8>> = g.tables()[ti]
        .iter()
        .map(|(k, _)| match k {
            GameValue::String(s) => s.clone(),
            other => panic!("key {other:?}"),
        })
        .collect();
    println!("node order of a, b, c, d in a 4-node table: {keys:?}");
    keys.sort();
    assert_eq!(
        keys,
        [b"a".to_vec(), b"b".to_vec(), b"c".to_vec(), b"d".to_vec()]
    );
    let d = g.canonical_dump();
    assert!(
        d.starts_with("t=t1{") && d.ends_with("u=t2{s:\"t\"=t1}\n"),
        "{d}"
    );
    // A run-time error: indexing nil.
    let bad = chunk(
        &[kstr("nope")],
        &[abx(GETGLOBAL, 0, 0), abc(SETTABLE, 0, rk(0), rk(0)), RETURN],
        2,
    );
    assert!(
        matches!(game_run(&bad), Err(OracleError::LuaRun { status: 1, .. })),
        "{:?}",
        game_run(&bad)
    );
    // Out of memory: a 2^24-slot array (256 MiB) is over the oracle's 64 MiB budget, LUA_ERRMEM (4).
    let big = chunk(&[], &[abc(NEWTABLE, 0, 0xc1, 0), RETURN], 2);
    assert!(
        matches!(game_run(&big), Err(OracleError::LuaRun { status: 4, .. })),
        "{:?}",
        game_run(&big)
    );
    // The gate: a call is never run.
    let call = chunk(&[], &[abc(CALL, 0, 1, 1), RETURN], 2);
    assert!(matches!(game_run(&call), Err(OracleError::LuaRejected(_))));
    // The game's checkcode: last instruction must be RETURN.
    let no_return = chunk(&[], &[abc(LOADBOOL, 0, 0, 0)], 2);
    assert!(
        matches!(game_run(&no_return), Err(OracleError::LuaLoad { .. })),
        "{:?}",
        game_run(&no_return)
    );
}

/// A Rust reference for the divider shims, from the SDK's description (fx_cp.c) and GBATEK, with i128.
fn reference_fx_div(numer: i32, denom: i32) -> i32 {
    let n = i128::from(numer) << 32;
    let q: i128 = if denom == 0 {
        if n >= 0 { -1 } else { 1 }
    } else {
        // Wraps only for i64::MIN / -1, which i128 holds; the hardware keeps the low 64 bits.
        i128::from(i64::try_from(n / i128::from(denom)).unwrap_or(i64::MIN))
    };
    (((q as u64).wrapping_add(0x80000)) >> 20) as u32 as i32
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn fx_shims_known_values() {
    built();
    let div = |a, b| fx_shims::fx_div(a, b).unwrap();
    assert_eq!(div(0x1000, 0x3000), 0x555);
    assert_eq!(div(0x3000, 0x1000), 0x3000);
    assert_eq!(div(-0x1000, 0x3000), -0x555);
    assert_eq!(div(0x1000, 0), 0);
    assert_eq!(div(-0x1000, 0), 0);
    assert_eq!(div(i32::MIN, -1), 0);
    assert_eq!(fx_shims::fx_inv(0x2000).unwrap(), 0x800);
    assert_eq!(fx_shims::fx_sqrt(0x4000).unwrap(), 0x2000);
    assert_eq!(fx_shims::fx_sqrt(0x2000).unwrap(), 0x16a1); // sqrt(2) = 1.41421 -> 5792.6 -> 0x16a1
    assert_eq!(fx_shims::fx_sqrt(0).unwrap(), 0);
    assert_eq!(fx_shims::fx_sqrt(-5).unwrap(), 0);
    // floor(sqrt(0x7fffffff << 32)) = 3037000499; (that + 0x200) >> 10 = 2965821.
    assert_eq!(fx_shims::fx_sqrt(i32::MAX).unwrap(), 2_965_821);
    assert_eq!(fx_shims::fx_mod_s32(7, -3).unwrap(), 1);
    assert_eq!(fx_shims::fx_mod_s32(-7, 3).unwrap(), -1);
    assert_eq!(fx_shims::fx_mod_s32(5, 0).unwrap(), 5);
    assert_eq!(fx_shims::fx_mod_s32(i32::MIN, -1).unwrap(), 0);
    // Against the reference on edges and a deterministic spread.
    let mut edges = vec![
        0,
        1,
        -1,
        2,
        -2,
        0x7ff,
        0x800,
        0x801,
        0x1000,
        -0x1000,
        0x3000,
        i32::MAX,
        i32::MIN,
    ];
    let mut x: u32 = 0x1234_5678;
    for _ in 0..2000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        edges.push((x as i32) >> (x % 24));
    }
    for &a in &edges {
        for &b in edges.iter().step_by(37) {
            assert_eq!(div(a, b), reference_fx_div(a, b), "FX_Div({a}, {b})");
        }
        assert_eq!(
            fx_shims::fx_inv(a).unwrap(),
            reference_fx_div(0x1000, a),
            "FX_Inv({a})"
        );
        if a > 0 {
            let root = ((u64::from(a as u32) << 32) as f64).sqrt() as u64;
            // Correct the float estimate to the exact floor.
            let mut r = root;
            while r * r > (u64::from(a as u32) << 32) {
                r -= 1;
            }
            while (r + 1) * (r + 1) <= (u64::from(a as u32) << 32) {
                r += 1;
            }
            assert_eq!(
                fx_shims::fx_sqrt(a).unwrap(),
                ((r + 0x200) >> 10) as i32,
                "FX_Sqrt({a})"
            );
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn fx_sin_cos_table_matches_rom() {
    built();
    let rom = rom_bytes();
    // ARM9 binary: ROM offset at header 0x20, RAM address at 0x28 (uncompressed in this ROM, docs/oracle.md).
    let offset = u32_at(&rom, 0x20) as usize;
    let ram = u32_at(&rom, 0x28) as usize;
    let at = offset + 0x020d_438c - ram;
    let rom_table: Vec<i16> = rom[at..at + 4096 * 2 * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect();
    let shim = fx_shims::fx_sin_cos_table().unwrap();
    let diffs: Vec<usize> = (0..rom_table.len())
        .filter(|&i| rom_table[i] != shim[i])
        .collect();
    assert!(
        diffs.is_empty(),
        "{} of 8192 entries differ, first at {:?}: ROM {:?}, shim {:?}",
        diffs.len(),
        diffs.first(),
        diffs.first().map(|&i| rom_table[i]),
        diffs.first().map(|&i| shim[i])
    );
}
