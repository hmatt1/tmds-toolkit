//! Tiles, screens, cells and texts to RGBA (`docs/formats/graphics-2d.md` 2.3-2.6, 5).

use super::chars::pixel;
use super::{
    Cell, CellBank, Characters, Depth, Graphics2dError, Palette, Screen, TILE_SIZE, TextLayout,
};
use crate::bytes;

/// The largest image composed: 16 Mi pixels, 64 MiB.
pub const MAX_IMAGE_PIXELS: usize = 1 << 24;
/// The longest side of an image, so that it can be a texture.
pub const MAX_IMAGE_SIDE: u32 = 8192;
/// The most pixels of objects drawn for one image, hidden ones included: a few files could stack many objects in one
/// place. The ROM's largest sheet has a hundredth of it.
pub const MAX_OBJ_PIXELS: u64 = 1 << 25;

/// RGBA pixels, 4 bytes each, row by row from the top left. Alpha is 0 or 255.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Image {
    /// A transparent image. Fails before allocating when it would be too large.
    fn new(width: u64, height: u64) -> Result<Self, Graphics2dError> {
        if width.max(height) > u64::from(MAX_IMAGE_SIDE) {
            return Err(Graphics2dError::ImageTooLong { width, height });
        }
        let too_large = || Graphics2dError::ImageTooLarge { width, height };
        let pixels = width.checked_mul(height).ok_or_else(too_large)?;
        if pixels > MAX_IMAGE_PIXELS as u64 {
            return Err(too_large());
        }
        Ok(Self {
            width: u32::try_from(width).map_err(|_| too_large())?,
            height: u32::try_from(height).map_err(|_| too_large())?,
            rgba: vec![0; pixels as usize * 4],
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// `width x height x 4` bytes.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }

    /// The pixel at (x, y), `None` outside.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        bytes::array(&self.rgba, i)
    }

    /// Whether any pixel is transparent.
    pub fn has_transparency(&self) -> bool {
        self.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0)
    }

    /// The image over one colour.
    #[must_use]
    pub fn over(self, rgb: [u8; 3]) -> Self {
        self.over_with(|_, _| rgb)
    }

    /// The image over a grey checkerboard with fields of 8 pixels, the usual sign for "nothing here".
    #[must_use]
    pub fn over_checkerboard(self) -> Self {
        self.over_with(|x, y| {
            if (x / 8 + y / 8) % 2 == 0 {
                [0xCC; 3]
            } else {
                [0x99; 3]
            }
        })
    }

    fn over_with(mut self, back: impl Fn(usize, usize) -> [u8; 3]) -> Self {
        let width = (self.width as usize).max(1);
        for (i, p) in self.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if p[3] == 0 {
                let [r, g, b] = back(i % width, i / width);
                *p = [r, g, b, 255];
            }
        }
        self
    }

    /// Sets a pixel. Positions outside are cut off, as at the screen's edge.
    fn set(&mut self, x: i64, y: i64, rgb: [u8; 3]) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        if let Some(p) = self.rgba.get_mut(i..i + 4) {
            p.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }

    /// Draws a rectangle of tiles that follow one another, `size` in pixels. Index 0 is left out.
    fn draw_tiles(&mut self, at: (i64, i64), size: (usize, usize), t: &Tiles<'_>) {
        let tile_bytes = t.depth.tile_bytes();
        for y in 0..size.1 {
            for x in 0..size.0 {
                let sx = if t.flip_x { size.0 - 1 - x } else { x };
                let sy = if t.flip_y { size.1 - 1 - y } else { y };
                let tile = sy / TILE_SIZE * (size.0 / TILE_SIZE) + sx / TILE_SIZE;
                let tile = t.data.get(tile * tile_bytes..).unwrap_or(&[]);
                let c = pixel(tile, t.depth, sx % TILE_SIZE, sy % TILE_SIZE);
                if c != 0 {
                    let i = match t.depth {
                        Depth::Four => c | (t.row & 0xF) << 4,
                        Depth::Eight => c,
                    };
                    self.set(at.0 + x as i64, at.1 + y as i64, t.palette.rgb(i));
                }
            }
        }
    }
}

/// Tiles to draw, and how.
struct Tiles<'a> {
    data: &'a [u8],
    depth: Depth,
    row: u8,
    flip_x: bool,
    flip_y: bool,
    palette: &'a Palette,
}

/// A whole screen, as the DS shows it: 256 x 192 for every file of the ROM. For 8-bit tiles the entries' colour rows
/// are ignored, as by the game.
pub fn compose_screen(
    screen: &Screen,
    chars: &Characters,
    palette: &Palette,
) -> Result<Image, Graphics2dError> {
    if screen.depth() != chars.depth() {
        return Err(Graphics2dError::DepthMismatch { what: "screen" });
    }
    let width = usize::from(screen.width());
    let mut image = Image::new(
        (width * TILE_SIZE) as u64,
        u64::from(screen.height()) * TILE_SIZE as u64,
    )?;
    for (i, e) in screen.entries().iter().enumerate() {
        let at = (i % width * TILE_SIZE, i / width * TILE_SIZE);
        let tiles = Tiles {
            data: chars.tile(e.tile())?,
            depth: chars.depth(),
            row: e.row(),
            flip_x: e.flip_x(),
            flip_y: e.flip_y(),
            palette,
        };
        image.draw_tiles((at.0 as i64, at.1 as i64), (TILE_SIZE, TILE_SIZE), &tiles);
    }
    Ok(image)
}

/// The tiles in the order of the file, `width_tiles` in a row, in colour row `row` (4-bit only).
pub fn compose_tiles(
    chars: &Characters,
    palette: &Palette,
    width_tiles: usize,
    row: u8,
) -> Result<Image, Graphics2dError> {
    let count = chars.tile_count();
    let width = width_tiles.max(1);
    let mut image = Image::new(
        (width as u64).saturating_mul(TILE_SIZE as u64),
        (count.div_ceil(width) * TILE_SIZE) as u64,
    )?;
    for i in 0..count {
        let tiles = Tiles {
            data: chars.tile(i)?,
            depth: chars.depth(),
            row,
            flip_x: false,
            flip_y: false,
            palette,
        };
        let at = (i % width * TILE_SIZE, i / width * TILE_SIZE);
        image.draw_tiles((at.0 as i64, at.1 as i64), (TILE_SIZE, TILE_SIZE), &tiles);
    }
    Ok(image)
}

/// A rectangle in pixels, right and bottom not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Area {
    fn of(cell: &Cell) -> Option<Self> {
        let areas = cell.objs().iter().map(|o| {
            let (w, h) = o.size();
            let (x, y) = (i64::from(o.x()), i64::from(o.y()));
            Self {
                left: x,
                top: y,
                right: x + i64::from(w),
                bottom: y + i64::from(h),
            }
        });
        areas.reduce(Self::union)
    }

    fn union(self, o: Self) -> Self {
        Self {
            left: self.left.min(o.left),
            top: self.top.min(o.top),
            right: self.right.max(o.right),
            bottom: self.bottom.max(o.bottom),
        }
    }

    fn moved(self, x: i64, y: i64) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }

    fn width(self) -> u64 {
        (self.right - self.left).max(0) as u64
    }

    fn height(self) -> u64 {
        (self.bottom - self.top).max(0) as u64
    }
}

/// Adds the pixels of a cell's objects to those of the image so far.
fn count_pixels(total: &mut u64, cell: &Cell) -> Result<(), Graphics2dError> {
    for o in cell.objs() {
        let (w, h) = o.size();
        *total += u64::from(w) * u64::from(h);
    }
    if *total > MAX_OBJ_PIXELS {
        return Err(Graphics2dError::Limit {
            what: "pixels of objects in an image",
            found: *total,
            limit: MAX_OBJ_PIXELS,
        });
    }
    Ok(())
}

/// Draws a cell with its origin at `at`. The first OBJ ends up in front.
fn draw_cell(
    image: &mut Image,
    at: (i64, i64),
    bank: &CellBank,
    index: usize,
    chars: &Characters,
    palette: &Palette,
    row_offset: u8,
) -> Result<(), Graphics2dError> {
    let cell = bank.cell(index)?;
    let (offset, size) = cell.tile_range();
    let (offset, size) = (bytes::usize_from(offset), bytes::usize_from(size));
    let data =
        bytes::slice(chars.data(), offset, size).ok_or_else(|| Graphics2dError::CellTiles {
            cell: index,
            needed: offset.saturating_add(size),
            size: chars.data().len(),
        })?;
    for obj in cell.objs().iter().rev() {
        let (w, h) = obj.size();
        let (w, h) = (usize::from(w), usize::from(h));
        let start = usize::from(obj.tile()) * bank.tile_unit_bytes();
        let len = w * h * usize::from(obj.depth().bits()) / 8;
        let tiles = Tiles {
            data: bytes::slice(data, start, len).ok_or(Graphics2dError::CellTiles {
                cell: index,
                needed: start + len,
                size,
            })?,
            depth: obj.depth(),
            row: obj.row().wrapping_add(row_offset) & 0xF,
            flip_x: obj.flip_x(),
            flip_y: obj.flip_y(),
            palette,
        };
        let at = (at.0 + i64::from(obj.x()), at.1 + i64::from(obj.y()));
        image.draw_tiles(at, (w, h), &tiles);
    }
    Ok(())
}

/// A picture with the place of its top left corner relative to the sprite's position (or the text's origin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellImage {
    pub image: Image,
    pub left: i32,
    pub top: i32,
}

/// One cell, cut to the area of its objects (0 x 0 for a cell without any). `row_offset` is added to the colour row of
/// 4-bit objects, as the game does to recolour them (3.4); it changes nothing for 8-bit ones.
pub fn compose_cell(
    bank: &CellBank,
    index: usize,
    chars: &Characters,
    palette: &Palette,
    row_offset: u8,
) -> Result<CellImage, Graphics2dError> {
    let Some(area) = Area::of(bank.cell(index)?) else {
        return Ok(CellImage {
            image: Image::new(0, 0)?,
            left: 0,
            top: 0,
        });
    };
    let mut image = Image::new(area.width(), area.height())?;
    let at = (-area.left, -area.top);
    draw_cell(&mut image, at, bank, index, chars, palette, row_offset)?;
    Ok(CellImage {
        image,
        left: area.left as i32,
        top: area.top as i32,
    })
}

/// Where a cell is on a [`Sheet`], in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetCell {
    pub cell: usize,
    /// The field, the same size for every cell.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The sprite's position in it. For a glyph: the left end of the baseline.
    pub origin_x: i32,
    pub origin_y: i32,
}

/// All cells of a file in a grid, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub image: Image,
    pub cells: Vec<SheetCell>,
}

/// Every cell in a grid with 2 pixels between the fields, at most `max_width` pixels wide, or as wide as it takes to
/// stay within [`MAX_IMAGE_SIDE`] in height.
pub fn compose_sheet(
    bank: &CellBank,
    chars: &Characters,
    palette: &Palette,
    row_offset: u8,
    max_width: u32,
) -> Result<Sheet, Graphics2dError> {
    const GAP: u64 = 2;
    let count = bank.cells().len();
    // One field size for all, so that the origins line up (the baseline, for a font).
    let area = bank
        .cells()
        .iter()
        .filter_map(Area::of)
        .reduce(Area::union)
        .unwrap_or(Area {
            left: 0,
            top: 0,
            right: TILE_SIZE as i64,
            bottom: TILE_SIZE as i64,
        });
    let (w, h) = (area.width(), area.height());
    let mut pixels = 0;
    for cell in bank.cells() {
        count_pixels(&mut pixels, cell)?;
    }
    let most_rows = ((u64::from(MAX_IMAGE_SIDE) + GAP) / (h + GAP)).max(1);
    let columns = ((u64::from(max_width) + GAP) / (w + GAP))
        .max((count as u64).div_ceil(most_rows))
        .clamp(1, count.max(1) as u64);
    let rows = (count as u64).div_ceil(columns).max(1);
    let mut image = Image::new(columns * (w + GAP) - GAP, rows * (h + GAP) - GAP)?;
    let mut cells = Vec::with_capacity(count);
    for i in 0..count {
        let x = i as u64 % columns * (w + GAP);
        let y = i as u64 / columns * (h + GAP);
        let at = (x as i64 - area.left, y as i64 - area.top);
        draw_cell(&mut image, at, bank, i, chars, palette, row_offset)?;
        // All within the image, whose sides fit.
        cells.push(SheetCell {
            cell: i,
            x: x as u32,
            y: y as u32,
            width: w as u32,
            height: h as u32,
            origin_x: at.0 as i32,
            origin_y: at.1 as i32,
        });
    }
    Ok(Sheet { image, cells })
}

/// A laid out text, cut to the area of its glyphs. Where two glyphs overlap the earlier one is in front, because the
/// game draws sprites of the same depth in order. `row` picks the colours (5.3): 0 normal, 1 disabled.
pub fn compose_text(
    layout: &TextLayout,
    bank: &CellBank,
    chars: &Characters,
    palette: &Palette,
    row: u8,
) -> Result<CellImage, Graphics2dError> {
    let mut placed = Vec::with_capacity(layout.glyphs.len());
    let mut area: Option<Area> = None;
    let mut pixels = 0;
    for g in &layout.glyphs {
        let index = usize::from(g.cell);
        // The hardware takes whole pixels, rounded down.
        let at = (i64::from(g.x_raw >> 12), i64::from(g.y_raw >> 12));
        let cell = bank.cell(index)?;
        count_pixels(&mut pixels, cell)?;
        if let Some(a) = Area::of(cell) {
            let a = a.moved(at.0, at.1);
            area = Some(area.map_or(a, |b| b.union(a)));
            placed.push((index, at));
        }
    }
    let Some(area) = area else {
        return Ok(CellImage {
            image: Image::new(0, 0)?,
            left: 0,
            top: 0,
        });
    };
    let mut image = Image::new(area.width(), area.height())?;
    for (index, at) in placed.into_iter().rev() {
        let at = (at.0 - area.left, at.1 - area.top);
        draw_cell(&mut image, at, bank, index, chars, palette, row)?;
    }
    Ok(CellImage {
        image,
        left: area.left as i32,
        top: area.top as i32,
    })
}
