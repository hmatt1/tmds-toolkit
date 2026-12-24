//! Test-only reference checks against the game's own code.
//!
//! Two kinds of reference (see `docs/oracle.md`):
//!
//! - **Host-compiled game code.** `build.rs` compiles selected files of a local decompilation checkout
//!   (`TMDS_DECOMP_DIR`) for the host, against our own shim headers. [`GameIndex`] / [`game_find`] run the game's
//!   `PackedFileIndex::find` (`src/io/packed_file_index.cpp`) and [`game_normalize_path`] its `normalizePath`
//!   (`src/io/file_system.cpp`). The [`lua`] module runs Lua chunks in the game's patched Lua 5.0.2
//!   (`src/vendor/lua`) and dumps the globals they set. The [`g3d`] module runs NitroSystem g3d as the game
//!   ships it (`src/vendor/nns_g3d`: dictionaries, binding, material accessors, the game's NODEDESC, the texture
//!   matrix) on model files. The [`m3`] module runs the game's track-piece code (shapes, grids, rotation, role
//!   predicates, model offsets), its collision-mesh loader and its text table. The [`tracks`] module loads whole
//!   tracks with the game's own loader, placement, grid, trigger, start and scene code. The [`cars`] module runs the
//!   vehicle reader, the gearbox, the car's physics and visuals, recorded cars and the skin shop. The [`ghosts`] module
//!   reads and writes recordings and drives a race with one: triggers, laps, splits, the speedometer. The [`ui`] module lays
//!   texts out, shows screens and cells, and looks sounds up as the game does. The [`saves`] module writes and loads save
//!   chips; custom tracks are packed, unpacked and loaded in [`tracks`]. The [`sim`] module runs whole race updates, the [`cameras`] module the cameras of a race. Without the checkout nothing is compiled and every call returns [`OracleError::NotBuilt`]; [`game_code_built`] tells which case applies.
//! - **ROM code in an emulator** (cargo feature `unicorn`, off by default, GPL-2.0 dependency, test-only): the
//!   ROM's own ARM code for small leaf functions, see the `rom_arm` module, and the sound driver of its ARM7 program, see `rom_sound`.
//!
//! All `unsafe` lives in the private modules `ffi`, `ffi_sim` and `ffi_cameras` (and `rom_arm` and `rom_sound` have none: the emulator crate's API is safe).

pub mod cameras;
pub mod cars;
mod error;
mod ffi;
#[cfg(tmds_oracle_game)]
mod ffi_cameras;
#[cfg(tmds_oracle_game)]
mod ffi_sim;
pub mod g3d;
pub mod ghosts;
#[cfg(tmds_oracle_game)]
mod lock;
pub mod lua;
pub mod m3;
pub mod saves;
pub mod sim;
mod track_info;
pub mod tracks;
pub mod ui;
mod vfs_index;

#[cfg(feature = "unicorn")]
pub mod rom_arm;
#[cfg(feature = "unicorn")]
pub mod rom_sound;

pub use error::OracleError;
pub use vfs_index::{
    FIND_PATH_MAX, GameIndex, VfsCounts, game_find, game_normalize_path, validate_vfs_index,
};

/// Whether `build.rs` compiled the game sources (that is, `TMDS_DECOMP_DIR` was set at build time).
pub const fn game_code_built() -> bool {
    cfg!(tmds_oracle_game)
}
