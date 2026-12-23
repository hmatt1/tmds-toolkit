//! 2D graphics: menu backgrounds, sprites, icons and fonts. Spec: `docs/formats/graphics-2d.md`.
//!
//! - [`Characters`], [`Palette`], [`Screen`], [`CellBank`], [`Animations`]: the five file types, decoded strictly: a
//!   byte that belongs to no field is an error (2).
//! - [`compose_screen`], [`compose_cell`], [`compose_sheet`], [`compose_tiles`]: files to RGBA pixels as the DS shows
//!   them (2.3-2.6). A transparent pixel is `[0, 0, 0, 0]`; what lies behind it is the caller's choice
//!   ([`Image::over`], [`Image::over_checkerboard`]).
//! - [`images`], [`ImageEntry`], [`Artwork`]: the catalogue: which files make a picture, in which colours, and how
//!   sure that is ([`Certainty`]) (3). [`palettes`] lists every palette for a chooser, [`menus`] the menu screens in
//!   pairs.
//! - [`BlockIcons`]: the editor's small picture of a track piece (3.5).
//! - [`FontSet`], [`Font`], [`compose_text`]: the game's text layout (5).
//!
//! Nothing here keeps files in memory: the catalogue is a list of names, [`ImageEntry::load`] reads one picture's files
//! (at most a few hundred KiB) and composing makes one image.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::graphics2d::{images, load_palette};
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! for entry in images() {
//!     let art = entry.load(&rom, &vfs)?;
//!     let palette = load_palette(&rom, &vfs, &entry.palettes[0].source, art.depth())?;
//!     let image = art.compose(&palette)?;
//!     println!("{}: {} x {}", entry.title, image.width(), image.height());
//! }
//! # Ok(()) }
//! ```

mod anim;
mod blocks;
mod catalog;
mod cells;
mod chars;
mod compose;
mod container;
mod font;
mod names;
mod palette;
mod screen;

pub use anim::{Animations, Frame, PlayMode, Sequence};
pub use blocks::{BlockIcons, block_icon_cell, block_icon_image};
pub use catalog::{
    Artwork, Certainty, FileMatch, FileRef, Group, ImageEntry, ImageKind, MenuScreens,
    PaletteEntry, PaletteMatch, PaletteSource, Store, Usage, image_files, images, load_palette,
    menus, missing_files, palettes,
};
pub use cells::{Bounds, Cell, CellBank, MAX_CELL_OBJS, Obj};
pub use chars::{Characters, Depth, TILE_SIZE};
pub use compose::{
    CellImage, Image, MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE, MAX_OBJ_PIXELS, Sheet, SheetCell,
    compose_cell, compose_screen, compose_sheet, compose_text, compose_tiles,
};
pub use font::{
    EncodedText, FONT_NAMES, FONTS_PATH, Font, FontSet, HAlign, MAX_GLYPHS, MAX_TEXT_BYTES,
    NO_WRAP, PlacedGlyph, TextBox, TextLayout, VAlign, encode_latin1,
};
pub use palette::{COLOURS, Palette, widen};
pub use screen::{MAX_SCREEN_TILES, Screen, ScreenEntry};

use crate::lua::LuaError;
use crate::vfs::VfsError;

/// Errors from reading or drawing 2D graphics.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Graphics2dError {
    #[error("{what}: {len} bytes at {offset:#x} are past the end of its {size} bytes")]
    OutOfBounds {
        what: &'static str,
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("{what} is {found:#x}, expected {expected:#x}")]
    Unexpected {
        what: &'static str,
        found: u64,
        expected: u64,
    },
    #[error("{what}: {found} is more than the limit {limit}")]
    Limit {
        what: &'static str,
        found: u64,
        limit: u64,
    },
    #[error("{what}: the blocks are {found}, expected {expected}")]
    Blocks {
        what: &'static str,
        found: String,
        expected: &'static str,
    },
    #[error("{what}: {len} bytes at {offset:#x} belong to no field")]
    Unaccounted {
        what: &'static str,
        offset: usize,
        len: usize,
    },
    #[error("tile {tile} does not exist: there are {count}")]
    Tile { tile: usize, count: usize },
    #[error("cell {cell} does not exist: there are {count}")]
    Cell { cell: usize, count: usize },
    #[error("cell {cell}, OBJ {obj}: {reason}")]
    Obj {
        cell: usize,
        obj: usize,
        reason: &'static str,
    },
    #[error("cell {cell} needs {needed} bytes of tiles, there are {size}")]
    CellTiles {
        cell: usize,
        needed: usize,
        size: usize,
    },
    #[error("{what}: the depth differs from the tiles' depth")]
    DepthMismatch { what: &'static str },
    #[error("the image would be {width} x {height} pixels (limit {MAX_IMAGE_PIXELS} in all)")]
    ImageTooLarge { width: u64, height: u64 },
    #[error("the image would be {width} x {height} pixels (limit {MAX_IMAGE_SIDE} a side)")]
    ImageTooLong { width: u64, height: u64 },
    #[error("the text is {len} bytes long (limit {MAX_TEXT_BYTES})")]
    TextTooLong { len: usize },
    #[error("{font}: {reason}")]
    Font { font: String, reason: String },
    #[error("the picture is not made of sprites")]
    NotSprites,
    #[error("{path}: {source}")]
    File {
        path: String,
        #[source]
        source: Box<Graphics2dError>,
    },
    #[error("{path}: {source}")]
    Vfs {
        path: String,
        #[source]
        source: VfsError,
    },
    #[error("{path}: {source}")]
    Lua {
        path: String,
        #[source]
        source: LuaError,
    },
    #[error("{path} is not in the ROM's file system")]
    MissingRomFile { path: String },
}

impl Graphics2dError {
    /// The same error with the file it is about.
    pub(crate) fn in_file(self, path: &str) -> Self {
        Self::File {
            path: path.to_owned(),
            source: Box::new(self),
        }
    }
}
