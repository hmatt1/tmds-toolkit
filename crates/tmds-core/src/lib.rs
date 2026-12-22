//! TrackMania DS file formats: bytes to typed data. No I/O, no panics on bad input.
//!
//! - [`rom`]: identify the supported ROM by SHA-1, read its NDS header, NitroFS and overlay tables.
//! - [`vfs`]: the game's own file system (`vfs.dat`, `vfs.bin`, `vfs.zip`).
//! - [`lua`]: compiled Lua chunks (`.dcsc`, `.luac`): undump/dump, disassembler, restricted evaluator.
//! - [`nsbmd`]: NitroSystem models (`.nsbmd`): MDL0/TEX0, SBC, display lists, texels, texture binding.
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
pub mod vfs;
