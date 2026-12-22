//! Lua corpus tests against the user's own ROM: every `.dcsc`/`.luac` chunk round-trips byte-exactly, evaluates,
//! and matches the census of `docs/formats/lua-chunk.md` §4. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test lua_corpus -- --include-ignored`. When included and `TMDS_ROM`
//! is missing they fail, never pass. Per-chunk statistics are written to
//! `$CARGO_TARGET_TMPDIR/lua_census.txt`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::lua::{
    self, Chunk, Constant, Evaluated, HEADER, Instruction, OpCode, TableId, Value,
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

/// Every chunk in the VFS: (index path, bytes), in entry order.
fn chunks() -> &'static [(String, Vec<u8>)] {
    static CHUNKS: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    CHUNKS.get_or_init(|| {
        let rom = Rom::open(rom_bytes()).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        vfs.files()
            .filter_map(|node| {
                let path = vfs.index().path(node);
                (path.ends_with(".dcsc") || path.ends_with(".luac")).then(|| {
                    let bytes = vfs.read(node).expect("read chunk").into_owned();
                    (path, bytes)
                })
            })
            .collect()
    })
}

fn parsed() -> &'static [(String, Chunk)] {
    static P: OnceLock<Vec<(String, Chunk)>> = OnceLock::new();
    P.get_or_init(|| {
        chunks()
            .iter()
            .map(|(p, b)| {
                (
                    p.clone(),
                    Chunk::parse(b).unwrap_or_else(|e| panic!("{p}: {e}")),
                )
            })
            .collect()
    })
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn all_chunks_round_trip_byte_exact() {
    let c = chunks();
    assert_eq!(c.len(), 163);
    assert_eq!(c.iter().filter(|(p, _)| p.ends_with(".dcsc")).count(), 135);
    assert_eq!(c.iter().filter(|(p, _)| p.ends_with(".luac")).count(), 28);
    for (path, bytes) in c {
        let chunk = Chunk::parse(bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(&chunk.to_bytes(), bytes, "{path}: dump differs");
        assert_eq!(bytes.get(..18), Some(&HEADER[..]), "{path}");
        // Disassembly: header lines + one line per instruction.
        let dis = chunk.disassemble();
        assert_eq!(dis.lines().count(), 2 + chunk.main.code.len(), "{path}");
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn structure_census_matches_spec() {
    let p = parsed();
    let sizes: Vec<usize> = chunks().iter().map(|(_, b)| b.len()).collect();
    assert_eq!(sizes.iter().min(), Some(&298));
    assert_eq!(sizes.iter().max(), Some(&27_379));
    let (mut nk, mut ns, mut nn, mut nnil) = (0, 0, 0, 0);
    let (mut frac, mut neg, mut lo, mut hi) = (0, 0, i32::MAX, i32::MIN);
    let mut high_strings = 0;
    for (path, c) in p {
        let m = &c.main;
        assert!(m.protos.is_empty(), "{path}: nested protos");
        assert_eq!(
            (m.nups, m.num_params, m.is_vararg, m.line_defined),
            (0, 0, 0, 0),
            "{path}"
        );
        assert!((6..=42).contains(&m.max_stack_size), "{path}");
        assert!(m.line_info.is_empty() && m.loc_vars.is_empty() && m.upvalue_names.is_empty());
        assert_eq!(m.source.as_deref(), Some(&b"=(none)"[..]), "{path}");
        assert!(m.constants.len() <= 830 && m.code.len() <= 3031, "{path}");
        let mut seen = HashSet::new();
        for k in &m.constants {
            assert!(seen.insert(k.clone()), "{path}: duplicate constant");
            nk += 1;
            match k {
                Constant::Nil => nnil += 1,
                Constant::Number(n) => {
                    nn += 1;
                    frac += usize::from(n & 0xFFF != 0);
                    neg += usize::from(*n < 0);
                    lo = lo.min(*n);
                    hi = hi.max(*n);
                }
                Constant::String(s) => {
                    ns += 1;
                    assert!(s.iter().all(|&b| b >= 0x20 && !(0x80..0xA1).contains(&b)));
                    high_strings += usize::from(s.iter().any(|&b| b >= 0x80));
                }
            }
        }
    }
    assert_eq!((nk, ns, nn, nnil), (15_320, 9777, 5543, 0));
    assert_eq!((frac, neg, lo, hi), (372, 51, -10_239_999, 40_960_000));
    assert_eq!(high_strings, 69);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn opcode_histogram_matches_spec() {
    let mut count: BTreeMap<OpCode, (usize, usize)> = BTreeMap::new();
    for (_, c) in parsed() {
        let mut here = HashSet::new();
        for &raw in &c.main.code {
            let op = Instruction(raw).op().expect("valid opcode");
            count.entry(op).or_default().0 += 1;
            here.insert(op);
        }
        for op in here {
            count.entry(op).or_default().1 += 1;
        }
        let last = Instruction(*c.main.code.last().expect("code"));
        assert_eq!(
            (last.op(), last.a(), last.b()),
            (Some(OpCode::Return), 0, 1)
        );
    }
    let expected: BTreeMap<OpCode, (usize, usize)> = [
        (OpCode::LoadK, (54_622, 162)),
        (OpCode::SetList, (11_876, 163)),
        (OpCode::NewTable, (11_763, 163)),
        (OpCode::SetGlobal, (3211, 163)),
        (OpCode::GetGlobal, (2839, 19)),
        (OpCode::SetTable, (756, 7)),
        (OpCode::Return, (163, 163)),
        (OpCode::LoadBool, (56, 3)),
    ]
    .into_iter()
    .collect();
    assert_eq!(count, expected);
    assert!(count.keys().all(|op| lua::WHITELIST.contains(op)));
}

/// Statistics of one evaluation for the census.
#[derive(Default)]
struct Census {
    tables: usize,
    reachable: usize,
    shared: usize,
    unused_array: usize,
    empty: usize,
    string_keyed: usize,
    mixed: usize,
    numeric_hash_keys: usize,
    holes: usize,
    values: [usize; 5], // nil, bool, number, string, table
    max_depth: usize,
}

fn census(ev: &Evaluated) -> Census {
    let mut c = Census {
        tables: ev.tables().len(),
        ..Census::default()
    };
    let mut refs: HashMap<TableId, usize> = HashMap::new();
    for (_, v) in ev.globals() {
        if let Value::Table(id) = v {
            *refs.entry(id).or_default() += 1;
        }
    }
    for (i, t) in ev.tables().iter().enumerate() {
        let id = TableId(i as u32);
        let mut has_str = false;
        let mut has_num = false;
        let mut used_array = 0;
        for (k, v) in ev.entries(id) {
            match k {
                Value::String(_) => has_str = true,
                Value::Number(_) => has_num = true,
                _ => {}
            }
            let slot = match v {
                Value::Nil => 0,
                Value::Boolean(_) => 1,
                Value::Number(_) => 2,
                Value::String(_) => 3,
                Value::Table(child) => {
                    *refs.entry(child).or_default() += 1;
                    4
                }
            };
            c.values[slot] += 1;
        }
        for n in 0..t.node_count() {
            if let Some((Value::Number(_), v, _)) = t.node(n)
                && !v.is_nil()
            {
                c.numeric_hash_keys += 1;
            }
        }
        let array_entries = ev
            .entries(id)
            .filter(|(k, _)| matches!(k, Value::Number(_)))
            .count();
        used_array += array_entries;
        if used_array < t.array_size() {
            c.unused_array += 1;
            // A hole: a used slot after an unused one.
            let mut seen_gap = false;
            let mut keys: Vec<i32> = ev
                .entries(id)
                .filter_map(|(k, _)| {
                    if let Value::Number(n) = k {
                        Some(n >> 12)
                    } else {
                        None
                    }
                })
                .collect();
            keys.sort_unstable();
            for (i, k) in keys.iter().enumerate() {
                if *k != i as i32 + 1 {
                    seen_gap = true;
                }
            }
            c.holes += usize::from(seen_gap);
        }
        c.empty += usize::from(t.is_empty());
        c.string_keyed += usize::from(has_str);
        c.mixed += usize::from(has_str && has_num);
    }
    c.reachable = lua::first_reach_order(ev).len();
    c.shared = refs.values().filter(|&&n| n > 1).count();
    // Depth: longest chain of tables from a global.
    let mut depth: HashMap<TableId, usize> = HashMap::new();
    fn d(ev: &Evaluated, id: TableId, memo: &mut HashMap<TableId, usize>, guard: usize) -> usize {
        if let Some(&x) = memo.get(&id) {
            return x;
        }
        assert!(guard < 1000, "cycle or absurd depth");
        let mut best = 0;
        for (_, v) in ev.entries(id) {
            if let Value::Table(c) = v {
                best = best.max(d(ev, c, memo, guard + 1));
            }
        }
        memo.insert(id, best + 1);
        best + 1
    }
    for (_, v) in ev.globals() {
        if let Value::Table(id) = v {
            c.max_depth = c.max_depth.max(d(ev, id, &mut depth, 0));
        }
    }
    c
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn evaluation_census_matches_spec() {
    let mut report = String::new();
    let mut total = Census::default();
    let (mut new_keys, mut collisions, mut rehashes) = (0u64, 0u64, 0u64);
    let mut max_globals = 0;
    let mut track_tables = 0;
    let (mut max_work, mut max_bound, mut max_dump) = (0usize, 0usize, 0usize);
    for (path, chunk) in parsed() {
        let ev = lua::evaluate(chunk).unwrap_or_else(|e| panic!("{path}: {e}"));
        let s = ev.stats();
        max_work = max_work.max(s.work);
        max_bound = max_bound.max(s.output_bound);
        let c = census(&ev);
        new_keys += s.table.new_keys;
        collisions += s.table.collisions;
        rehashes += s.table.rehashes;
        max_globals = max_globals.max(ev.global_count());
        let _ = writeln!(
            report,
            "{path}\tglobals {}\ttables {}\tsteps {}\tnewkey {}\tcollisions {}\trehash {}\tshared {}\tdepth {}",
            ev.global_count(),
            c.tables,
            s.steps,
            s.table.new_keys,
            s.table.collisions,
            s.table.rehashes,
            c.shared,
            c.max_depth
        );
        total.tables += c.tables;
        total.reachable += c.reachable;
        total.shared += c.shared;
        total.unused_array += c.unused_array;
        total.empty += c.empty;
        total.string_keyed += c.string_keyed;
        total.mixed += c.mixed;
        total.numeric_hash_keys += c.numeric_hash_keys;
        total.holes += c.holes;
        total.max_depth = total.max_depth.max(c.max_depth);
        for i in 0..5 {
            total.values[i] += c.values[i];
        }
        // The canonical dump is deterministic and non-empty.
        let dump = lua::canonical_dump_evaluated(&ev);
        assert!(!dump.is_empty(), "{path}");
        assert!(
            dump.len() <= s.output_bound,
            "{path}: the output bound is not a bound"
        );
        max_dump = max_dump.max(dump.len());
        assert_eq!(
            lua::canonical_dump(&chunks().iter().find(|(p, _)| p == path).expect("chunk").1)
                .expect("dump"),
            dump
        );
        track_tables += usize::from(matches!(ev.global(b"Track"), Some(Value::Table(_))));
    }
    // Spec §6.4: 120 tracks + 3 prebuilds.
    assert_eq!(track_tables, 123);
    let _ = writeln!(
        report,
        "TOTAL tables {} reachable {} shared {} unused-array {} empty {} string-keyed {} mixed {} \
         numeric-hash-keys {} holes {} values nil/bool/num/str/table {:?} depth {} newkey {new_keys} \
         collisions {collisions} rehash {rehashes} max-globals {max_globals}",
        total.tables,
        total.reachable,
        total.shared,
        total.unused_array,
        total.empty,
        total.string_keyed,
        total.mixed,
        total.numeric_hash_keys,
        total.holes,
        total.values,
        total.max_depth,
    );
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("lua_census.txt");
    std::fs::write(&out, &report).expect("write census");
    println!("{}", report.lines().last().unwrap_or(""));
    println!("per-chunk stats: {}", out.display());
    println!(
        "limits: max work {max_work} of {} units, max output bound {max_bound} of {} bytes (largest dump {max_dump})",
        lua::MAX_WORK,
        lua::MAX_OUTPUT_BYTES
    );
    // The ROM stays far below the fail-closed limits.
    assert!(max_work <= lua::MAX_WORK / 100, "max work {max_work}");
    assert!(
        max_bound <= lua::MAX_OUTPUT_BYTES / 10,
        "max bound {max_bound}"
    );

    // Spec §4.3.
    assert_eq!(total.tables, 11_763);
    assert_eq!(
        total.reachable, 11_763,
        "every table reachable from the globals"
    );
    assert_eq!(rehashes, 0);
    assert_eq!((new_keys, collisions), (756, 220));
    assert_eq!(total.numeric_hash_keys, 0);
    assert_eq!(total.holes, 0);
    assert_eq!(total.unused_array, 264);
    assert_eq!(total.empty, 2);
    assert_eq!(total.string_keyed, 70);
    assert_eq!(total.mixed, 0);
    assert_eq!(total.values, [0, 56, 41_331, 15_578, 9637]);
    assert_eq!(total.shared, 503);
    assert_eq!(total.max_depth, 5);
    assert_eq!(max_globals, 314);
}
