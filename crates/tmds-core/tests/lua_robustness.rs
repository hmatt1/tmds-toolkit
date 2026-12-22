//! Lua chunks built in-test (no ROM bytes): parsing, the code check, evaluation, the canonical dump, and
//! truncation/mutation robustness (errors, never panics).

mod common;

use tmds_core::lua::{self, Chunk, LuaError, OpCode, Value};

const LOADK: u32 = 1;
const LOADBOOL: u32 = 2;
const GETGLOBAL: u32 = 5;
const SETGLOBAL: u32 = 7;
const SETTABLE: u32 = 9;
const NEWTABLE: u32 = 10;
const ADD: u32 = 12;
const RETURN: u32 = 27;
const SETLIST: u32 = 31;

fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
    op | (c << 6) | (b << 15) | (a << 24)
}

fn abx(op: u32, a: u32, bx: u32) -> u32 {
    op | (bx << 6) | (a << 24)
}

enum K<'a> {
    Num(i32),
    Str(&'a [u8]),
    Nil,
}

/// Writes a chunk by hand (independent of `Chunk::to_bytes`): the ROM's header, a stripped main function.
fn build(max_stack: u8, consts: &[K<'_>], code: &[u32]) -> Vec<u8> {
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
    put(&mut out, 0); // lineDefined
    out.extend_from_slice(&[0, 0, 0, max_stack]);
    put(&mut out, 0); // line info
    put(&mut out, 0); // locals
    put(&mut out, 0); // upvalues
    put(&mut out, consts.len() as u32);
    for k in consts {
        match k {
            K::Num(n) => {
                out.push(3);
                put(&mut out, *n as u32);
            }
            K::Str(s) => {
                out.push(4);
                put_str(&mut out, s);
            }
            K::Nil => out.push(0),
        }
    }
    put(&mut out, 0); // protos
    put(&mut out, code.len() as u32);
    for &i in code {
        put(&mut out, i);
    }
    out
}

/// `Items = { 1.0, 2.5, "x" }; Cfg = { name = "caf\xE9", on = true, list = Items }; Copy = Items`
fn sample() -> Vec<u8> {
    let k = [
        K::Str(b"Items"),   // 0
        K::Num(0x1000),     // 1
        K::Num(0x2800),     // 2
        K::Str(b"x"),       // 3
        K::Str(b"Cfg"),     // 4
        K::Str(b"name"),    // 5
        K::Str(b"caf\xE9"), // 6
        K::Str(b"on"),      // 7
        K::Str(b"list"),    // 8
        K::Str(b"Copy"),    // 9
    ];
    let rk = |i: u32| 250 + i;
    let code = [
        abc(NEWTABLE, 0, 3, 0), // R0 = {} array 3
        abx(LOADK, 1, 1),
        abx(LOADK, 2, 2),
        abx(LOADK, 3, 3),
        abx(SETLIST, 0, 2), // R0[1..3] = R1..R3
        abx(SETGLOBAL, 0, 0),
        abc(NEWTABLE, 1, 0, 2), // R1 = {} hash 4
        abc(SETTABLE, 1, rk(5), rk(6)),
        abc(LOADBOOL, 2, 1, 0),
        abc(SETTABLE, 1, rk(7), 2),
        abx(GETGLOBAL, 3, 0),
        abc(SETTABLE, 1, rk(8), 3),
        abx(SETGLOBAL, 1, 4),
        abx(SETGLOBAL, 3, 9),
        abc(RETURN, 0, 1, 0),
    ];
    build(4, &k, &code)
}

#[test]
fn sample_parses_round_trips_and_disassembles() {
    let bytes = sample();
    let chunk = Chunk::parse(&bytes).unwrap();
    assert_eq!(chunk.to_bytes(), bytes);
    assert_eq!(chunk.main.code.len(), 15);
    let dis = chunk.disassemble();
    assert!(dis.contains("SETLIST"), "{dis}");
    assert!(dis.contains("R2 := 2.5 (raw 10240)"), "{dis}");
    assert!(dis.contains("R1[\"name\"] := \"caf\u{e9}\""), "{dis}");
    assert!(dis.contains("Cfg := R1"), "{dis}");
}

#[test]
fn sample_evaluates_with_shared_tables() {
    let chunk = Chunk::parse(&sample()).unwrap();
    let ev = lua::evaluate(&chunk).unwrap();
    let names: Vec<&[u8]> = ev.globals().map(|(n, _)| n).collect();
    assert_eq!(names, [&b"Cfg"[..], b"Copy", b"Items"]);
    let Some(Value::Table(items)) = ev.global(b"Items") else {
        panic!("Items is not a table")
    };
    assert_eq!(ev.global(b"Copy"), Some(Value::Table(items)));
    let list: Vec<(Value, Value)> = ev.entries(items).collect();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0], (Value::Number(0x1000), Value::Number(0x1000)));
    assert_eq!(list[1], (Value::Number(0x2000), Value::Number(0x2800)));
    let dump = lua::canonical_dump(&sample()).unwrap();
    // Items is reached first inside Cfg (as Cfg.list), so it is t2 and later references print `t2`.
    assert!(dump.starts_with("Cfg=t1{"), "{dump}");
    assert!(
        dump.contains("t2{n:4096=n:4096,n:8192=n:10240,n:12288=s:\"x\"}"),
        "{dump}"
    );
    assert!(dump.contains("s:\"caf\\xE9\""), "{dump}");
    assert!(dump.contains("s:\"on\"=true"), "{dump}");
    assert!(dump.ends_with("Copy=t2\nItems=t2\n"), "{dump}");
    assert_eq!(dump.lines().count(), 3);
}

#[test]
fn unsupported_opcode_names_opcode_and_pc() {
    let code = [
        abx(LOADK, 0, 0),
        abc(ADD, 1, 0, 0),
        abx(SETGLOBAL, 1, 1),
        abc(RETURN, 0, 1, 0),
    ];
    let bytes = build(2, &[K::Num(1), K::Str(b"G")], &code);
    let chunk = Chunk::parse(&bytes).unwrap();
    assert_eq!(
        lua::evaluate(&chunk).unwrap_err(),
        LuaError::UnsupportedOpcode { pc: 1, name: "ADD" }
    );
}

#[test]
fn getglobal_of_unset_name_fails_closed() {
    let code = [abx(GETGLOBAL, 0, 0), abc(RETURN, 0, 1, 0)];
    let chunk = Chunk::parse(&build(1, &[K::Str(b"print")], &code)).unwrap();
    assert!(matches!(
        lua::evaluate(&chunk),
        Err(LuaError::Runtime { pc: 0, .. })
    ));
}

#[test]
fn settable_on_non_table_and_nil_key_fail_closed() {
    let code = [
        abx(LOADK, 0, 0),
        abc(SETTABLE, 0, 251, 251),
        abc(RETURN, 0, 1, 0),
    ];
    let chunk = Chunk::parse(&build(1, &[K::Num(1), K::Str(b"k")], &code)).unwrap();
    assert!(matches!(
        lua::evaluate(&chunk),
        Err(LuaError::Runtime { pc: 1, .. })
    ));
    let code = [
        abc(NEWTABLE, 0, 0, 0),
        abc(SETTABLE, 0, 250, 251),
        abc(RETURN, 0, 1, 0),
    ];
    let chunk = Chunk::parse(&build(1, &[K::Nil, K::Num(1)], &code)).unwrap();
    assert!(matches!(
        lua::evaluate(&chunk),
        Err(LuaError::Runtime { pc: 1, .. })
    ));
}

#[test]
fn newtable_size_guards() {
    for (b, c) in [(236u32, 0u32), (511, 0), (0, 25), (0, 20), (135, 0)] {
        let code = [abc(NEWTABLE, 0, b, c), abc(RETURN, 0, 1, 0)];
        let chunk = Chunk::parse(&build(1, &[], &code)).unwrap();
        assert!(lua::evaluate(&chunk).is_err(), "B={b} C={c}");
    }
}

#[test]
fn rehash_paths_keep_every_entry() {
    // A table created with no hash part receives 40 string keys and a list: many rehashes.
    let mut consts: Vec<Vec<u8>> = (0..40).map(|i| format!("key{i}").into_bytes()).collect();
    consts.push(b"T".to_vec());
    let k: Vec<K<'_>> = consts.iter().map(|s| K::Str(s)).collect();
    let mut code = vec![abc(NEWTABLE, 0, 0, 0)];
    for i in 0..40u32 {
        code.push(abc(SETTABLE, 0, 250 + i, 250 + (39 - i)));
    }
    // T[1..5] = key0..key4 via SETLIST into a table with no array part.
    for r in 1..=5u32 {
        code.push(abx(LOADK, r, r - 1));
    }
    code.push(abx(SETLIST, 0, 4));
    code.push(abx(SETGLOBAL, 0, 40));
    code.push(abc(RETURN, 0, 1, 0));
    let chunk = Chunk::parse(&build(6, &k, &code)).unwrap();
    let ev = lua::evaluate(&chunk).unwrap();
    assert!(ev.stats().table.rehashes > 0);
    let Some(Value::Table(t)) = ev.global(b"T") else {
        panic!()
    };
    let entries: Vec<(Value, Value)> = ev.entries(t).collect();
    assert_eq!(entries.len(), 45);
    for k in 1..=5 {
        assert!(
            entries
                .iter()
                .any(|(key, _)| *key == Value::Number(k << 12))
        );
    }
}

#[test]
fn code_check_rejects_bad_code() {
    // Last instruction not RETURN.
    let e = Chunk::parse(&build(1, &[K::Num(1)], &[abx(LOADK, 0, 0)])).unwrap_err();
    assert!(matches!(e, LuaError::BadCode { .. }), "{e}");
    // Opcode >= 35.
    let e = Chunk::parse(&build(1, &[], &[40, abc(RETURN, 0, 1, 0)])).unwrap_err();
    assert!(matches!(e, LuaError::BadCode { pc: Some(0), .. }), "{e}");
    // Register out of range; constant out of range; SETGLOBAL of a number.
    for code in [
        vec![abx(LOADK, 1, 0), abc(RETURN, 0, 1, 0)],
        vec![abx(LOADK, 0, 5), abc(RETURN, 0, 1, 0)],
        vec![abx(SETGLOBAL, 0, 0), abc(RETURN, 0, 1, 0)],
        vec![abc(RETURN, 0, 3, 0)],
        vec![abc(LOADBOOL, 0, 1, 1), abc(RETURN, 0, 1, 0)],
        vec![abx(SETLIST, 0, 1), abc(RETURN, 0, 1, 0)],
        vec![abc(20, 0, 0, 0), abc(RETURN, 0, 1, 0)], // JMP sBx = -131071
    ] {
        let e = Chunk::parse(&build(1, &[K::Num(1)], &code)).unwrap_err();
        assert!(matches!(e, LuaError::BadCode { .. }), "{e}");
    }
    // RETURN with B > 1 is checked against maxstacksize; B = 0 and 1 are not.
    assert!(Chunk::parse(&build(1, &[], &[abc(RETURN, 0, 2, 0)])).is_ok());
    assert!(Chunk::parse(&build(1, &[], &[abc(RETURN, 0, 0, 0)])).is_ok());
}

#[test]
fn header_strings_and_counts_are_checked() {
    let good = sample();
    // Wrong endianness byte, test number, trailing byte.
    for (at, v) in [(5usize, 0u8), (14, 0x77), (4, 0x51)] {
        let mut b = good.clone();
        b[at] = v;
        assert!(matches!(Chunk::parse(&b), Err(LuaError::BadHeader { .. })));
    }
    let mut b = good.clone();
    b.push(0);
    assert!(matches!(
        Chunk::parse(&b),
        Err(LuaError::TrailingBytes { count: 1, .. })
    ));
    // A huge constant count fails before allocating.
    let mut b = build(1, &[], &[abc(RETURN, 0, 1, 0)]);
    let at = 18 + 12 + 4 + 4 + 12; // source, lineDefined, 4 bytes, 3 counts
    b[at..at + 4].copy_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
    assert!(matches!(
        Chunk::parse(&b),
        Err(LuaError::CountTooLarge { .. })
    ));
    // A negative count is a bad integer.
    b[at..at + 4].copy_from_slice(&(-1i32).to_le_bytes());
    assert!(matches!(Chunk::parse(&b), Err(LuaError::BadInteger { .. })));
    // A string constant without its NUL.
    let mut b = build(1, &[K::Str(b"ab")], &[abc(RETURN, 0, 1, 0)]);
    let pos = b.windows(3).position(|w| w == b"ab\0").unwrap();
    b[pos + 2] = b'c';
    assert!(matches!(
        Chunk::parse(&b),
        Err(LuaError::StringNotTerminated { .. })
    ));
}

#[test]
fn whitelist_is_the_census() {
    assert_eq!(lua::WHITELIST.len(), 8);
    assert!(lua::WHITELIST.contains(&OpCode::SetList));
    assert!(!lua::WHITELIST.contains(&OpCode::Closure));
}

#[test]
fn truncation_never_panics() {
    let good = sample();
    for len in 0..good.len() {
        assert!(Chunk::parse(&good[..len]).is_err(), "len {len}");
        let _ = lua::canonical_dump(&good[..len]);
    }
}

#[test]
fn mutations_never_panic() {
    let good = sample();
    let mut rng = common::Rng::new(0x005E_ED1A);
    let mut parsed = 0;
    let mut evaluated = 0;
    for _ in 0..20_000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(b.len());
            b[at] = (rng.next_u64() & 0xFF) as u8;
        }
        if let Ok(chunk) = Chunk::parse(&b) {
            parsed += 1;
            assert_eq!(chunk.to_bytes(), b);
            let _ = chunk.disassemble();
            if let Ok(ev) = lua::evaluate(&chunk) {
                evaluated += 1;
                let _ = lua::canonical_dump_evaluated(&ev);
            }
        }
    }
    assert!(parsed > 0 && evaluated > 0, "{parsed} {evaluated}");
}

#[test]
fn instruction_mutations_never_panic() {
    // Random whitelisted instructions with operands mostly in valid ranges (registers < 8, constants < 5, RK
    // either), now and then a raw random word, inside an otherwise valid chunk.
    let k = [
        K::Num(0x1000),
        K::Str(b"a"),
        K::Str(b"b"),
        K::Nil,
        K::Num(0x2800),
    ];
    let mut rng = common::Rng::new(77);
    let (mut parsed, mut evaluated, mut tables) = (0usize, 0usize, 0usize);
    for _ in 0..20_000 {
        let n = 1 + rng.below(12);
        let mut code: Vec<u32> = Vec::with_capacity(n + 1);
        for _ in 0..n {
            let reg = |rng: &mut common::Rng| rng.below(8) as u32;
            let rk = |rng: &mut common::Rng| {
                if rng.below(2) == 0 {
                    rng.below(8) as u32
                } else {
                    250 + rng.below(k.len()) as u32
                }
            };
            let i = match rng.below(9) {
                0 => abx(LOADK, reg(&mut rng), rng.below(k.len()) as u32),
                1 => abc(LOADBOOL, reg(&mut rng), rng.below(2) as u32, 0),
                2 => abc(
                    NEWTABLE,
                    reg(&mut rng),
                    rng.below(20) as u32,
                    rng.below(4) as u32,
                ),
                3 | 4 => abc(SETTABLE, reg(&mut rng), rk(&mut rng), rk(&mut rng)),
                5 => {
                    let a = rng.below(4) as u32;
                    let items = rng.below((7 - a) as usize) as u32; // a + items + 1 < 8
                    abx(SETLIST, a, (rng.below(3) as u32) * 32 + items)
                }
                6 => abx(GETGLOBAL, reg(&mut rng), 1 + rng.below(2) as u32),
                7 => abx(SETGLOBAL, reg(&mut rng), 1 + rng.below(2) as u32),
                _ => rng.next_u64() as u32,
            };
            code.push(i);
        }
        code.push(abc(RETURN, 0, 1, 0));
        if let Ok(chunk) = Chunk::parse(&build(8, &k, &code)) {
            parsed += 1;
            let _ = chunk.disassemble();
            if let Ok(ev) = lua::evaluate(&chunk) {
                evaluated += 1;
                tables += ev.stats().tables;
                let _ = lua::canonical_dump_evaluated(&ev);
            }
        }
    }
    println!("instruction mutations: {parsed} parsed, {evaluated} evaluated, {tables} tables");
    assert!(
        parsed > 2_000 && evaluated > 500 && tables > 0,
        "{parsed} parsed, {evaluated} evaluated, {tables} tables"
    );
}

/// The rehash thrash: a table whose array part holds 65 536 values gets one string key after another, each
/// set and then cleared. The node part stays at 1-2 nodes, so every second or third insertion finds no free node
/// and rehashes, and every rehash visits the whole array part. `loop_pairs` set/clear pairs follow the fill.
fn thrash_chunk(loop_pairs: usize) -> Vec<u8> {
    let k = [
        K::Num(0x1000), // 0: value
        K::Str(b"a"),   // 1..=3: keys
        K::Str(b"b"),
        K::Str(b"c"),
        K::Nil,       // 4
        K::Str(b"T"), // 5
    ];
    // NEWTABLE B = 129: fb2int = 1 << 16 slots.
    let mut code = vec![abc(NEWTABLE, 0, 129, 0)];
    for r in 1..=32 {
        code.push(abx(LOADK, r, 0));
    }
    for block in 0..2048u32 {
        code.push(abx(SETLIST, 0, block * 32 + 31));
    }
    for i in 0..loop_pairs {
        let key = 251 + (i % 3) as u32;
        code.push(abc(SETTABLE, 0, key, 250));
        code.push(abc(SETTABLE, 0, key, 254));
    }
    code.push(abx(SETGLOBAL, 0, 5));
    code.push(abc(RETURN, 0, 1, 0));
    build(33, &k, &code)
}

#[test]
fn rehash_thrash_is_reproduced_and_fails_closed_fast() {
    // A short run completes and shows the thrash: a rehash for nearly every other insertion, each costing the
    // array size.
    let chunk = Chunk::parse(&thrash_chunk(300)).unwrap();
    let ev = lua::evaluate(&chunk).unwrap();
    let s = ev.stats();
    println!(
        "thrash, 300 pairs: {} rehashes, {} work units",
        s.table.rehashes, s.work
    );
    assert!(s.table.rehashes >= 100, "{s:?}");
    assert!(s.work >= 100 * 65_536, "{s:?}");
    // The long run (100 000 pairs, ~6.5e9 slot visits without the work budget) stops at the budget.
    let chunk = Chunk::parse(&thrash_chunk(100_000)).unwrap();
    let start = std::time::Instant::now();
    let err = lua::evaluate(&chunk).unwrap_err();
    let took = start.elapsed();
    println!("thrash, 100 000 pairs: {err} after {took:?}");
    assert_eq!(
        err,
        LuaError::LimitExceeded {
            what: "work units",
            limit: lua::MAX_WORK
        }
    );
    assert!(took.as_secs() < 20, "{took:?}");
}

#[test]
fn disassembly_of_a_huge_chunk_is_bounded() {
    // One 500 000-byte string constant loaded 50 000 times (~700 KB of chunk; inlined in full this would be
    // 25 GB of text): each line shows the first 120 bytes.
    let big = vec![b'x'; 500_000];
    let mut code = vec![abx(LOADK, 0, 0); 50_000];
    code.push(abc(RETURN, 0, 1, 0));
    let chunk = Chunk::parse(&build(1, &[K::Str(&big)], &code)).unwrap();
    let dis = chunk.disassemble();
    assert!(dis.len() <= lua::MAX_DISASM_BYTES, "{}", dis.len());
    assert!(dis.contains("… (500000 bytes)"));
    assert_eq!(dis.lines().count(), 2 + 50_001);
    // 200 000 of them pass the cap: an explicit truncation line ends the text.
    let mut code = vec![abx(LOADK, 0, 0); 200_000];
    code.push(abc(RETURN, 0, 1, 0));
    let chunk = Chunk::parse(&build(1, &[K::Str(&big)], &code)).unwrap();
    let dis = chunk.disassemble();
    assert!(dis.len() <= lua::MAX_DISASM_BYTES + 4096, "{}", dis.len());
    let last = dis.lines().last().unwrap_or("");
    assert!(last.starts_with("; ... truncated"), "{last}");
}

#[test]
fn rendered_output_and_strings_are_bounded() {
    // One 60 000-byte string stored in 65 536 slots: ~4 GB of canonical dump.
    let big = vec![b'y'; 60_000];
    let mut code = vec![abc(NEWTABLE, 0, 129, 0)];
    for r in 1..=32 {
        code.push(abx(LOADK, r, 0));
    }
    for block in 0..2048u32 {
        code.push(abx(SETLIST, 0, block * 32 + 31));
    }
    code.push(abx(SETGLOBAL, 0, 1));
    code.push(abc(RETURN, 0, 1, 0));
    let bytes = build(33, &[K::Str(&big), K::Str(b"T")], &code);
    let limit = LuaError::LimitExceeded {
        what: "bytes of rendered output",
        limit: lua::MAX_OUTPUT_BYTES,
    };
    let chunk = Chunk::parse(&bytes).unwrap();
    assert_eq!(lua::evaluate(&chunk).unwrap_err(), limit);
    assert_eq!(lua::canonical_dump(&bytes).unwrap_err(), limit);
    // A string constant over the per-string limit.
    let huge = vec![b'z'; lua::MAX_STRING_LEN + 1];
    let bytes = build(1, &[K::Str(&huge)], &[abc(RETURN, 0, 1, 0)]);
    assert_eq!(
        lua::canonical_dump(&bytes).unwrap_err(),
        LuaError::LimitExceeded {
            what: "bytes in one string",
            limit: lua::MAX_STRING_LEN
        }
    );
    // 100 000 SETGLOBALs of one 60 000-byte name: one global, no per-instruction copy.
    let mut code = vec![abx(LOADK, 0, 1)];
    code.extend(std::iter::repeat_n(abx(SETGLOBAL, 0, 0), 100_000));
    code.push(abc(RETURN, 0, 1, 0));
    let chunk = Chunk::parse(&build(1, &[K::Str(&big), K::Num(1)], &code)).unwrap();
    let start = std::time::Instant::now();
    let ev = lua::evaluate(&chunk).unwrap();
    assert_eq!(ev.global_count(), 1);
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn deep_nesting_renders_without_recursion() {
    // `G = {a = {a = ... {} }}`, 20 000 tables deep, built two registers at a time.
    let depth = 20_000u32;
    let mut code = vec![abc(NEWTABLE, 0, 0, 0)];
    for i in 0..depth {
        let (x, y) = if i % 2 == 0 { (1, 0) } else { (0, 1) };
        code.push(abc(NEWTABLE, x, 0, 1));
        code.push(abc(SETTABLE, x, 250, y));
    }
    code.push(abx(SETGLOBAL, depth % 2, 1));
    code.push(abc(RETURN, 0, 1, 0));
    let bytes = build(2, &[K::Str(b"a"), K::Str(b"G")], &code);
    let dump = lua::canonical_dump(&bytes).unwrap();
    assert!(dump.starts_with("G=t1{s:\"a\"=t2{"));
    assert!(dump.ends_with(&format!(
        "t{}{{}}{}\n",
        depth + 1,
        "}".repeat(depth as usize)
    )));
    let ev = lua::evaluate(&Chunk::parse(&bytes).unwrap()).unwrap();
    assert_eq!(lua::first_reach_order(&ev).len(), depth as usize + 1);
}

#[test]
fn deep_prototypes_fail_closed_and_dump_without_recursion() {
    fn nested(depth: usize) -> lua::Proto {
        let leaf = || lua::Proto {
            source: None,
            line_defined: 0,
            nups: 0,
            num_params: 0,
            is_vararg: 0,
            max_stack_size: 1,
            line_info: vec![],
            loc_vars: vec![],
            upvalue_names: vec![],
            constants: vec![],
            protos: vec![],
            code: vec![abc(RETURN, 0, 1, 0)],
        };
        let mut p = leaf();
        for _ in 0..depth {
            let mut parent = leaf();
            parent.protos.push(p);
            p = parent;
        }
        p
    }
    let ok = Chunk { main: nested(60) };
    let bytes = ok.to_bytes();
    assert_eq!(Chunk::parse(&bytes).unwrap(), ok);
    let deep = Chunk { main: nested(1000) };
    let bytes = deep.to_bytes();
    assert_eq!(
        Chunk::parse(&bytes).unwrap_err(),
        LuaError::TooDeep {
            limit: lua::MAX_PROTO_DEPTH
        }
    );
    assert!(deep.validate().is_err());
    let dis = deep.disassemble();
    assert_eq!(dis.matches("; function").count(), 1001);
}
