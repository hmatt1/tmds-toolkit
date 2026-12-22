//! L2 for M1: tmds-core's Lua evaluator against the game's own Lua (host-built from the decompilation), on every
//! chunk in the ROM. Both print the canonical dump (`docs/formats/lua-chunk.md` §9): the globals the chunk sets,
//! every value, table sharing, and
//! the entries of each table in the order the game's `lua_next` returns them. The strings must be identical.
//!
//! Known limit of the oracle side: it finds "globals the chunk set" by comparing the globals before and after the
//! run, so it can't see a global set to nil or a library global set to its existing value. No ROM chunk does either
//! (the core's robustness tests cover nil assignments); the comparison below would fail if one did, because the
//! core lists SETGLOBAL targets.
//!
//! The ROM's chunks never rehash or put a number key in a hash part (spec §4.3), so a second test compares the two
//! on synthetic chunks (our own bytes) built to exercise those table paths, each checked first to really take
//! its path in the core.
//!
//! Ignored by default; fails (never passes) without `TMDS_ROM` (ROM test) and a build with `TMDS_DECOMP_DIR`.

mod common;

use common::rom_bytes;
use tmds_core::lua::{Chunk, Evaluated, Value};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_oracle::game_code_built;
use tmds_oracle::lua::{Gate, game_canonical_dump, inspect};

/// Lines of a dump that differ, for a readable failure.
fn first_difference(core: &str, game: &str) -> String {
    for (i, (c, g)) in core.lines().zip(game.lines()).enumerate() {
        if c != g {
            let cut = |s: &str| s.chars().take(300).collect::<String>();
            return format!("line {}:\n  core: {}\n  game: {}", i + 1, cut(c), cut(g));
        }
    }
    format!(
        "line counts differ: core {} lines, game {} lines",
        core.lines().count(),
        game.lines().count()
    )
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn core_evaluator_matches_the_games_lua_on_every_rom_chunk() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
    let rom_data = rom_bytes();
    let rom = Rom::open(&rom_data).unwrap_or_else(|e| panic!("ROM: {e}"));
    let vfs = Vfs::from_rom(&rom).unwrap_or_else(|e| panic!("VFS: {e}"));

    let mut chunks = 0usize;
    let mut dcsc = 0usize;
    let mut with_track = 0usize;
    let mut bytes_compared = 0usize;
    let mut tables_seen = 0usize;
    let mut max_work = 0usize;
    for node in vfs.files() {
        let path = vfs.index().path(node);
        let lower = path.to_ascii_lowercase();
        let is_dcsc = lower.ends_with(".dcsc");
        if !(is_dcsc || lower.ends_with(".luac")) {
            continue;
        }
        let bytes = vfs
            .read(node)
            .unwrap_or_else(|e| panic!("reading {path}: {e}"));

        let core = tmds_core::lua::canonical_dump(&bytes)
            .unwrap_or_else(|e| panic!("{path}: tmds-core: {e}"));
        let work = Chunk::parse(&bytes)
            .and_then(|c| tmds_core::lua::evaluate(&c))
            .unwrap_or_else(|e| panic!("{path}: tmds-core: {e}"))
            .stats()
            .work;
        max_work = max_work.max(work);
        let game = game_canonical_dump(&bytes).unwrap_or_else(|e| panic!("{path}: game: {e}"));
        assert!(!game.is_empty(), "{path}: the game's dump is empty");
        if core != game {
            panic!(
                "{path}: core and game dumps differ, {}",
                first_difference(&core, &game)
            );
        }
        if is_dcsc {
            dcsc += 1;
        }
        // Not every scene chunk is a track (puzzle scenes also have `*-layout.dcsc`); the census count is checked
        // below.
        if game.lines().any(|l| l.starts_with("Track=")) {
            with_track += 1;
        }
        chunks += 1;
        bytes_compared += game.len();
        // Table first-reaches ("t<id>{") in the dump: a coarse count showing tables were compared, not just names.
        tables_seen += game.matches("{").count();
    }
    assert_eq!(chunks, 163, "chunks in the ROM (135 .dcsc + 28 .luac)");
    assert_eq!(dcsc, 135, ".dcsc chunks");
    assert_eq!(with_track, 123, "chunks defining Track (spec census)");
    assert!(tables_seen >= 11_000, "tables compared: {tables_seen}");
    assert!(
        max_work <= tmds_core::lua::MAX_WORK / 100,
        "max work {max_work}"
    );
    eprintln!(
        "lua core vs game: {chunks} chunks, {bytes_compared} dump bytes identical, {tables_seen} table bodies, \
         max core work {max_work} of {} units",
        tmds_core::lua::MAX_WORK
    );
}

/// A constant of a synthetic chunk.
#[derive(Clone, PartialEq)]
enum Konst {
    Num(i32),
    Str(Vec<u8>),
    Nil,
}

/// A main function in the ROM's shape (named source, no upvalues, not vararg), written by hand.
struct Synth {
    consts: Vec<Konst>,
    code: Vec<u32>,
}

const SETGLOBAL: u32 = 7;
const SETTABLE: u32 = 9;
const NEWTABLE: u32 = 10;
const LOADBOOL: u32 = 2;
const RETURN: u32 = 27;

fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
    op | (c << 6) | (b << 15) | (a << 24)
}

impl Synth {
    fn new() -> Synth {
        Synth {
            consts: Vec::new(),
            code: Vec::new(),
        }
    }

    fn k(&mut self, c: Konst) -> u32 {
        let i = match self.consts.iter().position(|x| *x == c) {
            Some(i) => i,
            None => {
                self.consts.push(c);
                self.consts.len() - 1
            }
        };
        u32::try_from(i).expect("constant index")
    }

    /// An RK operand for a constant.
    fn rk(&mut self, c: Konst) -> u32 {
        let i = self.k(c);
        assert!(i < 262, "RK constant {i}");
        250 + i
    }

    fn s(&mut self, s: &str) -> u32 {
        self.rk(Konst::Str(s.as_bytes().to_vec()))
    }

    fn n(&mut self, raw: i32) -> u32 {
        self.rk(Konst::Num(raw))
    }

    fn nil(&mut self) -> u32 {
        self.rk(Konst::Nil)
    }

    fn newtable(&mut self, a: u32, b: u32, c: u32) {
        self.code.push(abc(NEWTABLE, a, b, c));
    }

    fn set(&mut self, a: u32, key: u32, value: u32) {
        self.code.push(abc(SETTABLE, a, key, value));
    }

    fn global(&mut self, a: u32, name: &str) {
        let k = self.k(Konst::Str(name.as_bytes().to_vec()));
        self.code.push(SETGLOBAL | (k << 6) | (a << 24));
    }

    fn bytes(&self) -> Vec<u8> {
        let put = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let put_str = |b: &mut Vec<u8>, s: &[u8]| {
            put(b, s.len() as u32 + 1);
            b.extend_from_slice(s);
            b.push(0);
        };
        let mut b = tmds_core::lua::HEADER.to_vec();
        put_str(&mut b, b"=(synthetic)");
        put(&mut b, 0);
        b.extend_from_slice(&[0, 0, 0, 4]);
        for _ in 0..3 {
            put(&mut b, 0);
        }
        put(&mut b, self.consts.len() as u32);
        for c in &self.consts {
            match c {
                Konst::Num(n) => {
                    b.push(3);
                    put(&mut b, *n as u32);
                }
                Konst::Str(s) => {
                    b.push(4);
                    put_str(&mut b, s);
                }
                Konst::Nil => b.push(0),
            }
        }
        put(&mut b, 0);
        put(&mut b, self.code.len() as u32 + 1);
        for &i in &self.code {
            put(&mut b, i);
        }
        put(&mut b, abc(RETURN, 0, 1, 0));
        b
    }
}

/// The table in global `name`.
fn table<'a>(ev: &'a Evaluated, name: &str) -> &'a tmds_core::lua::Table {
    match ev.global(name.as_bytes()) {
        Some(Value::Table(id)) => ev.table(id).expect("table"),
        other => panic!("{name} is {other:?}"),
    }
}

/// Node keys of a table that are strings, as bytes, with whether the node's value is nil.
fn string_nodes(ev: &Evaluated, t: &tmds_core::lua::Table) -> Vec<(Vec<u8>, bool)> {
    (0..t.node_count())
        .filter_map(|i| match t.node(i) {
            Some((Value::String(s), v, _)) => Some((ev.str(s).to_vec(), v.is_nil())),
            _ => None,
        })
        .collect()
}

type Check = fn(&Evaluated);

/// The synthetic chunks: (name, bytes, the core-side check that the path was taken).
fn synthetic_chunks() -> Vec<(&'static str, Vec<u8>, Check)> {
    let one = 0x1000;
    let mut out: Vec<(&'static str, Vec<u8>, Check)> = Vec::new();

    // Rehash growth 1 -> 2 -> 4 -> 8 -> 16 -> 32 nodes, then dead keys and set/clear pairs until the table is
    // full of keys and shrinks (a new key whose main position holds a dead node reuses it, so it takes a while).
    let mut s = Synth::new();
    s.newtable(0, 0, 0);
    let v = s.n(one);
    let nil = s.nil();
    for i in 0..20 {
        let k = s.s(&format!("k{i}"));
        s.set(0, k, v);
    }
    // k15..k19 stay live, so the post-shrink layout shows in the dump's order of five keys.
    for i in 0..15 {
        let k = s.s(&format!("k{i}"));
        s.set(0, k, nil);
    }
    for i in 0..80 {
        let k = s.s(&format!("n{i}"));
        s.set(0, k, v);
        s.set(0, k, nil);
    }
    s.global(0, "Grow");
    out.push(("rehash grow and shrink", s.bytes(), |ev| {
        assert!(ev.stats().table.rehashes >= 6, "{:?}", ev.stats());
        let t = table(ev, "Grow");
        assert!(t.node_count() < 32, "nodes {} (peak 32)", t.node_count());
        assert_eq!(t.entries().count(), 5);
    }));

    // keys {2} -> array 2. String keys added afterwards live in the hash part, so where 2 ended up (array part,
    // listed first by lua_next, or a node among them) shows in the dump's order.
    let mut s = Synth::new();
    s.newtable(0, 0, 0);
    let (k, v) = (s.n(2 * one), s.n(7));
    s.set(0, k, v);
    for name in ["s", "t", "u"] {
        let ks = s.s(name);
        s.set(0, ks, v);
    }
    s.global(0, "Two");
    out.push(("{2} -> array 2", s.bytes(), |ev| {
        let t = table(ev, "Two");
        assert_eq!(t.array_size(), 2, "2 is in the array part");
        assert_eq!(t.entries().count(), 4);
        assert_eq!(
            t.entries().next().map(|(k, _)| k),
            Some(Value::Number(0x2000)),
            "array part first"
        );
    }));

    // keys {1, 5} -> array 1, 5 in the hash, with string keys beside it in the hash part.
    let mut s = Synth::new();
    s.newtable(0, 0, 0);
    for key in [1, 5] {
        let (k, v) = (s.n(key * one), s.n(key));
        s.set(0, k, v);
    }
    let v = s.n(one);
    for name in ["a", "b", "c"] {
        let ks = s.s(name);
        s.set(0, ks, v);
    }
    s.global(0, "OneFive");
    out.push(("{1,5} -> array 1", s.bytes(), |ev| {
        let t = table(ev, "OneFive");
        assert_eq!(t.array_size(), 1, "only 1 is in the array part");
        assert_eq!(t.entries().count(), 5);
        assert_eq!(
            t.entries().next().map(|(k, _)| k),
            Some(Value::Number(0x1000)),
            "array part first"
        );
    }));

    // Nil writes: to an absent string key (takes a node), to a present one (in place), to an in-range array
    // slot (in place) and to an absent number key (takes a node, rehashes the array away).
    let mut s = Synth::new();
    s.newtable(0, 0, 2);
    let (x, y, z, nil, v1, v2) = (s.s("x"), s.s("y"), s.s("z"), s.nil(), s.n(one), s.n(2));
    s.set(0, x, nil);
    s.set(0, y, v1);
    s.set(0, y, nil);
    s.set(0, z, v2);
    s.global(0, "NilWrites");
    // The same writes plus a fourth key: the dead x and y hold nodes, so w finds no free node and rehashes; the
    // rehash re-inserts the live keys walking the old nodes, so the dump's z/w order depends on where the nil
    // writes put x and y.
    s.newtable(2, 0, 2);
    s.set(2, x, nil);
    s.set(2, y, v1);
    s.set(2, y, nil);
    s.set(2, z, v2);
    let w = s.s("w");
    s.set(2, w, v1);
    s.global(2, "NilWritesThenW");
    s.newtable(1, 2, 0);
    let (i1, i2, i3) = (s.n(one), s.n(2 * one), s.n(3 * one));
    s.set(1, i1, nil);
    s.set(1, i3, nil);
    s.set(1, i2, v2);
    // Hash-part string keys after the array change: whether 2 stayed in the array part shows in the order.
    for name in ["p", "q"] {
        let ks = s.s(name);
        s.set(1, ks, v1);
    }
    s.global(1, "NilArray");
    out.push(("nil writes to absent and present keys", s.bytes(), |ev| {
        let t = table(ev, "NilWrites");
        let nodes = string_nodes(ev, t);
        assert!(nodes.contains(&(b"x".to_vec(), true)), "{nodes:?}");
        assert!(nodes.contains(&(b"y".to_vec(), true)), "{nodes:?}");
        assert_eq!(t.entries().count(), 1);
        // With w: the rehash dropped the dead keys, z and w remain.
        let tw = table(ev, "NilWritesThenW");
        let nodes_w = string_nodes(ev, tw);
        assert!(nodes_w.iter().all(|(_, dead)| !dead), "{nodes_w:?}");
        assert_eq!(tw.entries().count(), 2);
        assert_eq!(table(ev, "NilArray").entries().count(), 3);
        assert!(ev.stats().table.rehashes >= 1);
    }));

    // Dead-node reuse (a = nil, then a = 2 in place) and eviction of a dead key (d) by the next rehash.
    let mut s = Synth::new();
    s.newtable(0, 0, 2);
    let (v, nil, v2) = (s.n(one), s.nil(), s.n(2));
    let a = s.s("a");
    s.set(0, a, v);
    s.set(0, a, nil);
    s.set(0, a, v2);
    for name in ["b", "c", "d"] {
        let k = s.s(name);
        s.set(0, k, v);
    }
    let d = s.s("d");
    s.set(0, d, nil);
    for name in ["e", "f", "g", "h"] {
        let k = s.s(name);
        s.set(0, k, v);
    }
    s.global(0, "Dead");
    out.push(("dead-node reuse and eviction", s.bytes(), |ev| {
        // 4 nodes fill at d (rehash to 8), 8 nodes fill at h (rehash, d dropped: 7 live keys in 8 nodes).
        let st = ev.stats().table;
        assert_eq!(st.rehashes, 2, "{st:?}");
        let nodes = string_nodes(ev, table(ev, "Dead"));
        assert!(!nodes.iter().any(|(k, _)| k == b"d"), "{nodes:?}");
        assert_eq!(nodes.len(), 7);
        assert_eq!(nodes.iter().filter(|(k, _)| k == b"a").count(), 1);
    }));

    // Number keys in the hash part: sparse, 0, negative, fractional; and the `k << 24` lookup quirk.
    let mut s = Synth::new();
    s.newtable(0, 0, 0);
    for (key, val) in [
        (100 * one, "sparse"),
        (0, "zero"),
        (-one, "neg"),
        (0x1800, "frac"),
    ] {
        let (k, v) = (s.n(key), s.s(val));
        s.set(0, k, v);
    }
    s.global(0, "Nums");
    s.newtable(1, 0, 1);
    let (big, one_k, sb, so) = (s.n(1 << 24), s.n(one), s.s("big"), s.s("one"));
    s.set(1, big, sb);
    s.set(1, one_k, so);
    s.global(1, "Quirk");
    out.push(("number keys in the hash part", s.bytes(), |ev| {
        let t = table(ev, "Nums");
        assert_eq!(t.array_size(), 0);
        assert_eq!(t.entries().count(), 4);
        assert!(t.entries().all(|(k, _)| matches!(k, Value::Number(_))));
        let q: Vec<(Value, Value)> = table(ev, "Quirk").entries().collect();
        assert_eq!(q.len(), 1, "t[1] overwrote the 1 << 24 node");
        assert_eq!(q[0].0, Value::Number(1 << 24));
        assert!(matches!(q[0].1, Value::String(s) if ev.str(s) == b"one"));
    }));

    // Boolean keys.
    let mut s = Synth::new();
    s.newtable(0, 0, 0);
    let (v1, v2) = (s.n(1), s.n(2));
    s.code.push(abc(LOADBOOL, 1, 1, 0));
    s.set(0, 1, v1);
    s.code.push(abc(LOADBOOL, 1, 0, 0));
    s.set(0, 1, v2);
    s.global(0, "Bools");
    out.push(("boolean keys", s.bytes(), |ev| {
        let keys: Vec<Value> = table(ev, "Bools").entries().map(|(k, _)| k).collect();
        assert!(keys.contains(&Value::Boolean(true)) && keys.contains(&Value::Boolean(false)));
    }));

    // Brent's variation: six keys with main position 3 in 16 nodes chain through nodes 15, 14, ...; then a key
    // whose main position is 15 moves the colliding key out of node 15.
    let mp = |s: &str| (tmds_core::lua::string_hash(s.as_bytes()) & 15) as usize;
    let colliders: Vec<String> = (0..)
        .map(|i| format!("c{i}"))
        .filter(|s| mp(s) == 3)
        .take(6)
        .collect();
    let mover = (0..)
        .map(|i| format!("m{i}"))
        .find(|s| mp(s) == 15)
        .expect("a key for node 15");
    let mut s = Synth::new();
    s.newtable(0, 0, 4);
    let v = s.n(one);
    for c in colliders.iter().chain(std::iter::once(&mover)) {
        let k = s.s(c);
        s.set(0, k, v);
    }
    s.global(0, "Brent");
    out.push(("Brent's collision chains", s.bytes(), |ev| {
        let st = ev.stats().table;
        assert!(st.collisions >= 6 && st.rehashes == 0, "{st:?}");
        let t = table(ev, "Brent");
        let Some((Value::String(k), _, _)) = t.node(15) else {
            panic!("node 15")
        };
        assert!(ev.str(k).starts_with(b"m"), "node 15 holds the mover");
    }));

    // Shared tables and a cycle (a table holding itself, via SETTABLE).
    let mut s = Synth::new();
    s.newtable(0, 0, 1);
    let me = s.s("self");
    s.set(0, me, 0);
    s.newtable(1, 0, 2);
    let (a, b) = (s.s("a"), s.s("b"));
    s.set(1, a, 0);
    s.set(1, b, 0);
    s.global(0, "Cycle");
    s.global(1, "Shared");
    out.push(("shared tables and a cycle", s.bytes(), |ev| {
        let Some(Value::Table(c)) = ev.global(b"Cycle") else {
            panic!("Cycle")
        };
        assert!(ev.entries(c).any(|(_, v)| v == Value::Table(c)));
        let shared: Vec<(Value, Value)> = table(ev, "Shared").entries().collect();
        assert!(shared.iter().all(|(_, v)| *v == Value::Table(c)) && shared.len() == 2);
    }));

    out
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn core_evaluator_matches_the_games_lua_on_synthetic_table_paths() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
    let chunks = synthetic_chunks();
    let mut bytes_compared = 0usize;
    for (name, bytes, check) in &chunks {
        assert!(
            matches!(inspect(bytes), Ok(Gate::Runs(_))),
            "{name}: the oracle's gate: {:?}",
            inspect(bytes)
        );
        let chunk = Chunk::parse(bytes).unwrap_or_else(|e| panic!("{name}: parse: {e}"));
        let ev = tmds_core::lua::evaluate(&chunk).unwrap_or_else(|e| panic!("{name}: core: {e}"));
        check(&ev);
        let core = tmds_core::lua::canonical_dump(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let game = game_canonical_dump(bytes).unwrap_or_else(|e| panic!("{name}: game: {e}"));
        if core != game {
            panic!(
                "{name}: core and game dumps differ, {}",
                first_difference(&core, &game)
            );
        }
        bytes_compared += game.len();
    }
    assert_eq!(chunks.len(), 9);
    eprintln!(
        "lua core vs game: {} synthetic chunks (rehash, array sizing, nil writes, dead nodes, number/boolean \
         keys, Brent chains, sharing and a cycle), {bytes_compared} dump bytes identical",
        chunks.len()
    );
}
