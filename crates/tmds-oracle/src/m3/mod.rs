//! M3 references: the game's track-piece code, its collision-mesh loader and its text table, host-built from the
//! decompilation (see `docs/oracle.md`, "M3"):
//!
//! - [`pieces`]: `TrackPieceShape0..57` (constructors, `getGrid`, the `s_grid_*` data), `TrackPieceCatalog`'s
//!   constructor and `getShape`, `rotateShapeGrid`, the four `trackPieceIs*` predicates, the `s_off_*` tables and
//!   `trackPieceUpdateTransform` (`src/overlay2/ov002_track_piece_catalog.cpp`, `ov002_track_piece.cpp`).
//! - [`hzc`]: `CollisionMesh::load`, `loadMaterials`, `parseMaterialValues` (`src/collision/collision_mesh.cpp`),
//!   with the game's `NameId`/`NameTable` (`src/resources/name_tables.cpp`, `pooled_string_pool.cpp`).
//! - [`strings`]: `TextTable::loadTokens`, `textTableLoad`/`ReadPart`/`Unload`, `textNameHash`, `textTableFindId`,
//!   `textTableGetText` (`src/menus/text_table.cpp`).
//!
//! The game's code reads its files through an in-memory file table (`cpp/m3_fs.cpp`) that the Rust side fills; the
//! table, the piece catalog and the name tables are process-global, so every call holds one lock.

pub mod hzc;
pub mod pieces;
pub mod strings;

#[cfg(tmds_oracle_game)]
use std::marker::PhantomData;
use std::sync::{Mutex, MutexGuard};

#[cfg(tmds_oracle_game)]
use crate::error::OracleError;

#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
static LOCK: Mutex<()> = Mutex::new(());

#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The files the game code may open, registered in the glue's file table for as long as this lives (the glue
/// keeps pointers into the borrowed bytes; dropping it empties the table). Holds no lock itself: create it while
/// holding [`lock`].
#[cfg(tmds_oracle_game)]
struct Files<'a> {
    _bytes: PhantomData<&'a [u8]>,
}

#[cfg(tmds_oracle_game)]
impl<'a> Files<'a> {
    fn register(files: &[(&str, &'a [u8])]) -> Result<Self, OracleError> {
        crate::ffi::m3_fs_reset();
        // From here on, Drop resets the table, so no pointer outlives the borrow.
        let me = Self {
            _bytes: PhantomData,
        };
        for (path, data) in files {
            let c = std::ffi::CString::new(*path)
                .map_err(|_| OracleError::M3Input(format!("path {path:?} has a NUL byte")))?;
            crate::ffi::m3_fs_add(&c, data).ok_or_else(|| {
                OracleError::M3Input(format!("{path}: {} bytes is too large", data.len()))
            })?;
        }
        Ok(me)
    }
}

#[cfg(tmds_oracle_game)]
impl Drop for Files<'_> {
    fn drop(&mut self) {
        crate::ffi::m3_fs_reset();
    }
}

/// One read the game code made through the file table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Read {
    /// Index of the registered file (in the order given), −1 for a stream that did not open.
    pub file: i32,
    /// Position before the read.
    pub offset: i32,
    /// Bytes asked for.
    pub requested: i32,
    /// Bytes given.
    pub returned: i32,
}

#[cfg(tmds_oracle_game)]
fn reads() -> Vec<Read> {
    crate::ffi::m3_fs_reads()
        .into_iter()
        .map(|[file, offset, requested, returned]| Read {
            file,
            offset,
            requested,
            returned,
        })
        .collect()
}

/// Paths the game code opened (as it asked for them), with the registered file each found (−1 none).
#[cfg(tmds_oracle_game)]
fn opens() -> Vec<(Vec<u8>, i32)> {
    crate::ffi::m3_fs_opens()
}
