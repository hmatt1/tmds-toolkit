//! Characters: the 8 x 8 tiles of an `.NCGR` file (`docs/formats/graphics-2d.md` 2.2).

use super::Graphics2dError;
use super::container::{Reader, all_used, blocks, expect, wrong_blocks};
use crate::bytes;

/// Tiles are 8 x 8 pixels.
pub const TILE_SIZE: usize = 8;

/// Bits per pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Depth {
    /// An index 0-15 into one of 16 rows of 16 colours.
    Four,
    /// An index 0-255 into all 256 colours.
    Eight,
}

impl Depth {
    pub fn bits(self) -> u8 {
        match self {
            Self::Four => 4,
            Self::Eight => 8,
        }
    }

    /// Bytes of one tile.
    pub fn tile_bytes(self) -> usize {
        match self {
            Self::Four => 32,
            Self::Eight => 64,
        }
    }

    /// The file's code: 3 or 4.
    pub(super) fn from_code(what: &'static str, code: u32) -> Result<Self, Graphics2dError> {
        match code {
            3 => Ok(Self::Four),
            4 => Ok(Self::Eight),
            _ => Err(Graphics2dError::Unexpected {
                what,
                found: code.into(),
                expected: 4,
            }),
        }
    }
}

/// The tiles of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Characters {
    depth: Depth,
    size_tiles: Option<(u16, u16)>,
    mapping_mode: u32,
    data: Vec<u8>,
}

/// Width and height of a sprite's file: no fixed shape.
const NO_SHAPE: u16 = 0xFFFF;
const DATA_OFFSET: u32 = 24;

impl Characters {
    /// Parses an `.NCGR` file.
    pub fn parse(file: &[u8]) -> Result<Self, Graphics2dError> {
        let what = ".NCGR";
        let found = blocks(file, what, *b"RGCN", 0x0101)?;
        let (chars, position) = match found.as_slice() {
            [(b"RAHC", c)] => (*c, None),
            [(b"RAHC", c), (b"SOPC", p)] => (*c, Some(*p)),
            _ => return Err(wrong_blocks(what, &found, "RAHC or RAHC SOPC")),
        };
        let r = Reader {
            what: "CHAR",
            data: chars,
        };
        let (height, width) = (r.u16(0)?, r.u16(2)?);
        let depth = Depth::from_code("pixel format", r.u32(4)?)?;
        let mapping_mode = r.u32(8)?;
        let kind = r.u32(12)?;
        let size = bytes::usize_from(r.u32(16)?);
        expect("character data offset", r.u32(20)?, DATA_OFFSET)?;
        let data = r.slice(DATA_OFFSET as usize, size)?;
        all_used("CHAR", DATA_OFFSET as usize + size, chars.len())?;
        let size_tiles = if (height, width) == (NO_SHAPE, NO_SHAPE) {
            // A sprite's: tiles are copied to video memory cell by cell.
            expect("character kind", kind, 0x100)?;
            if position.is_some() {
                return Err(wrong_blocks(what, &found, "RAHC (a sprite's)"));
            }
            None
        } else {
            expect("character kind", kind, 0)?;
            expect("OBJ mapping mode", mapping_mode, 0)?;
            // In 64 bits: the shape alone can say 2^38 bytes.
            let bytes = u64::from(height) * u64::from(width) * depth.tile_bytes() as u64;
            expect("character data size", size as u64, bytes)?;
            // The game fetches this block and never uses it: it repeats the size.
            let p = Reader {
                what: "CPOS",
                data: position.ok_or_else(|| wrong_blocks(what, &found, "RAHC SOPC"))?,
            };
            for (i, (name, want)) in [
                ("CPOS x", 0),
                ("CPOS y", 0),
                ("CPOS width", width),
                ("CPOS height", height),
            ]
            .into_iter()
            .enumerate()
            {
                expect(name, p.u16(2 * i)?, want)?;
            }
            all_used("CPOS", 8, p.data.len())?;
            Some((width, height))
        };
        Self::check_whole_tiles(depth, size)?;
        Ok(Self {
            depth,
            size_tiles,
            mapping_mode,
            data: data.to_vec(),
        })
    }

    /// Tiles without a file header (`download.char`, the banner icon), `width_tiles` in a row.
    pub fn from_raw(depth: Depth, data: &[u8], width_tiles: u16) -> Result<Self, Graphics2dError> {
        Self::check_whole_tiles(depth, data.len())?;
        let tiles = data.len() / depth.tile_bytes();
        let width = usize::from(width_tiles);
        if width == 0 || !tiles.is_multiple_of(width) {
            return Err(Graphics2dError::Unexpected {
                what: "tiles in the last row",
                found: tiles.checked_rem(width).unwrap_or(0) as u64,
                expected: width as u64,
            });
        }
        let height = u16::try_from(tiles / width)
            .map_err(|_| super::container::limit("tile rows", (tiles / width) as u64, u16::MAX))?;
        Ok(Self {
            depth,
            size_tiles: Some((width_tiles, height)),
            mapping_mode: 0,
            data: data.to_vec(),
        })
    }

    fn check_whole_tiles(depth: Depth, size: usize) -> Result<(), Graphics2dError> {
        expect(
            "bytes after the last whole tile",
            (size % depth.tile_bytes()) as u64,
            0,
        )
    }

    pub fn depth(&self) -> Depth {
        self.depth
    }

    /// Width and height in tiles. `None` for sprites, whose cells say what goes where.
    pub fn size_tiles(&self) -> Option<(u16, u16)> {
        self.size_tiles
    }

    /// The file's OBJ mapping mode (2.6). The cells' own unit is what counts ([`super::CellBank::tile_unit_bytes`]).
    pub fn mapping_mode(&self) -> u32 {
        self.mapping_mode
    }

    pub fn tile_count(&self) -> usize {
        self.data.len() / self.depth.tile_bytes()
    }

    /// All tiles, one after the other.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The bytes of tile `i`.
    pub fn tile(&self, i: usize) -> Result<&[u8], Graphics2dError> {
        let size = self.depth.tile_bytes();
        i.checked_mul(size)
            .and_then(|at| bytes::slice(&self.data, at, size))
            .ok_or(Graphics2dError::Tile {
                tile: i,
                count: self.tile_count(),
            })
    }
}

/// The colour index at (x, y) of a tile's bytes, 0 past the end. In a 4-bit tile the left pixel is the low nibble.
pub(super) fn pixel(tile: &[u8], depth: Depth, x: usize, y: usize) -> u8 {
    let i = y * TILE_SIZE + x;
    match depth {
        Depth::Eight => tile.get(i).copied().unwrap_or(0),
        Depth::Four => {
            let b = tile.get(i / 2).copied().unwrap_or(0);
            if i.is_multiple_of(2) { b & 0xF } else { b >> 4 }
        }
    }
}
