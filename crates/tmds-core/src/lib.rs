//! TrackMania DS file formats: bytes to typed data. No I/O, no panics on bad input.
//!
//! - [`rom`]: identify the supported ROM by SHA-1, read its NDS header, NitroFS and overlay tables.
//! - [`vfs`]: the game's own file system (`vfs.dat`, `vfs.bin`, `vfs.zip`).
//! - [`lua`]: compiled Lua chunks (`.dcsc`, `.luac`): undump/dump, disassembler, restricted evaluator.
//! - [`nsbmd`]: NitroSystem models (`.nsbmd`): MDL0/TEX0, SBC, display lists, texels, texture binding.
//! - [`hzc`]: collision meshes (`.hzc`): vertices, triangles, grid, surfaces, materials.
//! - [`strings`]: the game's texts (`tokens.dat`, `.str`): name lookup, parts, languages.
//! - [`arm`]: a tiny fail-closed ARM interpreter that runs overlay 2's table-building functions.
//! - [`pieces`]: track pieces: catalog, footprint shapes, roles, model/collision names, shop, triggers.
//! - [`tracks`]: built-in tracks: sources, `Track` tables, placement, scene, start, checkpoints, medals.
//! - [`custom`]: custom tracks in their packed form: decoding, placing, what they lack for a race to the end.
//! - [`build`]: building tracks: the blocks in the editor's order, where one can stand and what it replaces.
//! - [`blocks`]: blocks of one's own: what is driven on, checked and written in the game's form.
//! - [`game_copy`]: a copy of the game with some of its files replaced, and the difference as a patch.
//! - [`plain_zip`]: the zip files that we write ourselves: a block, an exported library.
//! - [`names`]: what a name may be in our own files.
//! - [`gbx`]: tracks of other TrackMania games (`.Challenge.Gbx`), read as far as their blocks.
//! - [`nations`]: which block of Nations Forever becomes which one here, and how much of a track that makes.
//! - [`save`]: save files, read-only: recognising and checking one, its 60 track slots.
//! - [`cars`]: cars and skins: models, vehicle parameters, assembly, rest pose, skin shop, viewer screens.
//! - [`ghosts`]: recorded drives (`Ghosts/**/*.bin`): decoding with a validity check, poses, splits, speed, skins.
//! - [`graphics2d`]: menu backgrounds, sprites, icons and fonts: decoding, composing, a catalogue, text layout.
//! - [`hud`]: a table of the race display that is in the game's program.
//! - [`sound`]: the sound effects of `sound_data.sdat` as PCM, with names and what the game does with them.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let data = vfs.read_path("Scripts/config/vehicles.luac")?;
//! # let _ = data; Ok(()) }
//! ```

mod bytes;
pub mod lua;
pub mod nsbmd;
pub mod rom;
mod version;
pub mod vfs;
// W-data (M3): collision meshes (`.hzc`) and the game's texts (`tokens.dat`, `.str`).
pub mod hzc;
pub mod strings;
// W-pieces (M3): a fail-closed ARM interpreter for overlay 2's code tables, and the track-piece catalog.
pub mod arm;
pub mod pieces;
// W-core (M4): built-in tracks: sources, the `Track` table, placement, scene, start, checkpoints, medals.
pub mod tracks;
// C-core (M5): cars and skins.
pub mod cars;
// G-core (M6): ghosts.
pub mod ghosts;
// A-core (M7): 2D graphics and sound effects.
pub mod graphics2d;
pub mod hud;
pub mod sound;
// S-core (M8): custom tracks and the save files that hold them.
pub mod blocks;
pub mod custom;
pub mod game_copy;
pub mod gbx;
pub mod names;
pub mod nations;
pub mod plain_zip;
pub mod save;
// B-core (M21): building tracks.
pub mod build;

pub use version::version;
