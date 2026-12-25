//! One more block in an environment's catalogue: a row in the chunk `TrackPieceLayout` (`docs/formats/track-pieces.md` 1.2, 1.3).
//!
//! **No writer for Lua, only what is needed here:** the chunk stays as it is, and before its last `RETURN` come the instructions for
//! `Folder[slot + 1] = { slot, { "0x50", shape, cost, envCost, "name1", "name2" } }`.

use super::{EnvCatalog, FolderEntry};
use crate::lua::{Chunk, Constant, LuaError, OpCode};

/// The editor has room for so many in a folder.
const SLOTS: usize = 10;
/// The row's fields, and what is below them.
const REGISTERS: u8 = 10;

/// What the catalogue says about a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: u8,
    pub shape_id: i32,
    pub cost: u8,
    pub env_cost: u8,
    /// The model on the ground, and raised. An empty one is none.
    pub names: [String; 2],
}

/// The folder in which a block is, and the first free place in it. `None`: it is in none, or that is full.
pub fn free_slot(catalog: &EnvCatalog, id: u8) -> Option<(&str, u8)> {
    let mut all = catalog.folders.iter();
    let it = all.find(|f| f.entries.iter().any(|e| e.1 == FolderEntry::Piece { id }))?;
    let slot = it.entries.len();
    (slot < SLOTS).then_some((&it.name[..], slot as u8))
}

/// The chunk with this block at a free place of a folder.
///
/// # Errors
/// [`LuaError`]: it is not a chunk of the game.
pub fn with_row(chunk: &[u8], folder: &str, slot: u8, row: &Row) -> Result<Vec<u8>, LuaError> {
    let fields = [
        text(&format!("0x{:02x}", row.id)),
        number(row.shape_id),
        number(row.cost.into()),
        number(row.env_cost.into()),
        text(&row.names[0]),
        text(&row.names[1]),
    ];
    with_entry(
        chunk,
        folder,
        i32::from(slot) + 1,
        Some(number(slot.into())),
        &fields,
    )
}

/// The chunk `PieceData` with pillars for a block: four numbers from this one on, as `PieceDataCombo` has them. `count`: so many blocks have some already.
///
/// # Errors
/// [`LuaError`]: it is not a chunk of the game.
pub fn with_pillars(chunk: &[u8], count: usize, id: u8, first: u8) -> Result<Vec<u8>, LuaError> {
    let fields = [
        text(&format!("0x{id:02x}")),
        text(&format!("0x{first:02x}")),
    ];
    with_entry(chunk, "PieceDataCombo", count as i32 + 1, None, &fields)
}

fn number(n: i32) -> Constant {
    Constant::Number(n << 12)
}

fn text(s: &str) -> Constant {
    Constant::String(s.as_bytes().to_vec())
}

/// `Table[key] = { fields }`, or with something in front `Table[key] = { front, { fields } }`, at the end of a chunk.
fn with_entry(
    chunk: &[u8],
    table: &str,
    key: i32,
    front: Option<Constant>,
    fields: &[Constant],
) -> Result<Vec<u8>, LuaError> {
    let mut chunk = Chunk::parse(chunk)?;
    let main = &mut chunk.main;
    let mut code = Vec::new();
    // Register, and the wide or the two narrow fields behind it.
    let wide = |op: OpCode, a: usize, bx: usize| {
        u32::from(op.number()) | (bx as u32) << 6 | (a as u32) << 24
    };
    let narrow = |op, a, b: usize, c: usize| wide(op, a, b << 9 | c);
    let mut k = |c: Constant| {
        let there = main.constants.iter().position(|o| *o == c);
        there.unwrap_or_else(|| {
            main.constants.push(c);
            main.constants.len() - 1
        })
    };
    code.push(wide(OpCode::GetGlobal, 0, k(text(table))));
    // The entry is in register 1, and its fields behind that; or a second table with them is.
    let at = if let Some(front) = &front {
        code.push(narrow(OpCode::NewTable, 1, 2, 0));
        code.push(wide(OpCode::LoadK, 2, k(front.clone())));
        3
    } else {
        1
    };
    code.push(narrow(OpCode::NewTable, at, fields.len(), 0));
    for (i, field) in fields.iter().enumerate() {
        code.push(wide(OpCode::LoadK, at + 1 + i, k(field.clone())));
    }
    code.push(wide(OpCode::SetList, at, fields.len() - 1));
    if front.is_some() {
        code.push(wide(OpCode::SetList, 1, 1));
    }
    code.push(wide(OpCode::LoadK, 2, k(number(key))));
    code.push(narrow(OpCode::SetTable, 0, 2, 1));
    main.max_stack_size = main.max_stack_size.max(REGISTERS);
    let end = main.code.len() - 1;
    if !main.line_info.is_empty() {
        let line = main.line_info[end];
        main.line_info.splice(end..end, code.iter().map(|_| line));
    }
    main.code.splice(end..end, code);
    chunk.validate()?;
    Ok(chunk.to_bytes())
}
