//! Screens: the game's `.nsc` files, which say where each tile goes (`docs/formats/graphics-2d.md` 2.4).

use super::container::{Reader, all_used, blocks, expect, limit, wrong_blocks};
use super::{Depth, Graphics2dError};

/// Beyond this many tiles the game would read the `ESCR` block instead (`MapScreen::load`). No screen of the ROM has
/// more, and this decoder refuses them.
pub const MAX_SCREEN_TILES: usize = 0x400;

/// One place on a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenEntry(pub u16);

impl ScreenEntry {
    /// The tile's number in the character file.
    pub fn tile(self) -> usize {
        usize::from(self.0 & 0x3FF)
    }

    pub fn flip_x(self) -> bool {
        self.0 & 0x400 != 0
    }

    pub fn flip_y(self) -> bool {
        self.0 & 0x800 != 0
    }

    /// The colour row of a 4-bit tile. The game ignores it for 8-bit tiles.
    pub fn row(self) -> u8 {
        (self.0 >> 12) as u8
    }

    /// The same entry in the form of the `ESCR` block.
    fn extended(self) -> u32 {
        u32::from(self.0 & 0x3FF) | u32::from(self.0 >> 12) << 16 | u32::from(self.0 & 0xC00) << 16
    }
}

/// A screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    width: u16,
    height: u16,
    depth: Depth,
    entries: Vec<ScreenEntry>,
    marks: Vec<u8>,
    grid: [u8; 16],
    link: Vec<u8>,
}

/// Width and height, both within the limit together.
fn size(r: &Reader<'_>) -> Result<(u16, u16), Graphics2dError> {
    let (w, h) = (r.u32(0)?, r.u32(4)?);
    let tiles = u64::from(w) * u64::from(h);
    if tiles == 0 {
        return Err(Graphics2dError::Unexpected {
            what: "screen tiles",
            found: 0,
            expected: 1,
        });
    }
    if tiles > MAX_SCREEN_TILES as u64 {
        return Err(limit("screen tiles", tiles, MAX_SCREEN_TILES as u64));
    }
    // Both are at least 1, so each is at most the product.
    Ok((w as u16, h as u16))
}

impl Screen {
    /// Parses an `.nsc` file. The `ESCR` block must describe the same picture as `SCRN`.
    pub fn parse(file: &[u8]) -> Result<Self, Graphics2dError> {
        let what = ".nsc";
        let found = blocks(file, what, *b"NCSC", 0x0102)?;
        const KINDS: [&[u8; 4]; 7] = [
            b"SCRN", b"ESCR", b"CLRF", b"CLRC", b"GRID", b"LINK", b"CMNT",
        ];
        if found.len() != KINDS.len() || found.iter().zip(KINDS).any(|((k, _), want)| *k != want) {
            return Err(wrong_blocks(
                what,
                &found,
                "SCRN ESCR CLRF CLRC GRID LINK CMNT",
            ));
        }
        let reader = |i: usize, what: &'static str| Reader {
            what,
            data: found.get(i).map_or(&[], |b| b.1),
        };

        let scrn = reader(0, "SCRN");
        let (width, height) = size(&scrn)?;
        let tiles = usize::from(width) * usize::from(height);
        expect("SCRN's first extra word", scrn.u32(8)?, 0)?;
        let depth = match scrn.u32(12)? {
            0 => Depth::Four,
            1 => Depth::Eight,
            other => {
                return Err(Graphics2dError::Unexpected {
                    what: "SCRN's second extra word",
                    found: other.into(),
                    expected: 1,
                });
            }
        };
        let entries = scrn
            .slice(16, 2 * tiles)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| ScreenEntry(u16::from_le_bytes(*b)))
            .collect::<Vec<_>>();
        all_used("SCRN", 16 + 2 * tiles, scrn.data.len())?;

        let escr = reader(1, "ESCR");
        expect("ESCR width", escr.u32(0)?, width.into())?;
        expect("ESCR height", escr.u32(4)?, height.into())?;
        expect("ESCR's first extra word", escr.u32(8)?, 0)?;
        expect("ESCR's second extra word", escr.u32(12)?, 0)?;
        for (i, e) in entries.iter().enumerate() {
            expect("ESCR entry", escr.u32(16 + 4 * i)?, e.extended())?;
        }
        all_used("ESCR", 16 + 4 * tiles, escr.data.len())?;

        let clrf = reader(2, "CLRF");
        expect("CLRF width", clrf.u32(0)?, width.into())?;
        expect("CLRF height", clrf.u32(4)?, height.into())?;
        let marks = clrf.slice(8, tiles.div_ceil(8))?.to_vec();
        all_used("CLRF", 8 + marks.len(), clrf.data.len())?;

        for (i, name) in [(3, "CLRC"), (6, "CMNT")] {
            let r = reader(i, name);
            expect(name, r.u32(0)?, 0)?;
            all_used(name, 4, r.data.len())?;
        }

        let grid = reader(4, "GRID");
        all_used("GRID", 16, grid.data.len())?;

        // A path, zero-padded.
        let link = reader(5, "LINK");
        let end = link.data.iter().position(|b| *b == 0);
        let end = end.unwrap_or(link.data.len());
        link.padding(end, link.data.len(), 0)?;

        Ok(Self {
            width,
            height,
            depth,
            entries,
            marks,
            grid: grid.array(0)?,
            link: link.slice(0, end)?.to_vec(),
        })
    }

    /// Width in tiles.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Height in tiles.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// The depth of the tiles it was drawn with (the second extra word of `SCRN`).
    pub fn depth(&self) -> Depth {
        self.depth
    }

    /// Row by row, from the top left.
    pub fn entries(&self) -> &[ScreenEntry] {
        &self.entries
    }

    /// The `CLRF` block: one bit per tile, meaning unknown. The game does not read it.
    pub fn marks(&self) -> &[u8] {
        &self.marks
    }

    /// The `GRID` block: the drawing tool's grid. The game does not read it.
    pub fn grid(&self) -> &[u8; 16] {
        &self.grid
    }

    /// The `LINK` block: the path of the character file it was drawn with. The game does not read it.
    pub fn link(&self) -> String {
        crate::strings::latin1(&self.link)
    }

    /// The file name in [`Self::link`] without folder and extension.
    pub fn link_name(&self) -> String {
        let link = self.link();
        let file = link.rsplit(['\\', '/']).next().unwrap_or(&link);
        file.rsplit_once('.').map_or(file, |(n, _)| n).to_owned()
    }
}
