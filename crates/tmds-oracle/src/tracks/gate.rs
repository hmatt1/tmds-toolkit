//! The track oracle's input gate: which files the game code may read, decided before any of it runs.
//!
//! The game trusts its data. Everything here follows what its readers would dereference, index or allocate and refuses
//! the file otherwise (it is then registered by name only, and a call that would open it is refused). The scripts are
//! first run in the game's Lua by the M1 reference ([`crate::lua::game_run`]), and the walk of their globals is what the
//! shape checks read: nothing here uses tmds-core. The gate decides nothing about results.
//!
//! - `Track` tables (`trackLoaderLoadTrack`): every value a table with a string `[1]` (the game `strncmp`s it); numbers
//!   where numbers are read; environment and time of day 0..2 (they index three-entry tables); at most 127 pieces
//!   (`RaceTrack::pieces`); rotation 0..3 (four-entry tables); cells whole and inside 0..19 (`raceTrackGetPieceAt` rounds,
//!   so 19.5 would index row 20).
//! - Tables `LuaRef::first` starts a walk on (`Track`, `tracks`, folders): not empty. It pops the key and the value that
//!   `lua_next` did not push, and leaves Lua's stack below its start (`PieceData`'s tables are counted first).
//! - `TrackPieceLayout` (`loadLayout`): folders and pieces of the shape `loadFolder` reads, no cycles, model names present.
//! - a puzzle's `-Layout` (`editorUiReadFolder`): the same, one folder without others in it, its slots below ten (`EditorFolder`'s arrays), a
//!   number for the stock.
//! - `PieceData` (`loadPieceData`): its four tables, ids of the layout's pieces (the game dereferences the lookup), and
//!   combo parts that exist and have no combo of their own (their pillars would recurse).
//! - `config/tracks`, the three progression tables: string keys, tables of numbers, indices inside the arrays, every index
//!   filled.
//! - `.hzc`: the loader's counts (as for M3), vertex indices, and the grid's lists (indices in range, no cycle).
//! - ghosts: the counts `loadFile` allocates from, multiplied in `u32` as the game does; a product that wraps is refused.
//! - packed tracks (`trackLoaderUnpack`, `raceTrackLoad`): exactly as many bytes as the pieces they count need; environment and time
//!   of day 0..2; and per run the environment, ids and cells (`TrackGame`). Where the fields lie is read here once more, by us.

use std::collections::{BTreeMap, BTreeSet};

use crate::lua::{GameGlobals, GameValue};

/// Folder levels and folder walks the layout check follows.
const MAX_FOLDER_DEPTH: usize = 16;
const MAX_FOLDER_WALKS: usize = 4096;

/// What a `Track` table holds, as far as the gates of a run need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TableSummary {
    /// The last `Environment` row's value, or 0 (`TrackInfo`'s default).
    pub environment: i32,
    pub ids: BTreeSet<i32>,
    pub pieces: usize,
}

/// A packed track, as far as the gates of a run need it.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub(super) struct PackedSummary {
    pub environment: i32,
    /// Id, and the largest of the cell's three numbers.
    pub pieces: Vec<(i32, i32)>,
}

/// See the module's documentation. Names no value but numbers of the format.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub(super) fn packed(b: &[u8]) -> Result<PackedSummary, String> {
    const HEADER_BITS: usize = 409;
    const PIECE_BITS: usize = 28;
    let bits = |at: usize, width: usize| -> i32 {
        (0..width).fold(0, |v, i| {
            let at = at + i;
            v | i32::from(b.get(at / 8).map_or(0, |x| x >> (at % 8) & 1)) << i
        })
    };
    if b.len() < HEADER_BITS.div_ceil(8) {
        return Err(format!("{} bytes, fewer than a header", b.len()));
    }
    let count = bits(402, 7) as usize;
    let needed = (HEADER_BITS + PIECE_BITS * count).div_ceil(8);
    if b.len() != needed {
        return Err(format!(
            "{} bytes for {count} pieces, which need {needed}",
            b.len()
        ));
    }
    let (environment, time_of_day) = (bits(209, 2), bits(211, 2));
    if environment > 2 || time_of_day > 2 {
        return Err(format!(
            "environment {environment}, time of day {time_of_day}"
        ));
    }
    let pieces = (0..count).map(|i| {
        let at = HEADER_BITS + PIECE_BITS * i;
        let cell = [10, 16, 22].map(|k| bits(at + k, 6));
        (bits(at, 8), cell.into_iter().max().unwrap_or(0))
    });
    Ok(PackedSummary {
        environment,
        pieces: pieces.collect(),
    })
}

pub(crate) type Entries = [(GameValue, GameValue)];

pub(crate) fn table<'g>(
    g: &'g GameGlobals,
    v: &GameValue,
    what: &str,
) -> Result<&'g Entries, String> {
    match v {
        GameValue::Table(i) => g
            .tables()
            .get(*i)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{what}: no table {i}")),
        other => Err(format!("{what} is {other:?}, not a table")),
    }
}

pub(crate) fn global<'g>(g: &'g GameGlobals, name: &str) -> Result<&'g Entries, String> {
    let v = g
        .global(name.as_bytes())
        .ok_or_else(|| format!("no global {name}"))?;
    table(g, v, name)
}

/// A table `LuaRef::first` can start on.
pub(crate) fn walked<'g>(entries: &'g Entries, what: &str) -> Result<&'g Entries, String> {
    if entries.is_empty() {
        Err(format!("{what} is empty"))
    } else {
        Ok(entries)
    }
}

/// Element `[i]` (1-based), nil when absent.
fn field(t: &Entries, i: i32) -> &GameValue {
    t.iter()
        .find(|(k, _)| *k == GameValue::Number(i << 12))
        .map_or(&GameValue::Nil, |(_, v)| v)
}

pub(crate) fn number(t: &Entries, i: i32, what: &str) -> Result<i32, String> {
    match field(t, i) {
        GameValue::Number(n) => Ok(*n),
        other => Err(format!("{what}: [{i}] is {other:?}, not a number")),
    }
}

pub(crate) fn string<'t>(t: &'t Entries, i: i32, what: &str) -> Result<&'t [u8], String> {
    match field(t, i) {
        GameValue::String(s) => Ok(s),
        other => Err(format!("{what}: [{i}] is {other:?}, not a string")),
    }
}

/// An id string the game reads with `strtod`: plain decimal or `0x` hex, 0..255.
fn id(s: &[u8], what: &str) -> Result<i32, String> {
    let text = std::str::from_utf8(s).unwrap_or("").trim_matches(' ');
    let parsed = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            i32::from_str_radix(hex, 16).ok()
        }
        None if text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok(),
        _ => None,
    };
    parsed
        .filter(|v| (0..=255).contains(v))
        .ok_or_else(|| format!("{what}: id {text:?} is not a plain number in 0..255"))
}

/// The loader's type test: `strncmp(type, name, n)`.
fn is_type(ty: &[u8], prefix: &str) -> bool {
    ty.starts_with(prefix.as_bytes())
}

pub(super) fn track(g: &GameGlobals) -> Result<TableSummary, String> {
    let mut out = TableSummary::default();
    for (r, (_, row)) in walked(global(g, "Track")?, "Track")?.iter().enumerate() {
        let what = format!("Track row {r}");
        let row = table(g, row, &what)?;
        let ty = string(row, 1, &what)?;
        if is_type(ty, "TrackPiece") {
            let n = |i| number(row, i, &what);
            let (piece, rotation) = (n(2)? >> 12, n(3)? >> 12);
            if !(0..=3).contains(&rotation) {
                return Err(format!("{what}: rotation {rotation}"));
            }
            for i in 4..=6 {
                let cell = n(i)?;
                if !(0..20 << 12).contains(&cell) || cell & 0xFFF != 0 {
                    return Err(format!(
                        "{what}: cell value {cell} / 4096 is not one of 0..19"
                    ));
                }
            }
            out.ids.insert(piece);
            out.pieces += 1;
            if out.pieces > 127 {
                return Err("more than 127 pieces".into());
            }
        } else if is_type(ty, "Environmen") {
            out.environment = number(row, 2, &what)? >> 12;
            if !(0..=2).contains(&out.environment) {
                return Err(format!("{what}: environment {}", out.environment));
            }
        } else if is_type(ty, "TimeOfDa") {
            let t = number(row, 2, &what)? >> 12;
            if !(0..=2).contains(&t) {
                return Err(format!("{what}: time of day {t}"));
            }
        } else if is_type(ty, "AuthorTi") || is_type(ty, "LapCount") {
            number(row, 2, &what)?;
        } else if is_type(ty, "AuthorNa") {
            string(row, 2, &what)?;
        }
    }
    Ok(out)
}

/// The piece ids `loadLayout` puts in the catalog.
pub(super) fn layout(g: &GameGlobals) -> Result<BTreeSet<i32>, String> {
    let mut ids = BTreeSet::new();
    let mut walks = 0;
    for name in ["TopFolder", "PillarList"] {
        folder(g, name.as_bytes(), 0, &mut walks, &mut ids)?;
    }
    Ok(ids)
}

/// The blocks to build with that `editorUiLoadLayout` reads in a puzzle.
pub(super) fn puzzle_layout(g: &GameGlobals) -> Result<(), String> {
    let what = "TopFolder";
    folder(g, what.as_bytes(), 0, &mut 0, &mut BTreeSet::new())?;
    for (_, entry) in walked(global(g, what)?, what)? {
        let entry = table(g, entry, what)?;
        table(g, field(entry, 2), what)?;
        let slot = number(entry, 1, what)? >> 12;
        if slot > 9 {
            return Err(format!("{what}: slot {slot}"));
        }
        number(entry, 3, what)?;
    }
    Ok(())
}

fn folder(
    g: &GameGlobals,
    name: &[u8],
    depth: usize,
    walks: &mut usize,
    ids: &mut BTreeSet<i32>,
) -> Result<(), String> {
    let what = format!("folder {:?}", String::from_utf8_lossy(name));
    *walks += 1;
    if depth > MAX_FOLDER_DEPTH || *walks > MAX_FOLDER_WALKS {
        return Err(format!(
            "{what}: folders nest too deep or repeat (a cycle?)"
        ));
    }
    let entries = match g.global(name) {
        None | Some(GameValue::Nil) => return Ok(()),
        Some(v) => walked(table(g, v, &what)?, &what)?,
    };
    for (_, entry) in entries {
        let entry = table(g, entry, &what)?;
        match field(entry, 2) {
            GameValue::String(sub) => folder(g, sub, depth + 1, walks, ids)?,
            GameValue::Table(_) => {
                let piece = table(g, field(entry, 2), &what)?;
                let piece_id = id(string(piece, 1, &what)?, &what)?;
                number(piece, 2, &what)?;
                // Up to two numbers may stand before the model names.
                let mut at = 3;
                for _ in 0..2 {
                    if matches!(field(piece, at), GameValue::Number(_)) {
                        at += 1;
                    }
                }
                let name1 = string(piece, at, &what)?;
                let has2 = piece.len() as i32 > at;
                let name2: &[u8] = if has2 {
                    string(piece, at + 1, &what)?
                } else {
                    b""
                };
                if name1.is_empty() && name2.is_empty() {
                    return Err(format!("{what}: piece {piece_id} has no model name"));
                }
                ids.insert(piece_id);
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn piece_data(g: &GameGlobals, ids: &BTreeSet<i32>) -> Result<(), String> {
    let known = |i: i32, what: &str| {
        if ids.contains(&i) {
            Ok(i)
        } else {
            Err(format!("{what}: piece {i} is not in the layout"))
        }
    };
    let mut combos = BTreeMap::new();
    for (_, e) in global(g, "PieceDataCombo")? {
        let what = "PieceDataCombo";
        let e = table(g, e, what)?;
        let piece = known(id(string(e, 1, what)?, what)?, what)?;
        combos.insert(piece, id(string(e, 2, what)?, what)?);
    }
    for (piece, base) in &combos {
        for k in 0..4 {
            let part = known((base + k) & 0xFF, "PieceDataCombo part")?;
            if combos.contains_key(&part) {
                return Err(format!("piece {piece}'s part {part} has parts of its own"));
            }
        }
    }
    for name in ["PieceDataStart", "PieceDataCheckpoint", "PieceDataFinish"] {
        for (_, e) in global(g, name)? {
            let e = table(g, e, name)?;
            known(id(string(e, 1, name)?, name)?, name)?;
            for i in 2..=10 {
                number(e, i, name)?;
            }
        }
    }
    Ok(())
}

pub(super) fn tracks_config(g: &GameGlobals) -> Result<(), String> {
    for (key, entry) in walked(global(g, "tracks")?, "tracks")? {
        let GameValue::String(name) = key else {
            return Err(format!("tracks: key {key:?}"));
        };
        let what = format!("tracks.{}", String::from_utf8_lossy(name));
        let entry = table(g, entry, &what)?;
        for i in 1..=26 {
            number(entry, i, &what)?;
        }
    }
    Ok(())
}

/// A progression table: `[1]` a string, numbers after it, the index field in 1..=`rows`, every index present.
pub(super) fn progression(
    g: &GameGlobals,
    name: &str,
    index_field: i32,
    fields: i32,
    rows: usize,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for (_, row) in global(g, name)? {
        let row = table(g, row, name)?;
        string(row, 1, name)?;
        for i in 2..=fields {
            number(row, i, name)?;
        }
        let index = number(row, index_field, name)? >> 12;
        if index < 1 || index as usize > rows {
            return Err(format!("{name}: index {index} is outside 1..={rows}"));
        }
        seen.insert(index);
    }
    if seen.len() != rows {
        return Err(format!("{name}: {} of {rows} indices", seen.len()));
    }
    Ok(())
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

pub(super) fn mesh(b: &[u8]) -> Result<(), String> {
    // Every count's bytes are in the file, and the grid's product and list are consistent. The value strings are not
    // parsed by this oracle.
    crate::m3::hzc::check_layout(b, &|_| Ok(()))?;
    let short = || "short file".to_owned();
    let head = |i: usize| u16_at(b, 2 * i).ok_or_else(short);
    if head(0)? != 0x010C {
        return Err("not a .hzc header".into());
    }
    let (n_verts, n_tris) = (head(1)?, usize::from(head(2)?));
    let tris = 8 + 12 * usize::from(n_verts);
    for i in 0..3 * n_tris {
        let v = u16_at(b, tris + 2 * i).ok_or_else(short)?;
        if v >= n_verts {
            return Err(format!("triangle {} uses vertex {v} of {n_verts}", i / 3));
        }
    }
    let at = tris + 6 * n_tris;
    let n_cells = u32_at(b, at).ok_or_else(short)? as usize;
    if n_cells == 0 {
        return Ok(());
    }
    let cells = at + 4;
    let links_at = cells + 2 * n_cells + 36;
    let n_links = u32_at(b, links_at).ok_or_else(short)? as usize;
    for c in 0..n_cells {
        let mut e = u16_at(b, cells + 2 * c).ok_or_else(short)?;
        let mut steps = 0;
        while e != 0xFFFF {
            let link = usize::from(e);
            if link >= n_links || steps >= n_links {
                return Err(format!("cell {c}: link {link} is out of range or repeats"));
            }
            steps += 1;
            let l = links_at + 4 + 4 * link;
            if usize::from(u16_at(b, l).ok_or_else(short)?) >= n_tris {
                return Err(format!("link {link} names a triangle past {n_tris}"));
            }
            e = u16_at(b, l + 2).ok_or_else(short)?;
        }
    }
    Ok(())
}

/// Largest `size` of a ghost's frame data let through (the game allocates it before reading).
const MAX_GHOST_DATA: u32 = 16 << 20;

/// A ghost recording: another version than 4 is not read further; version 4 must hold its header and `lapCount` x
/// `checkpointCount` times (a `u32` product in the game: refused when it wraps, or when four times it does). The frame data
/// may be shorter than `size`, as in two ROM files: the game reads what is there.
pub(crate) fn ghost(b: &[u8]) -> Result<(), String> {
    if u32_at(b, 0) != Some(4) {
        return Ok(());
    }
    let w = |i: usize| u32_at(b, 4 * i).ok_or_else(|| "short header".to_owned());
    let (size, laps, checkpoints) = (w(2)?, w(3)?, w(4)?);
    let times = laps
        .checked_mul(checkpoints)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| format!("{laps} laps x {checkpoints} checkpoints wraps 32 bits"))?;
    let need = 20 + u64::from(times);
    if need > b.len() as u64 {
        return Err(format!("needs {need} bytes, has {}", b.len()));
    }
    if size > MAX_GHOST_DATA {
        return Err(format!("{size} bytes of frame data"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn ghost_counts_use_u32_arithmetic() {
        assert!(ghost(&words(&[3, 0, u32::MAX, 9, 9])).is_ok());
        assert!(ghost(&words(&[4, 100])).is_err());
        assert!(ghost(&words(&[4, 100, 0, 0, 0])).is_ok());
        assert!(ghost(&words(&[4, 100, 4, 1, 2, 7, 8, 9])).is_ok());
        assert!(
            ghost(&words(&[4, 100, 5, 1, 2, 7, 8, 9])).is_ok(),
            "short data"
        );
        assert!(ghost(&words(&[4, 100, 0, 1, 2, 7])).is_err(), "short times");
        assert!(ghost(&words(&[4, 100, u32::MAX, 0, 0])).is_err());
        // 0x10000 x 0x10000 wraps to 0 in the game, which would then take &times[0] of an empty vector.
        assert!(ghost(&words(&[4, 100, 0, 0x1_0000, 0x1_0000])).is_err());
        // The product fits, its byte count wraps.
        assert!(ghost(&words(&[4, 100, 0, 0x8000, 0x8000])).is_err());
    }

    #[test]
    fn mesh_lists_are_bounded() {
        // One vertex, one triangle, a 1 x 1 x 1 grid with one link.
        let make = |vertex: u16, cell: u16, triangle: u16, next: u16| {
            let mut b: Vec<u8> = [0x010C_u16, 1, 1, 0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            b.extend(words(&[0; 3]));
            b.extend([vertex, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
            b.extend(words(&[1]));
            b.extend(cell.to_le_bytes());
            b.extend(words(&[1, 1, 1, 0, 0, 0, 1, 1, 1, 1]));
            b.extend([triangle, next].iter().flat_map(|v| v.to_le_bytes()));
            b
        };
        assert_eq!(mesh(&make(0, 0, 0, 0xFFFF)), Ok(()));
        assert!(mesh(&make(1, 0, 0, 0xFFFF)).is_err(), "vertex index");
        assert!(mesh(&make(0, 1, 0, 0xFFFF)).is_err(), "cell head");
        assert!(mesh(&make(0, 0, 1, 0xFFFF)).is_err(), "triangle index");
        assert!(mesh(&make(0, 0, 0, 0)).is_err(), "a list that loops");
        assert!(mesh(b"\0\0\0\0\0\0\0\0").is_err(), "another magic");
    }

    #[test]
    fn ids_are_plain_numbers() {
        assert_eq!(id(b"129", "x"), Ok(129));
        assert_eq!(id(b"0x81", "x"), Ok(129));
        for bad in [&b"256"[..], b"-1", b"1.5", b"", b"0x", b"nan"] {
            assert!(id(bad, "x").is_err(), "{bad:?}");
        }
    }
}
