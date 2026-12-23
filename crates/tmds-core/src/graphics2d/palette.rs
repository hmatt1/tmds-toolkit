//! Palettes: the 256 colours of an `.NCLR` file (`docs/formats/graphics-2d.md` 2.3).

use super::container::{Reader, all_used, blocks, expect, limit, wrong_blocks};
use super::{Depth, Graphics2dError};

/// Colours in a palette: 256, or 16 rows of 16 for 4-bit tiles.
pub const COLOURS: usize = 256;

/// 256 colours of 5 bits each for red, green and blue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    depth: Depth,
    colours: [u16; COLOURS],
}

/// A 5-bit colour part as 8 bits.
pub fn widen(c: u16) -> u8 {
    let c = c & 31;
    (c << 3 | c >> 2) as u8
}

impl Palette {
    /// Parses an `.NCLR` file.
    pub fn parse(file: &[u8]) -> Result<Self, Graphics2dError> {
        let what = ".NCLR";
        let found = blocks(file, what, *b"RLCN", 0x0100)?;
        let data = match found.as_slice() {
            [(b"TTLP", d)] => *d,
            _ => return Err(wrong_blocks(what, &found, "TTLP")),
        };
        let r = Reader { what: "PLTT", data };
        let depth = Depth::from_code("palette format", r.u32(0)?)?;
        expect("extended palette flag", r.u32(4)?, 0)?;
        expect("palette size", r.u32(8)?, 2 * COLOURS as u32)?;
        expect("palette data offset", r.u32(12)?, 16)?;
        let mut colours = [0; COLOURS];
        for (i, c) in colours.iter_mut().enumerate() {
            *c = r.u16(16 + 2 * i)?;
        }
        all_used("PLTT", 16 + 2 * COLOURS, data.len())?;
        Ok(Self { depth, colours })
    }

    /// Colours without a file header (`download.plt`, the banner icon): at most 256, the rest is black.
    pub fn from_raw(depth: Depth, data: &[u8]) -> Result<Self, Graphics2dError> {
        let (pairs, rest) = data.as_chunks::<2>();
        expect("bytes after the last colour", rest.len() as u64, 0)?;
        if pairs.len() > COLOURS {
            return Err(limit("colours", pairs.len() as u64, COLOURS as u64));
        }
        let mut colours = [0; COLOURS];
        for (c, p) in colours.iter_mut().zip(pairs) {
            *c = u16::from_le_bytes(*p);
        }
        Ok(Self { depth, colours })
    }

    /// Grey levels, dark to light, for tiles whose palette nobody knows: 16 in every row, or 256.
    pub fn grey(depth: Depth) -> Self {
        let mut colours = [0; COLOURS];
        for (i, c) in colours.iter_mut().enumerate() {
            let level = match depth {
                Depth::Four => (i % 16) * 31 / 15,
                Depth::Eight => i * 31 / 255,
            } as u16;
            *c = level | level << 5 | level << 10;
        }
        Self { depth, colours }
    }

    /// The depth the file says it is for. It holds 256 colours either way.
    pub fn depth(&self) -> Depth {
        self.depth
    }

    /// The colours as stored: red in bits 0-4, green in 5-9, blue in 10-14.
    pub fn colours(&self) -> &[u16; COLOURS] {
        &self.colours
    }

    /// Colour `i` as 8-bit red, green and blue. Index 0 (of a row, for 4-bit tiles) is never shown: it is the
    /// transparent one, and its stored colour only a filler.
    pub fn rgb(&self, i: u8) -> [u8; 3] {
        let c = self.colours[usize::from(i)];
        [widen(c), widen(c >> 5), widen(c >> 10)]
    }
}
