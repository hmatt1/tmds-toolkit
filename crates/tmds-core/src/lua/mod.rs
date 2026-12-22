//! Compiled Lua 5.0 chunks as the game runs them (`.dcsc`, `.luac`). Spec: `docs/formats/lua-chunk.md`.
//!
//! - [`Chunk::parse`] / [`Chunk::to_bytes`]: undump and dump, byte-exact, with the code check (§2).
//! - [`Chunk::disassemble`]: one instruction per line, constants inlined.
//! - [`evaluate`]: runs the main function with the census' 8 opcodes (§4.2) over tables laid out exactly like
//!   the game's `ltable.c` (§5), so [`Evaluated::entries`] yields the game's `lua_next` order.
//! - [`canonical_dump`]: the text form shared with the oracle (`docs/oracle.md`).
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), tmds_core::lua::LuaError> {
//! let chunk = tmds_core::lua::Chunk::parse(bytes)?;
//! let ev = tmds_core::lua::evaluate(&chunk)?;
//! for (name, value) in ev.globals() {
//!     println!("{} = {:?}", String::from_utf8_lossy(name), value);
//! }
//! # Ok(()) }
//! ```

mod chunk;
mod disasm;
mod dump;
mod eval;
mod opcode;
mod table;

pub use chunk::{Chunk, Constant, HEADER, LocVar, MAX_PROTO_DEPTH, Proto};
pub use disasm::{
    MAX_DISASM_BYTES, constant_text, disassemble_proto, header_lines, instruction_line,
};
pub use dump::{
    DISPLAY_PREFIX, canonical_dump_evaluated, display_name, display_name_short, escape_bytes_into,
    first_reach_order, fx32_decimal, latin1, quote_display, quote_display_short,
};
pub use eval::{
    EvalStats, Evaluated, MAX_ARRAY_HINT, MAX_LOG_NODES_HINT, MAX_OUTPUT_BYTES, MAX_STEPS,
    MAX_STRING_LEN, MAX_TABLES, MAX_TOTAL_CELLS, MAX_TOTAL_STRING_BYTES, MAX_WORK, WHITELIST,
    evaluate,
};
pub use opcode::{
    Format, Instruction, LFIELDS_PER_FLUSH, MAXARG_SBX, MAXSTACK, NUM_OPCODES, OpCode, OpMode,
    fb2int,
};
pub use table::{MAXBITS, StrId, Table, TableId, TableStats, Value, string_hash};

/// Errors from parsing, checking or evaluating a chunk.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LuaError {
    #[error("unexpected end of chunk at byte {offset} reading {what}")]
    UnexpectedEof { offset: usize, what: &'static str },
    #[error("bad header: byte {offset} is {found:#04x}, expected {expected:#04x}")]
    BadHeader {
        offset: usize,
        found: u8,
        expected: u8,
    },
    #[error("bad integer {value} at byte {offset} ({what})")]
    BadInteger {
        offset: usize,
        value: i32,
        what: &'static str,
    },
    #[error("{what} {count} at byte {offset} does not fit the {left} bytes left")]
    CountTooLarge {
        offset: usize,
        what: &'static str,
        count: usize,
        left: usize,
    },
    #[error("bad constant type {tag} at byte {offset}")]
    BadConstantType { offset: usize, tag: u8 },
    #[error("{what} at byte {offset} is a NULL string")]
    NullString { offset: usize, what: &'static str },
    #[error("{what} at byte {offset} does not end in NUL")]
    StringNotTerminated { offset: usize, what: &'static str },
    #[error("upvalue name count {count} is neither 0 nor nups {nups}")]
    BadUpvalueCount { count: usize, nups: u8 },
    #[error("prototypes nest deeper than {limit}")]
    TooDeep { limit: usize },
    #[error("{count} trailing bytes at byte {offset} after the main function")]
    TrailingBytes { offset: usize, count: usize },
    #[error("bad code in {function}{}: {reason}", pc.map(|p| format!(" at pc {p}")).unwrap_or_default())]
    BadCode {
        function: String,
        pc: Option<usize>,
        reason: String,
    },
    #[error("main function not supported: {0}")]
    UnsupportedMain(&'static str),
    #[error("pc {pc}: opcode {name} is outside the evaluator's whitelist")]
    UnsupportedOpcode { pc: usize, name: &'static str },
    #[error("pc {pc}: {reason}")]
    Runtime { pc: usize, reason: String },
    #[error("evaluation limit exceeded: more than {limit} {what}")]
    LimitExceeded { what: &'static str, limit: usize },
}

impl Chunk {
    /// The disassembly of the main function and its nested functions (at most about [`MAX_DISASM_BYTES`], then
    /// an explicit truncation line; see [`disassemble_proto`]).
    pub fn disassemble(&self) -> String {
        disassemble_proto(&self.main)
    }
}

/// The canonical dump of what `chunk_bytes` leaves in its globals (shared contract with the oracle):
/// one `name=value` line per global the chunk set (SETGLOBAL targets), sorted by name bytes; values `nil`,
/// `true`/`false`, `n:<raw i32>`, `s:"<escaped>"`, tables `t<id>{k=v,...}` in `lua_next` order on first reach
/// and `t<id>` afterwards. Fails with [`LuaError::LimitExceeded`] rather than produce more than
/// [`MAX_OUTPUT_BYTES`].
pub fn canonical_dump(chunk_bytes: &[u8]) -> Result<String, LuaError> {
    let chunk = Chunk::parse(chunk_bytes)?;
    let ev = evaluate(&chunk)?;
    Ok(canonical_dump_evaluated(&ev))
}
