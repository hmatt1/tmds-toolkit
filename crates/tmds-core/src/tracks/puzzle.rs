//! The blocks that a puzzle gives to build with (`docs/formats/tracks.md` 1.4, `docs/studio/more-tracks.md` 3).

use super::{
    TrackError, TrackKind, TrackLibrary, TrackSource, evaluate_chunk, read, resolve_script,
};
use crate::lua::{Evaluated, TableId, Value};
use crate::pieces::{MAX_ENTRY_VISITS, MAX_FOLDER_DEPTH, lua_read::parse_id};
use crate::vfs::Vfs;

/// A block a puzzle gives the player, and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stock {
    pub id: u8,
    pub count: u8,
}

/// The blocks of a puzzle's `-Layout` chunk: its `TopFolder` walked depth first, in the order of the editor's bar, entries `{slot, block table or folder name,
/// stock}` (track-pieces.md 1.2). Entries with a negative slot or no stock are placeholders the bar never shows and are left out. The same block in two places
/// would be listed twice, as the editor keeps a stock per slot; none of the ROM's layouts has that.
///
/// # Errors
/// No `TopFolder`, a malformed entry, or more folders or entries than the limits.
pub fn puzzle_stock(ev: &Evaluated) -> Result<Vec<Stock>, String> {
    let folder = |name: &[u8]| -> Option<TableId> {
        match ev.global(name) {
            Some(Value::Table(t)) => Some(t),
            _ => None,
        }
    };
    let top = folder(b"TopFolder").ok_or("no TopFolder table")?;
    let mut out = Vec::new();
    let mut stack = vec![(ev.entries(top), 0usize)];
    let mut visits = 0usize;
    while let Some((it, depth)) = stack.last_mut() {
        let depth = *depth;
        let Some((_, v)) = it.next() else {
            stack.pop();
            continue;
        };
        visits += 1;
        if visits > MAX_ENTRY_VISITS {
            return Err(format!("more than {MAX_ENTRY_VISITS} entries"));
        }
        let Value::Table(entry) = v else {
            return Err(format!("a folder entry is a {}", v.type_name()));
        };
        let field = |i: i32| {
            ev.entries(entry)
                .find(|(k, _)| *k == Value::Number(i << 12))
                .map_or(Value::Nil, |(_, v)| v)
        };
        match field(2) {
            Value::String(name) => {
                if depth >= MAX_FOLDER_DEPTH {
                    return Err("folders nested too deeply".into());
                }
                if let Some(t) = folder(ev.str(name)) {
                    stack.push((ev.entries(t), depth + 1));
                }
            }
            Value::Table(piece) => {
                let id = ev
                    .entries(piece)
                    .find(|(k, _)| *k == Value::Number(1 << 12));
                let Some((_, Value::String(id))) = id else {
                    return Err("a block entry has no id".into());
                };
                let id = parse_id(ev.str(id))?;
                let id = u8::try_from(id).map_err(|_| format!("block id {id} is over 255"))?;
                let (Value::Number(slot), Value::Number(stock)) = (field(1), field(3)) else {
                    return Err(format!("block 0x{id:02x} has no slot or stock"));
                };
                if slot >> 12 >= 0 && stock >> 12 > 0 {
                    // The game keeps it in 8 bits.
                    let count = u8::try_from(stock >> 12);
                    let count =
                        count.map_err(|_| format!("block 0x{id:02x}: {} of it", stock >> 12))?;
                    out.push(Stock { id, count });
                }
            }
            other => return Err(format!("a folder entry holds a {}", other.type_name())),
        }
    }
    Ok(out)
}

impl TrackLibrary {
    /// What a puzzle gives to build with, out of its `-Layout` file. The blocks that stand there already are the track itself ([`TrackLibrary::load`]), and its
    /// goals are the track's medals.
    ///
    /// # Errors
    /// It is no puzzle, or its file cannot be read.
    pub fn puzzle_stock(
        &self,
        vfs: &Vfs<'_>,
        puzzle: &TrackSource,
    ) -> Result<Vec<Stock>, TrackError> {
        let name = TrackSource {
            kind: TrackKind::PuzzleLayout,
            ..*puzzle
        }
        .name();
        let schema = |reason: String| TrackError::Schema {
            path: name.clone(),
            at: "TopFolder".into(),
            reason,
        };
        if puzzle.kind != TrackKind::Puzzle {
            return Err(schema("only a puzzle gives blocks to build with".into()));
        }
        let path = resolve_script(vfs, &name).ok_or_else(|| TrackError::NotFound {
            tried: super::script_candidates(&name).join(", "),
            name: name.clone(),
        })?;
        let ev = evaluate_chunk(&path, &read(vfs, &path)?)?;
        puzzle_stock(&ev).map_err(schema)
    }
}
