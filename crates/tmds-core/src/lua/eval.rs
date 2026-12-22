//! The restricted evaluator (spec §5): the census' 8 opcodes over game-exact tables; anything else fails closed.

use std::collections::{BTreeMap, HashMap};

use super::LuaError;
use super::chunk::{Chunk, Constant};
use super::opcode::{Instruction, LFIELDS_PER_FLUSH, MAXSTACK, OpCode, fb2int};
use super::table::{Budget, StrId, Strings, Table, TableError, TableId, TableStats, Value};

/// At most this many instructions are executed (the whitelist has no jumps, so a valid chunk needs at most its
/// code size).
pub const MAX_STEPS: usize = 1 << 20;
/// At most this many work units are spent: one per instruction, per SETLIST element, per hash-chain node visited
/// (lookup and `newkey`), per `firstfree` step, and per array slot or node a rehash visits, allocates or
/// re-inserts. Bounds the CPU time of hostile chunks (e.g. a large array part rehashed over and over); the ROM's
/// chunks use far less (see [`EvalStats::work`]).
pub const MAX_WORK: usize = 1 << 25;
/// At most this many tables (NEWTABLE executions).
pub const MAX_TABLES: usize = 1 << 18;
/// A NEWTABLE array-size hint above this fails closed (the ROM's maximum is 224).
pub const MAX_ARRAY_HINT: u32 = 1 << 16;
/// A NEWTABLE hash-size hint `C` above this fails closed (the ROM's maximum is 7; the game's own limit is 24).
pub const MAX_LOG_NODES_HINT: u32 = 16;
/// Array slots + hash nodes alive across all tables, at most.
pub const MAX_TOTAL_CELLS: usize = 1 << 21;
/// A string constant longer than this (bytes) fails closed.
pub const MAX_STRING_LEN: usize = 1 << 16;
/// The distinct strings of a chunk (its interned string constants) may hold at most this many bytes together.
pub const MAX_TOTAL_STRING_BYTES: usize = 1 << 22;
/// Upper bound on the text any renderer makes of an evaluation (the canonical dump, the CLI's tree and JSON):
/// [`evaluate`] computes a bound on their size and fails closed above this, so a chunk cannot make them
/// allocate gigabytes (one long string stored in many slots).
pub const MAX_OUTPUT_BYTES: usize = 1 << 25;

/// The opcodes the evaluator runs (spec §4.2).
pub const WHITELIST: [OpCode; 8] = [
    OpCode::LoadK,
    OpCode::LoadBool,
    OpCode::NewTable,
    OpCode::SetTable,
    OpCode::SetList,
    OpCode::GetGlobal,
    OpCode::SetGlobal,
    OpCode::Return,
];

/// Counters from one evaluation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EvalStats {
    pub steps: usize,
    pub tables: usize,
    pub table: TableStats,
    /// Work units spent (see [`MAX_WORK`]).
    pub work: usize,
    /// The bound on rendered output computed against [`MAX_OUTPUT_BYTES`].
    pub output_bound: usize,
}

/// What a chunk leaves behind: the globals it set and every table it created.
#[derive(Debug, Clone)]
pub struct Evaluated {
    strings: Strings,
    tables: Vec<Table>,
    /// Globals set by SETGLOBAL, keyed (and so sorted) by name bytes.
    globals: BTreeMap<Box<[u8]>, Value>,
    stats: EvalStats,
}

impl Evaluated {
    /// Globals the chunk set (SETGLOBAL targets), sorted by name bytes, with their final values (nil included).
    pub fn globals(&self) -> impl Iterator<Item = (&[u8], Value)> + '_ {
        self.globals.iter().map(|(k, &v)| (&k[..], v))
    }

    pub fn global_count(&self) -> usize {
        self.globals.len()
    }

    pub fn global(&self, name: &[u8]) -> Option<Value> {
        self.globals.get(name).copied()
    }

    /// The bytes of an interned string.
    pub fn str(&self, id: StrId) -> &[u8] {
        self.strings.bytes(id)
    }

    pub fn table(&self, id: TableId) -> Option<&Table> {
        self.tables.get(id.0 as usize)
    }

    /// Every table, in creation order.
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    /// A table's entries in the game's `lua_next` order (empty for an unknown id).
    pub fn entries(&self, id: TableId) -> impl Iterator<Item = (Value, Value)> + '_ {
        self.table(id).into_iter().flat_map(Table::entries)
    }

    pub fn stats(&self) -> EvalStats {
        self.stats
    }
}

fn runtime(pc: usize, reason: impl Into<String>) -> LuaError {
    LuaError::Runtime {
        pc,
        reason: reason.into(),
    }
}

fn table_err(pc: usize, e: TableError) -> LuaError {
    match e {
        TableError::Budget(limit) => LuaError::LimitExceeded {
            what: "table cells",
            limit,
        },
        TableError::Work(limit) => LuaError::LimitExceeded {
            what: "work units",
            limit,
        },
        other => runtime(pc, other.to_string()),
    }
}

/// A string for an error message: at most 120 bytes, lossy UTF-8.
fn short(bytes: &[u8]) -> String {
    let cut = bytes.get(..120).unwrap_or(bytes);
    let mut s = String::from_utf8_lossy(cut).into_owned();
    if cut.len() < bytes.len() {
        s.push_str(&format!("… ({} bytes)", bytes.len()));
    }
    s
}

/// Fixed text per rendered line, entry or table (indentation, punctuation, numbers, ids, labels) in the canonical
/// dump, the CLI tree (indentation capped) and the CLI JSON; strings add [`STRING_FACTOR`] bytes per byte.
const ITEM_BOUND: usize = 200;
/// Fixed text of any rendering around its items (JSON's `{"globals": [...], "tables": [...]}` is 43 bytes).
const ENVELOPE_BOUND: usize = 64;
/// Escaping widens a byte to at most 6 bytes (`\u00XX` in JSON; `\xHH` elsewhere).
const STRING_FACTOR: usize = 6;

fn value_bound(strings: &Strings, v: Value) -> usize {
    match v {
        Value::String(s) => strings.bytes(s).len().saturating_mul(STRING_FACTOR),
        _ => 0,
    }
}

/// An upper bound on the size of any rendering: each table body is rendered at most once (later references are
/// short `t<id>` links), so every table and entry is counted once, every global once, plus [`ENVELOPE_BOUND`] for
/// the fixed text around them (the JSON envelope of an empty result is 43 bytes). Every table the chunk created is
/// counted, reachable or not, so the bound is conservative: in effect `MAX_OUTPUT_BYTES / ITEM_BOUND` (about
/// 167 000) also caps tables plus entries. The ROM's largest bound is 606 420 bytes.
fn output_bound(
    strings: &Strings,
    tables: &[Table],
    globals: &BTreeMap<Box<[u8]>, Value>,
) -> usize {
    let mut total = ENVELOPE_BOUND;
    for t in tables {
        total = total.saturating_add(ITEM_BOUND);
        for (k, v) in t.entries() {
            total = total
                .saturating_add(ITEM_BOUND)
                .saturating_add(value_bound(strings, k))
                .saturating_add(value_bound(strings, v));
        }
    }
    for (name, &v) in globals {
        total = total
            .saturating_add(ITEM_BOUND)
            .saturating_add(name.len().saturating_mul(STRING_FACTOR))
            .saturating_add(value_bound(strings, v));
    }
    total
}

/// Runs the main function of `chunk` (spec §5). Fails closed on any opcode outside [`WHITELIST`], on a GETGLOBAL
/// of a name the chunk did not set, on anything the game would raise an error for, and past the limits above.
pub fn evaluate(chunk: &Chunk) -> Result<Evaluated, LuaError> {
    chunk.validate()?;
    let p = &chunk.main;
    if p.is_vararg != 0 {
        return Err(LuaError::UnsupportedMain("the main function is vararg"));
    }
    if p.nups != 0 {
        return Err(LuaError::UnsupportedMain(
            "the main function declares upvalues",
        ));
    }
    let mut strings = Strings::default();
    let mut string_bytes = 0usize;
    let mut konst: Vec<Value> = Vec::with_capacity(p.constants.len());
    for c in &p.constants {
        konst.push(match c {
            Constant::Nil => Value::Nil,
            Constant::Number(n) => Value::Number(*n),
            Constant::String(s) => {
                if s.len() > MAX_STRING_LEN {
                    return Err(LuaError::LimitExceeded {
                        what: "bytes in one string",
                        limit: MAX_STRING_LEN,
                    });
                }
                let before = strings.len();
                let id = strings.intern(s);
                if strings.len() != before {
                    string_bytes = string_bytes.saturating_add(s.len());
                    if string_bytes > MAX_TOTAL_STRING_BYTES {
                        return Err(LuaError::LimitExceeded {
                            what: "string bytes",
                            limit: MAX_TOTAL_STRING_BYTES,
                        });
                    }
                }
                Value::String(id)
            }
        });
    }
    let mut regs = vec![Value::Nil; usize::from(p.max_stack_size)];
    let mut tables: Vec<Table> = Vec::new();
    // Keyed by the interned name: SETGLOBAL neither copies nor compares name bytes.
    let mut globals: HashMap<StrId, Value> = HashMap::new();
    let mut budget = Budget {
        used: 0,
        max: MAX_TOTAL_CELLS,
        work: 0,
        max_work: MAX_WORK,
    };
    let mut stats = EvalStats::default();

    let reg = |regs: &Vec<Value>, r: u32, pc: usize| -> Result<Value, LuaError> {
        regs.get(r as usize)
            .copied()
            .ok_or_else(|| runtime(pc, format!("register {r} out of range")))
    };
    let k = |i: u32, pc: usize| -> Result<Value, LuaError> {
        konst
            .get(i as usize)
            .copied()
            .ok_or_else(|| runtime(pc, format!("constant {i} out of range")))
    };
    let rk = |regs: &Vec<Value>, x: u32, pc: usize| -> Result<Value, LuaError> {
        if x < MAXSTACK {
            reg(regs, x, pc)
        } else {
            k(x - MAXSTACK, pc)
        }
    };
    let as_table = |v: Value, pc: usize, op: &str| -> Result<usize, LuaError> {
        match v {
            Value::Table(id) => Ok(id.0 as usize),
            other => Err(runtime(
                pc,
                format!("{op} on a {} value (not a table)", other.type_name()),
            )),
        }
    };

    let mut pc = 0usize;
    loop {
        stats.steps += 1;
        if stats.steps > MAX_STEPS {
            return Err(LuaError::LimitExceeded {
                what: "steps",
                limit: MAX_STEPS,
            });
        }
        budget.charge(1).map_err(|e| table_err(pc, e))?;
        let raw = *p
            .code
            .get(pc)
            .ok_or_else(|| runtime(pc, "ran past the end of the code"))?;
        let at = pc;
        pc += 1;
        let i = Instruction(raw);
        let op = i
            .op()
            .ok_or_else(|| runtime(at, format!("opcode {} is not below 35", i.op_raw())))?;
        let a = i.a();
        let set_reg = |regs: &mut Vec<Value>, v: Value| -> Result<(), LuaError> {
            let slot = regs
                .get_mut(a as usize)
                .ok_or_else(|| runtime(at, format!("register {a} out of range")))?;
            *slot = v;
            Ok(())
        };
        match op {
            OpCode::LoadK => {
                let v = k(i.bx(), at)?;
                set_reg(&mut regs, v)?;
            }
            OpCode::LoadBool => {
                let b = i.b();
                if b > 1 {
                    return Err(runtime(
                        at,
                        format!("LOADBOOL B={b}: a boolean other than 0/1 is not modelled"),
                    ));
                }
                set_reg(&mut regs, Value::Boolean(b == 1))?;
                if i.c() != 0 {
                    pc += 1;
                }
            }
            OpCode::NewTable => {
                let (b, c) = (i.b(), i.c());
                let narray = fb2int(b).ok_or_else(|| {
                    runtime(at, format!("NEWTABLE B={b}: fb2int overflows a 32-bit int"))
                })?;
                if narray > MAX_ARRAY_HINT {
                    return Err(LuaError::LimitExceeded {
                        what: "NEWTABLE array size",
                        limit: MAX_ARRAY_HINT as usize,
                    });
                }
                if c > super::table::MAXBITS {
                    return Err(runtime(at, format!("NEWTABLE C={c}: table overflow")));
                }
                if c > MAX_LOG_NODES_HINT {
                    return Err(LuaError::LimitExceeded {
                        what: "NEWTABLE log2 hash size",
                        limit: MAX_LOG_NODES_HINT as usize,
                    });
                }
                if tables.len() >= MAX_TABLES {
                    return Err(LuaError::LimitExceeded {
                        what: "tables",
                        limit: MAX_TABLES,
                    });
                }
                let t =
                    Table::new(narray as usize, c, &mut budget).map_err(|e| table_err(at, e))?;
                let id = TableId(u32::try_from(tables.len()).unwrap_or(u32::MAX));
                tables.push(t);
                stats.tables += 1;
                set_reg(&mut regs, Value::Table(id))?;
            }
            OpCode::SetTable => {
                let t = as_table(reg(&regs, a, at)?, at, "SETTABLE")?;
                let key = rk(&regs, i.b(), at)?;
                let val = rk(&regs, i.c(), at)?;
                let table = tables
                    .get_mut(t)
                    .ok_or_else(|| runtime(at, "unknown table"))?;
                let slot = table
                    .set(key, &strings, &mut budget, &mut stats.table)
                    .map_err(|e| table_err(at, e))?;
                table.write(slot, val);
            }
            OpCode::SetList => {
                let t = as_table(reg(&regs, a, at)?, at, "SETLIST")?;
                let bx = i.bx();
                let n = (bx & (LFIELDS_PER_FLUSH - 1)) + 1;
                let base = bx & !(LFIELDS_PER_FLUSH - 1);
                for j in (1..=n).rev() {
                    budget.charge(1).map_err(|e| table_err(at, e))?;
                    let v = reg(&regs, a + j, at)?;
                    let key = i32::try_from(base + j).map_err(|_| runtime(at, "SETLIST index"))?;
                    let table = tables
                        .get_mut(t)
                        .ok_or_else(|| runtime(at, "unknown table"))?;
                    let slot = table
                        .set_num(key, &strings, &mut budget, &mut stats.table)
                        .map_err(|e| table_err(at, e))?;
                    table.write(slot, v);
                }
            }
            OpCode::GetGlobal => {
                let name = match k(i.bx(), at)? {
                    Value::String(s) => s,
                    _ => return Err(runtime(at, "GETGLOBAL name is not a string")),
                };
                let v = globals.get(&name).copied().ok_or_else(|| {
                    runtime(
                        at,
                        format!(
                            "GETGLOBAL of {:?}, which the chunk has not set (library globals are not modelled)",
                            short(strings.bytes(name))
                        ),
                    )
                })?;
                set_reg(&mut regs, v)?;
            }
            OpCode::SetGlobal => {
                let name = match k(i.bx(), at)? {
                    Value::String(s) => s,
                    _ => return Err(runtime(at, "SETGLOBAL name is not a string")),
                };
                let v = reg(&regs, a, at)?;
                globals.insert(name, v);
            }
            OpCode::Return => break,
            other => {
                return Err(LuaError::UnsupportedOpcode {
                    pc: at,
                    name: other.name(),
                });
            }
        }
    }
    // Each distinct name is copied once.
    let globals: BTreeMap<Box<[u8]>, Value> = globals
        .into_iter()
        .map(|(name, v)| (Box::from(strings.bytes(name)), v))
        .collect();
    stats.work = budget.work;
    stats.output_bound = output_bound(&strings, &tables, &globals);
    if stats.output_bound > MAX_OUTPUT_BYTES {
        return Err(LuaError::LimitExceeded {
            what: "bytes of rendered output",
            limit: MAX_OUTPUT_BYTES,
        });
    }
    Ok(Evaluated {
        strings,
        tables,
        globals,
        stats,
    })
}
