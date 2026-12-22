//! The game's Lua on the host: run a chunk exactly as the game does and dump the globals it set.
//!
//! `build.rs` compiles the decompilation's patched Lua 5.0.2 (`src/vendor/lua`, the files that are in the ROM)
//! for the host with three host transformations (a 32-bit `Instruction`, and the undumper's 4-byte `size_t`, read
//! and header check), the game's own `tm_prefix.h` minus its MSL lines, and our shims for the game's allocator and
//! the NitroSDK FX functions. `cpp/lua_harness.c` then does what `LuaScript`/`ScriptLoader` do with a script
//! (open base/table/math, `luaL_loadbuffer`, `lua_pcall(L, 0, 0, 0)`, collect garbage) and walks the globals the
//! chunk set, and every table reachable from them, with the game's own `lua_next`. See `docs/oracle.md`, "Lua".
//!
//! [`game_canonical_dump`] renders that walk in the canonical dump format shared with `tmds_core::lua`
//! (`docs/formats/lua-chunk.md` §9):
//! globals sorted by name bytes, one `name=value` line each; tables `t<id>{k=v,...}` in `lua_next` order the
//! first time they are reached depth-first, `t<id>` afterwards.
//!
//! # The input gate
//!
//! The game's code trusts its chunks. Before any chunk reaches it, [`inspect`] reads the chunk exactly as
//! `lundump.c` does and refuses (`OracleError::LuaRejected`) anything that could make the game's code misbehave
//! on the host, rather than merely fail: counts larger than the bytes left (the game allocates first, and a
//! wrapped size would let `luaG_checkcode` read past the code), a function with no instructions (`precheck`
//! reads `code[sizecode-1]`, `ldebug.c:279`), NULL strings the game would dereference (the main function's source,
//! which `LoadChunk` passes no parent for, `lundump.c:257`, and error messages print; local variable and upvalue
//! names, read by `getstr` in `luaF_getlocalname`, `lfunc.c:130`, and `lua_getupvalue`, `lapi.c:890`), opcodes
//! ≥ 35 (`luaP_opmodes` is indexed unchecked),
//! anything that could call a function or loop (CALL, TAILCALL, TFORLOOP, TFORPREP, FORLOOP, SETLISTO, POW through
//! a global `__pow`, CONCAT, backward jumps), NEWTABLE operands whose C shifts are undefined (`B >> 3 ≥ 32` in
//! `fb2int`, `lobject.h:326`; `C ≥ 31` in `twoto`, computed before the size check, `ltable.c:251`) or whose array
//! hint is huge, and a main function with upvalues (`f_parser` gives the closure none). What is left runs each
//! instruction at most once, never calls anything and allocates a bounded amount (also capped by the allocator,
//! [`MEMORY_LIMIT`]). The gate decides nothing about the result: a chunk it lets through is run unchanged, and
//! every ROM chunk passes it.

use std::fmt::Write as _;

use crate::error::OracleError;

/// Memory the game's Lua may hold at once for one chunk; past it `game_realloc` fails and Lua raises a memory
/// error. The ROM's chunks need at most 174 108 bytes on a 64-bit Windows host.
pub const MEMORY_LIMIT: usize = 64 << 20;

/// Longest chunk the oracle runs (the ROM's largest is 27 379 bytes).
pub const MAX_CHUNK_LEN: usize = 16 << 20;

/// Deepest nesting of function prototypes the gate reads (the undumper recurses once per level).
pub const MAX_PROTO_DEPTH: usize = 64;

/// Largest NEWTABLE array size hint (`fb2int(B)`) let through; the ROM's largest is 224.
pub const MAX_NEWTABLE_ARRAY: u64 = 1 << 24;

/// Lua 5.0 opcode names, by number (`lopcodes.h`).
pub const OPCODE_NAMES: [&str; 35] = [
    "MOVE",
    "LOADK",
    "LOADBOOL",
    "LOADNIL",
    "GETUPVAL",
    "GETGLOBAL",
    "GETTABLE",
    "SETGLOBAL",
    "SETUPVAL",
    "SETTABLE",
    "NEWTABLE",
    "SELF",
    "ADD",
    "SUB",
    "MUL",
    "DIV",
    "POW",
    "UNM",
    "NOT",
    "CONCAT",
    "JMP",
    "EQ",
    "LT",
    "LE",
    "TEST",
    "CALL",
    "TAILCALL",
    "RETURN",
    "FORLOOP",
    "TFORLOOP",
    "TFORPREP",
    "SETLIST",
    "SETLISTO",
    "CLOSE",
    "CLOSURE",
];

const OP_SETGLOBAL: u32 = 7;
const OP_NEWTABLE: u32 = 10;
const OP_JMP: u32 = 20;

/// Why an opcode is refused by the gate, if it is.
fn refused(op: u32) -> Option<&'static str> {
    Some(match op {
        16 => "POW calls the global `__pow`",
        19 => "CONCAT can build strings whose length wraps the game's 32-bit size",
        25 | 26 => "calls a function",
        28 => "FORLOOP loops",
        29 | 30 => "generic for calls a function and loops",
        32 => "SETLISTO needs an open call",
        _ => return None,
    })
}

/// The Lua signature, `ESC "Lua"` (`lua.h`).
const SIGNATURE: &[u8; 4] = b"\x1bLua";
/// Header bytes 6..14: sizes of int, size_t, Instruction, OP/A/B/C fields, lua_Number (`LoadHeader`).
const HEADER_SIZES: [u8; 8] = [4, 4, 4, 6, 8, 9, 9, 4];
/// `TEST_NUMBER` cut to the game's int `lua_Number` (`lundump.h`).
const TEST_NUMBER: i32 = 31_415_926;

/// What [`inspect`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    /// The game stops in `lua_load` before reading any function: not a binary chunk (the game's parser is a stub
    /// that fails), or a header `LoadHeader` rejects. Safe to run; it fails.
    StopsBeforeCode,
    /// A binary chunk the gate read completely: the game will check its code and may run it.
    Runs(ChunkSummary),
}

/// Facts the gate collected while reading a chunk (all prototypes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkSummary {
    /// Number of function prototypes, the main one included.
    pub prototypes: usize,
    /// Instructions per opcode, over all prototypes.
    pub opcode_counts: [u32; 35],
    /// The string constants SETGLOBAL names in the main function's code, in code order.
    pub main_setglobal_names: Vec<Vec<u8>>,
    /// Bytes after the main function (the game ignores them).
    pub trailing_bytes: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    swap: bool,
}

impl<'a> Reader<'a> {
    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], String> {
        let at = self.at;
        let end = at
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| format!("{what}: {n} bytes needed at {at:#x}, {} left", self.left()))?;
        self.at = end;
        Ok(&self.bytes[at..end])
    }

    fn byte(&mut self, what: &str) -> Result<u8, String> {
        Ok(self.take(1, what)?[0])
    }

    fn u32(&mut self, what: &str) -> Result<u32, String> {
        let b: [u8; 4] = self
            .take(4, what)?
            .try_into()
            .map_err(|_| format!("{what}: short read"))?;
        Ok(if self.swap {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    /// `LoadInt`: negative is an error in the game ("bad integer").
    fn int(&mut self, what: &str) -> Result<u32, String> {
        let v = self.u32(what)?;
        if v > i32::MAX as u32 {
            return Err(format!("{what}: negative int {}", v as i32));
        }
        Ok(v)
    }

    /// A count followed by `count` items of at least `item_bytes` bytes each: bounded by the bytes left, because
    /// the game allocates `count` items before reading them.
    fn count(&mut self, what: &str, item_bytes: usize) -> Result<usize, String> {
        let n = self.int(what)? as usize;
        if n.saturating_mul(item_bytes) > self.left() {
            return Err(format!(
                "{what}: count {n} needs at least {} bytes, {} left",
                n.saturating_mul(item_bytes),
                self.left()
            ));
        }
        Ok(n)
    }

    /// `LoadString`: a size (with the NUL) and the bytes; size 0 is NULL.
    fn string(&mut self, what: &str) -> Result<Option<&'a [u8]>, String> {
        let size = self.u32(what)? as usize;
        if size == 0 {
            return Ok(None);
        }
        let bytes = self.take(size, what)?;
        Ok(Some(&bytes[..size - 1]))
    }
}

/// Smallest possible prototype: source size, lineDefined, 4 bytes, and the six counts.
const MIN_PROTO_BYTES: usize = 4 + 4 + 4 + 6 * 4;

fn function(r: &mut Reader<'_>, depth: usize, summary: &mut ChunkSummary) -> Result<(), String> {
    if depth > MAX_PROTO_DEPTH {
        return Err(format!("prototypes nested deeper than {MAX_PROTO_DEPTH}"));
    }
    summary.prototypes += 1;
    let is_main = depth == 0;
    // A nested function's NULL source is replaced by its parent's; the main function has no parent
    // (`LoadChunk` passes NULL, `lundump.c:190,257`) and its source is printed by error paths.
    if r.string("source")?.is_none() && is_main {
        return Err("main function with a NULL source (the game would keep a null pointer)".into());
    }
    r.int("lineDefined")?;
    let nups = r.byte("nups")?;
    r.byte("numparams")?;
    r.byte("is_vararg")?;
    r.byte("maxstacksize")?;
    if is_main && nups != 0 {
        return Err(format!(
            "main function with {nups} upvalues: f_parser makes its closure with none"
        ));
    }
    let lines = r.count("line info", 4)?;
    r.take(lines * 4, "line info")?;
    let locals = r.count("local variables", 12)?;
    for i in 0..locals {
        if r.string("local name")?.is_none() {
            return Err(format!(
                "local variable {i} has a NULL name (luaF_getlocalname reads it with getstr)"
            ));
        }
        r.int("startpc")?;
        r.int("endpc")?;
    }
    let upvalues = r.count("upvalue names", 4)?;
    if upvalues != 0 && upvalues != usize::from(nups) {
        return Err(format!("{upvalues} upvalue names for {nups} upvalues"));
    }
    for i in 0..upvalues {
        if r.string("upvalue name")?.is_none() {
            return Err(format!(
                "upvalue {i} has a NULL name (lua_getupvalue reads it with getstr)"
            ));
        }
    }
    let nk = r.count("constants", 1)?;
    let mut strings: Vec<Option<&[u8]>> = Vec::with_capacity(nk);
    for _ in 0..nk {
        match r.byte("constant tag")? {
            0 => strings.push(None),
            3 => {
                r.take(4, "number constant")?;
                strings.push(None);
            }
            4 => match r.string("string constant")? {
                Some(s) => strings.push(Some(s)),
                None => return Err("NULL string constant (the game stores a null pointer)".into()),
            },
            tag => return Err(format!("constant tag {tag}")),
        }
    }
    let np = r.count("prototypes", MIN_PROTO_BYTES)?;
    for _ in 0..np {
        function(r, depth + 1, summary)?;
    }
    let ncode = r.count("code", 4)?;
    if ncode == 0 {
        return Err("no instructions (precheck reads the last one, code[-1])".into());
    }
    for pc in 0..ncode {
        let i = r.u32("instruction")?;
        let op = i & 0x3f;
        let name = OPCODE_NAMES
            .get(op as usize)
            .ok_or_else(|| format!("pc {pc}: opcode {op} >= 35"))?;
        summary.opcode_counts[op as usize] += 1;
        if let Some(why) = refused(op) {
            return Err(format!("pc {pc}: {name}: {why}"));
        }
        let bx = (i >> 6) & 0x3ffff;
        match op {
            OP_JMP if bx < 131_071 => {
                return Err(format!(
                    "pc {pc}: JMP backward (sBx {})",
                    bx as i32 - 131_071
                ));
            }
            OP_NEWTABLE => {
                let b = (i >> 15) & 0x1ff;
                let c = (i >> 6) & 0x1ff;
                // `fb2int(b) = (b & 7) << (b >> 3)` on a 32-bit int: a count ≥ 32 is undefined even when
                // `b & 7 == 0`.
                if b >> 3 >= 32 {
                    return Err(format!(
                        "pc {pc}: NEWTABLE B = {b}: fb2int shifts by {} (undefined in C)",
                        b >> 3
                    ));
                }
                // `setnodevector` computes `twoto(c) = 1 << c` before its `c > MAXBITS` check: undefined from 31.
                if c >= 31 {
                    return Err(format!(
                        "pc {pc}: NEWTABLE C = {c}: twoto shifts by {c} (undefined in C)"
                    ));
                }
                let size = u128::from(b & 7) << (b >> 3);
                if size > u128::from(MAX_NEWTABLE_ARRAY) {
                    return Err(format!("pc {pc}: NEWTABLE array size fb2int({b}) = {size}"));
                }
            }
            OP_SETGLOBAL if is_main => {
                if let Some(Some(s)) = strings.get(bx as usize) {
                    summary.main_setglobal_names.push(s.to_vec());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Reads a chunk as the game's undumper does and decides whether the oracle may run it (module docs).
///
/// `Err(OracleError::LuaRejected)` when it may not; otherwise what the game will do with it next.
pub fn inspect(chunk: &[u8]) -> Result<Gate, OracleError> {
    if chunk.len() > MAX_CHUNK_LEN {
        return Err(OracleError::LuaRejected(format!(
            "{} bytes, more than {MAX_CHUNK_LEN}",
            chunk.len()
        )));
    }
    // lua_load (lapi.c) undumps only if the first byte is ESC; otherwise the parser stub fails.
    if chunk.first() != Some(&SIGNATURE[0]) || chunk.len() < 18 {
        return Ok(Gate::StopsBeforeCode);
    }
    let swap = chunk[5] != 1;
    let test = <[u8; 4]>::try_from(&chunk[14..18]).map_or(0, |b| {
        if swap {
            i32::from_be_bytes(b)
        } else {
            i32::from_le_bytes(b)
        }
    });
    if chunk[..4] != SIGNATURE[..]
        || chunk[4] != 0x50
        || chunk[6..14] != HEADER_SIZES
        || test != TEST_NUMBER
    {
        return Ok(Gate::StopsBeforeCode);
    }
    let mut r = Reader {
        bytes: chunk,
        at: 18,
        swap,
    };
    let mut summary = ChunkSummary {
        prototypes: 0,
        opcode_counts: [0; 35],
        main_setglobal_names: Vec::new(),
        trailing_bytes: 0,
    };
    function(&mut r, 0, &mut summary).map_err(OracleError::LuaRejected)?;
    summary.trailing_bytes = r.left();
    Ok(Gate::Runs(summary))
}

/// A value as the game's Lua holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameValue {
    Nil,
    Boolean(bool),
    /// The raw `int` (fx32 for most fields).
    Number(i32),
    String(Vec<u8>),
    /// Index into [`GameGlobals::tables`].
    Table(usize),
    /// Any other type, by the game's `lua_typename`.
    Other(String),
}

/// What a chunk left in the game's globals, as walked with the game's `lua_next`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameGlobals {
    globals: Vec<(Vec<u8>, GameValue)>,
    tables: Vec<Vec<(GameValue, GameValue)>>,
    peak_memory: usize,
}

impl GameGlobals {
    /// The globals the chunk set (new keys, or keys whose value is no longer the libraries'), in the order
    /// `lua_next` gives them on the globals table.
    pub fn globals(&self) -> &[(Vec<u8>, GameValue)] {
        &self.globals
    }

    /// The value of a global the chunk set.
    pub fn global(&self, name: &[u8]) -> Option<&GameValue> {
        self.globals.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Every table reachable from those globals, each with its entries in the game's `lua_next` order. A table
    /// reached through several references is here once.
    pub fn tables(&self) -> &[Vec<(GameValue, GameValue)>] {
        &self.tables
    }

    /// The most memory the Lua state held at once while loading, running and walking, in bytes.
    pub fn peak_memory(&self) -> usize {
        self.peak_memory
    }

    /// The canonical dump (module docs).
    pub fn canonical_dump(&self) -> String {
        let mut order: Vec<&(Vec<u8>, GameValue)> = self.globals.iter().collect();
        order.sort_by(|a, b| a.0.cmp(&b.0));
        let mut ids = vec![0usize; self.tables.len()];
        let mut next_id = 1;
        let mut out = String::new();
        for (name, value) in order {
            escape_into(&mut out, name);
            out.push('=');
            self.write_value(&mut out, value, &mut ids, &mut next_id);
            out.push('\n');
        }
        out
    }

    /// Depth-first, key before value, without recursion (nesting depth is not bounded by the format).
    fn write_value(
        &self,
        out: &mut String,
        value: &GameValue,
        ids: &mut [usize],
        next_id: &mut usize,
    ) {
        enum Task<'v> {
            Value(&'v GameValue),
            Text(&'static str),
        }
        let mut stack = vec![Task::Value(value)];
        while let Some(task) = stack.pop() {
            let value = match task {
                Task::Text(t) => {
                    out.push_str(t);
                    continue;
                }
                Task::Value(v) => v,
            };
            match value {
                GameValue::Nil => out.push_str("nil"),
                GameValue::Boolean(b) => out.push_str(if *b { "true" } else { "false" }),
                GameValue::Number(n) => {
                    let _ = write!(out, "n:{n}");
                }
                GameValue::String(s) => {
                    out.push_str("s:\"");
                    escape_into(out, s);
                    out.push('"');
                }
                GameValue::Other(name) => {
                    out.push('?');
                    out.push_str(name);
                }
                GameValue::Table(index) => {
                    // Indices are checked when the walk is decoded.
                    let (Some(id), Some(entries)) = (ids.get_mut(*index), self.tables.get(*index))
                    else {
                        out.push_str("t?");
                        continue;
                    };
                    if *id != 0 {
                        let _ = write!(out, "t{id}");
                        continue;
                    }
                    *id = *next_id;
                    *next_id += 1;
                    let _ = write!(out, "t{id}{{");
                    stack.push(Task::Text("}"));
                    for (i, (k, v)) in entries.iter().enumerate().rev() {
                        stack.push(Task::Value(v));
                        stack.push(Task::Text("="));
                        stack.push(Task::Value(k));
                        if i > 0 {
                            stack.push(Task::Text(","));
                        }
                    }
                }
            }
        }
    }
}

/// The contract's escaping: bytes 0x20..=0x7E other than `"` and `\` as themselves, every other byte `\xHH`.
fn escape_into(out: &mut String, bytes: &[u8]) {
    for &b in bytes {
        if (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "\\x{b:02X}");
        }
    }
}

/// Decodes the glue's walk output (format in `cpp/lua_harness.c`). Unused without the game code but for its
/// unit test.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
fn decode_walk(bytes: &[u8], peak_memory: usize) -> Result<GameGlobals, String> {
    struct Cursor<'a> {
        b: &'a [u8],
        at: usize,
    }
    impl Cursor<'_> {
        fn take(&mut self, n: usize) -> Result<&[u8], String> {
            let end = self
                .at
                .checked_add(n)
                .filter(|&e| e <= self.b.len())
                .ok_or_else(|| format!("truncated at {:#x}", self.at))?;
            let s = &self.b[self.at..end];
            self.at = end;
            Ok(s)
        }
        fn u32(&mut self) -> Result<u32, String> {
            let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| "short".to_owned())?;
            Ok(u32::from_le_bytes(b))
        }
        fn value(&mut self, max_id: &mut usize) -> Result<GameValue, String> {
            let tag = self.take(1)?[0];
            Ok(match tag {
                b'z' => GameValue::Nil,
                b'b' => GameValue::Boolean(self.take(1)?[0] != 0),
                b'n' => GameValue::Number(self.u32()? as i32),
                b's' => {
                    let n = self.u32()? as usize;
                    GameValue::String(self.take(n)?.to_vec())
                }
                b't' => {
                    let id = self.u32()? as usize;
                    if id == 0 {
                        return Err("table id 0".into());
                    }
                    *max_id = (*max_id).max(id);
                    GameValue::Table(id - 1)
                }
                b'o' => {
                    let n = self.u32()? as usize;
                    GameValue::Other(String::from_utf8_lossy(self.take(n)?).into_owned())
                }
                other => return Err(format!("unknown value tag {other:#04x}")),
            })
        }
    }
    let mut c = Cursor { b: bytes, at: 0 };
    let mut max_id = 0usize;
    let count = c.u32()?;
    let mut globals = Vec::new();
    for _ in 0..count {
        let key = c.value(&mut max_id)?;
        let value = c.value(&mut max_id)?;
        match key {
            GameValue::String(name) => globals.push((name, value)),
            other => return Err(format!("a global's key is not a string: {other:?}")),
        }
    }
    let mut tables = Vec::new();
    while c.at < bytes.len() {
        let count = c.u32()?;
        let mut entries = Vec::new();
        for _ in 0..count {
            let key = c.value(&mut max_id)?;
            let value = c.value(&mut max_id)?;
            entries.push((key, value));
        }
        tables.push(entries);
    }
    if max_id != tables.len() {
        return Err(format!(
            "{} tables walked, but ids up to {max_id} were given",
            tables.len()
        ));
    }
    Ok(GameGlobals {
        globals,
        tables,
        peak_memory,
    })
}

#[cfg(tmds_oracle_game)]
static LUA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `chunk` in the game's Lua as the game runs a script, and returns what it left in the globals.
///
/// Errors: [`OracleError::NotBuilt`] without the decompilation, [`OracleError::LuaRejected`] from the gate
/// ([`inspect`]), and the game's own failures to load ([`OracleError::LuaLoad`]) or run
/// ([`OracleError::LuaRun`]) the chunk.
pub fn game_run(chunk: &[u8]) -> Result<GameGlobals, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        inspect(chunk)?;
        // One state at a time: the allocator budget and lmathlib.c's two statics are process-global.
        let _guard = LUA_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let run = crate::ffi::lua_run(chunk, MEMORY_LIMIT);
        match run.stage {
            0 => decode_walk(&run.out, run.peak_memory).map_err(OracleError::LuaWalk),
            1 => Err(OracleError::LuaOpen(run.message)),
            2 => Err(OracleError::LuaLoad {
                status: run.status,
                message: run.message,
            }),
            3 => Err(OracleError::LuaRun {
                status: run.status,
                message: run.message,
            }),
            _ => Err(OracleError::LuaWalk(run.message)),
        }
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = chunk;
        Err(OracleError::NotBuilt)
    }
}

/// [`game_run`], rendered as the canonical dump shared with `tmds_core::lua::canonical_dump`.
pub fn game_canonical_dump(chunk: &[u8]) -> Result<String, OracleError> {
    game_run(chunk).map(|g| g.canonical_dump())
}

/// The NitroSDK FX shims the game's Lua is linked with (`cpp/nitro_fx.c`), for checking them. These are ours,
/// not game code.
pub mod fx_shims {
    use crate::error::OracleError;

    /// `FX_Div(numer, denom)`.
    pub fn fx_div(numer: i32, denom: i32) -> Result<i32, OracleError> {
        #[cfg(tmds_oracle_game)]
        return Ok(crate::ffi::fx_div(numer, denom));
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = (numer, denom);
            Err(OracleError::NotBuilt)
        }
    }

    /// `FX_Inv(denom)`.
    pub fn fx_inv(denom: i32) -> Result<i32, OracleError> {
        #[cfg(tmds_oracle_game)]
        return Ok(crate::ffi::fx_inv(denom));
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = denom;
            Err(OracleError::NotBuilt)
        }
    }

    /// `FX_Sqrt(x)`.
    pub fn fx_sqrt(x: i32) -> Result<i32, OracleError> {
        #[cfg(tmds_oracle_game)]
        return Ok(crate::ffi::fx_sqrt(x));
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = x;
            Err(OracleError::NotBuilt)
        }
    }

    /// `FX_ModS32(a, b)`.
    pub fn fx_mod_s32(a: i32, b: i32) -> Result<i32, OracleError> {
        #[cfg(tmds_oracle_game)]
        return Ok(crate::ffi::fx_mod_s32(a, b));
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = (a, b);
            Err(OracleError::NotBuilt)
        }
    }

    /// `FX_SinCosTable_`: 4096 pairs `{sin, cos}` (fx16), as built by `build.rs`.
    pub fn fx_sin_cos_table() -> Result<&'static [i16], OracleError> {
        #[cfg(tmds_oracle_game)]
        return Ok(crate::ffi::fx_sin_cos_table());
        #[cfg(not(tmds_oracle_game))]
        Err(OracleError::NotBuilt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A main function with `constants` and `code` (our own bytes), in the ROM's shape.
    fn chunk(constants: &[u8], nk: u32, code: &[u32]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(SIGNATURE);
        b.extend_from_slice(&[0x50, 1]);
        b.extend_from_slice(&HEADER_SIZES);
        b.extend_from_slice(&TEST_NUMBER.to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes());
        b.extend_from_slice(b"=(none)\0");
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 4]);
        for _ in 0..3 {
            b.extend_from_slice(&0u32.to_le_bytes());
        }
        b.extend_from_slice(&nk.to_le_bytes());
        b.extend_from_slice(constants);
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&(code.len() as u32).to_le_bytes());
        for i in code {
            b.extend_from_slice(&i.to_le_bytes());
        }
        b
    }

    fn abx(op: u32, a: u32, bx: u32) -> u32 {
        op | (bx << 6) | (a << 24)
    }

    fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
        op | (c << 6) | (b << 15) | (a << 24)
    }

    const RETURN: u32 = 27 | (1 << 15);

    fn string_constant(s: &str) -> Vec<u8> {
        let mut b = vec![4];
        b.extend_from_slice(&(s.len() as u32 + 1).to_le_bytes());
        b.extend_from_slice(s.as_bytes());
        b.push(0);
        b
    }

    #[test]
    fn gate_reads_a_minimal_chunk() {
        let mut k = string_constant("x");
        k.extend_from_slice(&[3, 0, 0x10, 0, 0]);
        let c = chunk(&k, 2, &[abx(1, 0, 1), abx(OP_SETGLOBAL, 0, 0), RETURN]);
        let Ok(Gate::Runs(s)) = inspect(&c) else {
            panic!("not read: {:?}", inspect(&c));
        };
        assert_eq!(s.prototypes, 1);
        assert_eq!(s.main_setglobal_names, vec![b"x".to_vec()]);
        assert_eq!(s.opcode_counts[1], 1);
        assert_eq!(s.opcode_counts[27], 1);
        assert_eq!(s.trailing_bytes, 0);
    }

    #[test]
    fn gate_passes_chunks_the_game_stops_before_code() {
        assert_eq!(inspect(b"x = 1"), Ok(Gate::StopsBeforeCode));
        assert_eq!(inspect(b""), Ok(Gate::StopsBeforeCode));
        let good = chunk(&[], 0, &[RETURN]);
        assert_eq!(inspect(&good[..17]), Ok(Gate::StopsBeforeCode));
        for at in [1, 4, 6, 7, 8, 13, 14] {
            let mut bad = good.clone();
            bad[at] ^= 0x40;
            assert_eq!(inspect(&bad), Ok(Gate::StopsBeforeCode), "header byte {at}");
        }
    }

    #[test]
    fn gate_rejects_what_could_misbehave() {
        let rejected = |c: &[u8]| matches!(inspect(c), Err(OracleError::LuaRejected(_)));
        for op in [16, 19, 25, 26, 28, 29, 30, 32, 35, 63] {
            assert!(
                rejected(&chunk(&[], 0, &[abc(op, 0, 0, 0), RETURN])),
                "opcode {op}"
            );
        }
        // JMP back to itself.
        assert!(rejected(&chunk(
            &[],
            0,
            &[OP_JMP | ((131_071 - 1) << 6), RETURN]
        )));
        // A forward JMP is fine.
        assert!(!rejected(&chunk(
            &[],
            0,
            &[OP_JMP | (131_071 << 6), RETURN]
        )));
        // NEWTABLE with fb2int(B) > 2^24 (B = 0xc9: 1 << 25); B = 47 (224, the ROM's largest) is fine.
        assert!(rejected(&chunk(
            &[],
            0,
            &[abc(OP_NEWTABLE, 0, 0xc9, 0), RETURN]
        )));
        assert!(!rejected(&chunk(
            &[],
            0,
            &[abc(OP_NEWTABLE, 0, 47, 0), RETURN]
        )));
        // A code count larger than the bytes left.
        let mut c = chunk(&[], 0, &[RETURN]);
        let at = c.len() - 8;
        c[at..at + 4].copy_from_slice(&0x4000_0001u32.to_le_bytes());
        assert!(rejected(&c));
        // A negative count, a bad constant tag, a NULL string constant, truncation anywhere.
        let mut c = chunk(&[], 0, &[RETURN]);
        c[at..at + 4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(rejected(&c));
        assert!(rejected(&chunk(&[1, 0], 1, &[RETURN])));
        assert!(rejected(&chunk(&[4, 0, 0, 0, 0], 1, &[RETURN])));
        let good = chunk(&string_constant("abc"), 1, &[RETURN]);
        for len in 18..good.len() {
            assert!(rejected(&good[..len]), "truncated to {len}");
        }
        // Main function with upvalues.
        let mut c = chunk(&[], 0, &[RETURN]);
        c[18 + 4 + 8 + 4] = 1;
        assert!(rejected(&c));
    }

    /// One function's bytes: `source`, `nups`, local names, upvalue names, nested functions, `code`.
    fn function_bytes(
        source: Option<&[u8]>,
        nups: u8,
        locals: &[Option<&[u8]>],
        upvalues: &[Option<&[u8]>],
        children: &[Vec<u8>],
        code: &[u32],
    ) -> Vec<u8> {
        let put = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let put_str = |b: &mut Vec<u8>, s: Option<&[u8]>| match s {
            None => put(b, 0),
            Some(s) => {
                put(b, s.len() as u32 + 1);
                b.extend_from_slice(s);
                b.push(0);
            }
        };
        let mut b = Vec::new();
        put_str(&mut b, source);
        put(&mut b, 0);
        b.extend_from_slice(&[nups, 0, 0, 2]);
        put(&mut b, 0); // line info
        put(&mut b, locals.len() as u32);
        for &l in locals {
            put_str(&mut b, l);
            put(&mut b, 0);
            put(&mut b, 0);
        }
        put(&mut b, upvalues.len() as u32);
        for &u in upvalues {
            put_str(&mut b, u);
        }
        put(&mut b, 0); // constants
        put(&mut b, children.len() as u32);
        for c in children {
            b.extend_from_slice(c);
        }
        put(&mut b, code.len() as u32);
        for &i in code {
            put(&mut b, i);
        }
        b
    }

    fn with_header(main: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(SIGNATURE);
        b.extend_from_slice(&[0x50, 1]);
        b.extend_from_slice(&HEADER_SIZES);
        b.extend_from_slice(&TEST_NUMBER.to_le_bytes());
        b.extend_from_slice(main);
        b
    }

    #[test]
    fn gate_rejects_null_strings_empty_code_and_undefined_shifts() {
        let rejected = |c: &[u8]| matches!(inspect(c), Err(OracleError::LuaRejected(_)));
        let src: Option<&[u8]> = Some(b"=(test)");
        // The baseline passes: a named local, a nested function with a named upvalue and a NULL source
        // (inherited from the main function).
        let child = function_bytes(None, 1, &[], &[Some(b"u")], &[], &[RETURN]);
        let good = with_header(&function_bytes(
            src,
            0,
            &[Some(b"x")],
            &[],
            std::slice::from_ref(&child),
            &[RETURN],
        ));
        assert!(
            matches!(inspect(&good), Ok(Gate::Runs(_))),
            "{:?}",
            inspect(&good)
        );
        // Main function with a NULL source.
        assert!(rejected(&with_header(&function_bytes(
            None,
            0,
            &[],
            &[],
            &[],
            &[RETURN]
        ))));
        // A local variable with a NULL name.
        assert!(rejected(&with_header(&function_bytes(
            src,
            0,
            &[Some(b"x"), None],
            &[],
            &[],
            &[RETURN]
        ))));
        // An upvalue with a NULL name (in a nested function).
        let bad_child = function_bytes(None, 1, &[], &[None], &[], &[RETURN]);
        assert!(rejected(&with_header(&function_bytes(
            src,
            0,
            &[],
            &[],
            &[bad_child],
            &[RETURN]
        ))));
        // No instructions, in the main function or a nested one.
        assert!(rejected(&with_header(&function_bytes(
            src,
            0,
            &[],
            &[],
            &[],
            &[]
        ))));
        let empty_child = function_bytes(None, 0, &[], &[], &[], &[]);
        assert!(rejected(&with_header(&function_bytes(
            src,
            0,
            &[],
            &[],
            &[empty_child],
            &[RETURN]
        ))));
        // NEWTABLE: B >> 3 >= 32 even with fb2int(B) = 0 (B = 256), C >= 31; C = 30 and B = 255 >> 3 = 31 with
        // B & 7 = 0 (B = 248) are defined and pass.
        let newtable = |b: u32, c: u32| chunk(&[], 0, &[abc(OP_NEWTABLE, 0, b, c), RETURN]);
        assert!(rejected(&newtable(256, 0)));
        assert!(rejected(&newtable(0x1f8, 0)));
        assert!(rejected(&newtable(0, 31)));
        assert!(rejected(&newtable(0, 511)));
        assert!(!rejected(&newtable(248, 0)));
        assert!(!rejected(&newtable(0, 30)));
    }

    #[test]
    fn gate_reads_swapped_chunks() {
        let mut c = chunk(&[], 0, &[RETURN]);
        // Big-endian everywhere: rewrite as the game would read it with swap set.
        c[5] = 0;
        c[14..18].copy_from_slice(&TEST_NUMBER.to_be_bytes());
        c[18..22].copy_from_slice(&8u32.to_be_bytes());
        let n = c.len();
        c[n - 8..n - 4].copy_from_slice(&1u32.to_be_bytes());
        c[n - 4..].copy_from_slice(&RETURN.to_be_bytes());
        assert!(
            matches!(inspect(&c), Ok(Gate::Runs(_))),
            "{:?}",
            inspect(&c)
        );
    }

    #[test]
    fn canonical_dump_format() {
        let g = GameGlobals {
            globals: vec![
                (b"b".to_vec(), GameValue::Table(0)),
                (
                    b"a\"\\\x7f\xe9".to_vec(),
                    GameValue::String(b"x\"\\\n\xff ~".to_vec()),
                ),
                (b"c".to_vec(), GameValue::Table(0)),
                (b"d".to_vec(), GameValue::Boolean(true)),
                (b"e".to_vec(), GameValue::Other("function".into())),
            ],
            tables: vec![
                vec![
                    (GameValue::Number(0x1000), GameValue::Table(1)),
                    (GameValue::String(b"k".to_vec()), GameValue::Number(-5)),
                ],
                vec![(GameValue::Table(1), GameValue::Nil)],
                vec![],
            ],
            peak_memory: 0,
        };
        assert_eq!(
            g.canonical_dump(),
            "a\\x22\\x5C\\x7F\\xE9=s:\"x\\x22\\x5C\\x0A\\xFF ~\"\n\
             b=t1{n:4096=t2{t2=nil},s:\"k\"=n:-5}\n\
             c=t1\n\
             d=true\n\
             e=?function\n"
        );
        let empty = GameGlobals {
            globals: vec![],
            tables: vec![],
            peak_memory: 0,
        };
        assert_eq!(empty.canonical_dump(), "");
    }

    #[test]
    fn walk_output_is_checked() {
        // 1 global "t" = table 1; table 1 = {} ; then a dangling id.
        let mut ok = Vec::new();
        ok.extend_from_slice(&1u32.to_le_bytes());
        ok.extend_from_slice(b"s\x01\0\0\0t");
        ok.extend_from_slice(b"t\x01\0\0\0");
        ok.extend_from_slice(&0u32.to_le_bytes());
        let g = decode_walk(&ok, 0).unwrap();
        assert_eq!(g.canonical_dump(), "t=t1{}\n");
        assert!(decode_walk(&ok[..ok.len() - 1], 0).is_err());
        assert!(decode_walk(&ok[..ok.len() - 4], 0).is_err());
        let mut bad_key = Vec::new();
        bad_key.extend_from_slice(&1u32.to_le_bytes());
        bad_key.extend_from_slice(b"n\x00\x10\0\0z");
        assert!(decode_walk(&bad_key, 0).is_err());
    }

    #[cfg(not(tmds_oracle_game))]
    #[test]
    fn without_the_decompilation_nothing_runs() {
        assert_eq!(game_canonical_dump(b"x"), Err(OracleError::NotBuilt));
        assert_eq!(fx_shims::fx_div(1, 1), Err(OracleError::NotBuilt));
    }
}
