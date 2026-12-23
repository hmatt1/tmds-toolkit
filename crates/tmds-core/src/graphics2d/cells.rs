//! Cells: the `.NCER` files, pictures made of hardware objects (`docs/formats/graphics-2d.md` 2.5, 2.6).

use super::container::{Reader, all_used, blocks, expect, limit, wrong_blocks};
use super::{Depth, Graphics2dError};
use crate::bytes;

/// The DS has 128 objects per screen, so no cell can use more.
pub const MAX_CELL_OBJS: usize = 128;

/// Width and height in pixels by shape and size.
const OBJ_SIZES: [[(u8, u8); 4]; 3] = [
    [(8, 8), (16, 16), (32, 32), (64, 64)],
    [(16, 8), (32, 8), (32, 16), (64, 32)],
    [(8, 16), (8, 32), (16, 32), (32, 64)],
];

/// One hardware object: the DS's OBJ attributes 0-2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Obj {
    attributes: [u16; 3],
}

impl Obj {
    /// Refuses what no OBJ of the game uses and this module does not draw: rotation, scaling, blending, mosaic and the
    /// invalid shape 3.
    pub fn new(attributes: [u16; 3]) -> Result<Self, &'static str> {
        let [a0, a1, _] = attributes;
        if a0 >> 14 == 3 {
            Err("shape 3 is invalid")
        } else if a0 & 0x1F00 != 0 {
            Err("rotated, hidden, blended or mosaic objects are not supported")
        } else if a1 & 0x0E00 != 0 {
            Err("unused attribute bits are set")
        } else {
            Ok(Self { attributes })
        }
    }

    pub fn attributes(&self) -> [u16; 3] {
        self.attributes
    }

    /// Left edge, relative to the sprite's position: -256..=255.
    pub fn x(&self) -> i32 {
        let x = i32::from(self.attributes[1] & 0x1FF);
        if x >= 256 { x - 512 } else { x }
    }

    /// Top edge, relative to the sprite's position: -128..=127.
    pub fn y(&self) -> i32 {
        let y = i32::from(self.attributes[0] & 0xFF);
        if y >= 128 { y - 256 } else { y }
    }

    /// Width and height in pixels.
    pub fn size(&self) -> (u8, u8) {
        let shape = usize::from(self.attributes[0] >> 14);
        let size = usize::from(self.attributes[1] >> 14);
        // `new` refuses shape 3.
        OBJ_SIZES.get(shape).map_or((0, 0), |s| s[size])
    }

    pub fn depth(&self) -> Depth {
        if self.attributes[0] & 0x2000 != 0 {
            Depth::Eight
        } else {
            Depth::Four
        }
    }

    pub fn flip_x(&self) -> bool {
        self.attributes[1] & 0x1000 != 0
    }

    pub fn flip_y(&self) -> bool {
        self.attributes[1] & 0x2000 != 0
    }

    /// The first tile, in the bank's units, counted from the start of the cell's own tiles.
    pub fn tile(&self) -> u16 {
        self.attributes[2] & 0x3FF
    }

    /// The file's priority. The game replaces it with the sprite's own.
    pub fn priority(&self) -> u8 {
        (self.attributes[2] >> 10 & 3) as u8
    }

    /// The colour row of a 4-bit object.
    pub fn row(&self) -> u8 {
        (self.attributes[2] >> 12) as u8
    }
}

/// A cell's box as the file gives it: the extent of its visible pixels, the maximum included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub min_x: i16,
    pub min_y: i16,
    pub max_x: i16,
    pub max_y: i16,
}

/// One picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    attributes: u16,
    bounds: Bounds,
    objs: Vec<Obj>,
    tiles: (u32, u32),
}

impl Cell {
    /// The file's cell attributes. The game does not read them.
    pub fn attributes(&self) -> u16 {
        self.attributes
    }

    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// The objects, **the first in front**.
    pub fn objs(&self) -> &[Obj] {
        &self.objs
    }

    /// Offset and size in bytes of this cell's tiles in the character file. Tile numbers count from there.
    pub fn tile_range(&self) -> (u32, u32) {
        self.tiles
    }
}

/// All cells of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellBank {
    cells: Vec<Cell>,
    mapping: u32,
    label: Vec<u8>,
}

impl CellBank {
    /// Parses an `.NCER` file. Objects must follow one another in the order of the cells, as in every file of the
    /// ROM, so their number is bounded by the file's size.
    pub fn parse(file: &[u8]) -> Result<Self, Graphics2dError> {
        let what = ".NCER";
        let found = blocks(file, what, *b"RECN", 0x0100)?;
        let (data, label) = match found.as_slice() {
            [(b"KBEC", d), (b"LBAL", l), (b"TXEU", u)] => {
                expect("UEXT size", u.len() as u64, 4)?;
                expect("UEXT", bytes::u32_at(u, 0).unwrap_or(0), 0)?;
                (*d, *l)
            }
            _ => return Err(wrong_blocks(what, &found, "KBEC LBAL TXEU")),
        };
        let r = Reader { what: "CEBK", data };
        let count = usize::from(r.u16(0)?);
        expect("CEBK flags", r.u16(2)?, 1)?;
        expect("cell offset", r.u32(4)?, 24)?;
        let mapping = r.u32(8)?;
        if mapping > 3 {
            return Err(limit("CEBK mapping", mapping, 3u32));
        }
        let transfer = bytes::usize_from(r.u32(12)?);
        expect("CEBK strings", r.u32(16)?, 0)?;
        expect("CEBK user data", r.u32(20)?, 0)?;

        // Checked before allocating: the cells, then the transfer table, which the game always reads.
        r.slice(24, 16 * count)?;
        let objs_at = 24 + 16 * count;
        let table = Reader {
            what: "CEBK transfer table",
            data: r.slice(transfer, data.len().saturating_sub(transfer))?,
        };
        let largest = table.u32(0)?;
        expect("transfer table offset", table.u32(4)?, 8)?;
        all_used("CEBK transfer table", 8 + 8 * count, table.data.len())?;

        let mut cells = Vec::with_capacity(count);
        let mut next = 0usize;
        for i in 0..count {
            let at = 24 + 16 * i;
            let n = usize::from(r.u16(at)?);
            if n > MAX_CELL_OBJS {
                return Err(limit("OBJs in a cell", n as u64, MAX_CELL_OBJS as u64));
            }
            expect(
                "offset of a cell's OBJs",
                u64::from(r.u32(at + 4)?),
                next as u64,
            )?;
            let raw = r.slice(objs_at + next, 6 * n)?;
            next += 6 * n;
            let objs = raw
                .as_chunks::<6>()
                .0
                .iter()
                .enumerate()
                .map(|(obj, b)| {
                    let a = [0, 2, 4].map(|k| u16::from_le_bytes([b[k], b[k + 1]]));
                    Obj::new(a).map_err(|reason| Graphics2dError::Obj {
                        cell: i,
                        obj,
                        reason,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let tiles = (table.u32(8 + 8 * i)?, table.u32(12 + 8 * i)?);
            if tiles.1 > largest {
                return Err(limit("tile bytes of a cell", tiles.1, largest));
            }
            cells.push(Cell {
                attributes: r.u16(at + 2)?,
                bounds: Bounds {
                    max_x: r.i16(at + 8)?,
                    max_y: r.i16(at + 10)?,
                    min_x: r.i16(at + 12)?,
                    min_y: r.i16(at + 14)?,
                },
                objs,
                tiles,
            });
        }
        let end = objs_at + next;
        if transfer != end.next_multiple_of(4) {
            return Err(Graphics2dError::Unexpected {
                what: "transfer table",
                found: transfer as u64,
                expected: end.next_multiple_of(4) as u64,
            });
        }
        r.padding(end, transfer, 0)?;
        let found = cells.iter().map(|c| c.tiles.1).max().unwrap_or(0);
        expect("largest tile bytes of a cell", largest, found)?;
        Ok(Self {
            cells,
            mapping,
            label: label.to_vec(),
        })
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    pub fn cell(&self, i: usize) -> Result<&Cell, Graphics2dError> {
        self.cells.get(i).ok_or(Graphics2dError::Cell {
            cell: i,
            count: self.cells.len(),
        })
    }

    /// Bytes per step of a tile number: 32, or 256 in five files (2.6).
    pub fn tile_unit_bytes(&self) -> usize {
        32 << self.mapping
    }

    /// The `LABL` block: the name of the file's one animation. Unused.
    pub fn label(&self) -> &[u8] {
        &self.label
    }
}
