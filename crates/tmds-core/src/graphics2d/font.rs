//! The five text fonts and the game's text layout (`docs/formats/graphics-2d.md` 5).
//!
//! Lengths are fx32 raw (4096 = one pixel), as in the game; the arithmetic wraps like the game's.

use super::Graphics2dError;
use crate::lua::{self, Evaluated, TableId, Value};
use crate::vfs::Vfs;

/// `loadFonts` reads the fonts from here.
pub const FONTS_PATH: &str = "Scripts/config/ui.luac";
/// The script's fonts, in the game's order.
pub const FONT_NAMES: [&str; 5] = ["font20", "font28", "font32", "font40", "font48"];
/// Glyphs in a font: their numbers are bytes, and 255 stands for "none".
pub const MAX_GLYPHS: usize = 255;
/// Longest text laid out. The game's own are far shorter.
pub const MAX_TEXT_BYTES: usize = 4096;
/// A width that no text reaches: no wrapping.
pub const NO_WRAP: i32 = 1 << 30;

const NO_GLYPH: u8 = 0xFF;
const SPACE: u8 = b' ';
/// What the game draws for a character without a glyph.
const FALLBACK: u8 = b'1';
/// The small letters besides a-z that `upperCaseOnly` replaces: a, e, i, o and u with grave, acute, circumflex and
/// diaeresis.
const ACCENTED: [u8; 20] = [
    0xE0, 0xE1, 0xE2, 0xE4, 0xE8, 0xE9, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xF2, 0xF3, 0xF4, 0xF6,
    0xF9, 0xFA, 0xFB, 0xFC,
];

/// One font: metrics and which cell shows which character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    name: &'static str,
    resource: String,
    line_height_raw: i32,
    upper_case_only: bool,
    /// The advance of each byte in pixels: the listed width + 1, but the space's as it is.
    advances: [u8; 256],
    cells: [u8; 256],
    glyphs: Vec<u8>,
}

/// Horizontal alignment of each line around the x given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HAlign {
    #[default]
    Left,
    Centre,
    Right,
}

/// Vertical alignment of the lines around the y given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    /// y is the first baseline.
    #[default]
    FirstLine,
    /// The block is moved down by a line height less half its height.
    Centre,
    /// y is the last baseline.
    LastLine,
}

/// Where a text goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextBox {
    pub x_raw: i32,
    /// A baseline, not the top.
    pub y_raw: i32,
    /// Lines longer than this wrap ([`NO_WRAP`] for none).
    pub width_raw: i32,
    pub h_align: HAlign,
    pub v_align: VAlign,
}

impl Default for TextBox {
    fn default() -> Self {
        Self {
            x_raw: 0,
            y_raw: 0,
            width_raw: NO_WRAP,
            h_align: HAlign::Left,
            v_align: VAlign::FirstLine,
        }
    }
}

/// A glyph of a laid out text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedGlyph {
    pub cell: u8,
    pub x_raw: i32,
    pub y_raw: i32,
}

/// A laid out text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLayout {
    /// In reading order. Spaces and line feeds have none.
    pub glyphs: Vec<PlacedGlyph>,
    /// The widest line, with the gap after its last glyph.
    pub width_raw: i32,
    /// Line height times lines.
    pub height_raw: i32,
}

/// A whole number of pixels as fx32 raw.
fn px(v: u8) -> i32 {
    i32::from(v) << 12
}

impl Font {
    /// Builds a font as `loadFonts` and `Font::Font` do, from the script's values: `glyphs` lists each character with
    /// its width, and a glyph's cell is its place in the list.
    pub fn new(
        name: &'static str,
        resource: &str,
        line_height_raw: i32,
        space_width_raw: i32,
        upper_case_only: bool,
        glyphs: &[(u8, u8)],
    ) -> Result<Self, Graphics2dError> {
        if glyphs.len() > MAX_GLYPHS {
            return Err(super::container::limit(
                "glyphs in a font",
                glyphs.len() as u64,
                MAX_GLYPHS as u64,
            ));
        }
        let mut advances = [1u8; 256];
        let mut cells = [NO_GLYPH; 256];
        for (cell, (ch, width)) in (0u8..).zip(glyphs) {
            advances[usize::from(*ch)] = width.wrapping_add(1);
            cells[usize::from(*ch)] = cell;
        }
        advances[usize::from(SPACE)] = (space_width_raw >> 12) as u8;
        if upper_case_only {
            for small in (b'a'..=b'z').chain(ACCENTED) {
                let large = usize::from(small - 0x20);
                advances[usize::from(small)] = advances[large];
                cells[usize::from(small)] = cells[large];
            }
        }
        Ok(Self {
            name,
            resource: resource.to_owned(),
            line_height_raw,
            upper_case_only,
            advances,
            cells,
            glyphs: glyphs.iter().map(|g| g.0).collect(),
        })
    }

    /// The script's name, e.g. `font28`.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The sprite file with the glyphs, e.g. `Fonts/Cell/Font28`. It is also the id of its catalogue entry, but for
    /// the case ([`super::images`]).
    pub fn resource(&self) -> &str {
        &self.resource
    }

    pub fn line_height_raw(&self) -> i32 {
        self.line_height_raw
    }

    pub fn is_upper_case_only(&self) -> bool {
        self.upper_case_only
    }

    /// The characters with a glyph (Latin-1 bytes) in the order of their cells.
    pub fn glyphs(&self) -> &[u8] {
        &self.glyphs
    }

    /// The cell that shows a character; `None` when the font has none, which the game draws as `1`.
    pub fn cell(&self, ch: u8) -> Option<u8> {
        Some(self.cells[usize::from(ch)]).filter(|c| *c != NO_GLYPH)
    }

    /// A typed text in the game's bytes, and what this font cannot show of it.
    pub fn encode(&self, text: &str) -> EncodedText {
        let mut unsupported = Vec::new();
        for c in typed_chars(text) {
            let known = matches!(c, ' ' | '\n') || self.cell(latin1_byte(c)).is_some();
            if !known && !unsupported.contains(&c) {
                unsupported.push(c);
            }
        }
        EncodedText {
            bytes: encode_latin1(text),
            unsupported,
        }
    }

    /// How far a character moves the next one, in pixels.
    pub fn advance(&self, ch: u8) -> u8 {
        self.advances[usize::from(ch)]
    }

    /// `getTextWidth`: the width of a text on one line.
    pub fn text_width_raw(&self, text: &[u8]) -> i32 {
        c_str(text).iter().fold(0i32, |w, &ch| {
            let shown = match self.cell(ch) {
                Some(_) => ch,
                None if ch == SPACE => ch,
                None if ch == b'\n' => return w,
                None => FALLBACK,
            };
            w.wrapping_add(px(self.advance(shown)))
        })
    }

    /// `layoutText`: places a text's glyphs. The text is Latin-1 ([`encode_latin1`]) and ends at a NUL.
    pub fn layout(&self, text: &[u8], at: &TextBox) -> Result<TextLayout, Graphics2dError> {
        let text = c_str(text);
        if text.len() > MAX_TEXT_BYTES {
            return Err(Graphics2dError::TextTooLong { len: text.len() });
        }
        // The text as signed positions, with the NUL the game finds at its end.
        let byte = |i: i64| -> u8 {
            usize::try_from(i)
                .ok()
                .and_then(|i| text.get(i))
                .copied()
                .unwrap_or(0)
        };
        let mut l = Lines {
            glyphs: vec![
                PlacedGlyph {
                    cell: 0,
                    x_raw: 0,
                    y_raw: 0,
                };
                text.len()
            ],
            at: *at,
            widest: 0,
            line_glyph: 0,
        };
        let right = at.width_raw.wrapping_add(at.x_raw);
        let (mut x, mut y) = (at.x_raw, at.y_raw);
        // The number of glyphs placed, and where the current line's text begins.
        let (mut count, mut line_start) = (0i64, 0i64);

        for i in 0..text.len() as i64 {
            let ch = byte(i);
            let mut line_ends = false;
            let shown = match self.cell(ch) {
                Some(cell) => Some((ch, cell)),
                None if ch == b'\n' => {
                    line_ends = true;
                    None
                }
                None if ch == SPACE => {
                    x = x.wrapping_add(px(self.advance(SPACE)));
                    None
                }
                // A font without a `1` leaves the character out.
                None => self.cell(FALLBACK).map(|cell| (FALLBACK, cell)),
            };
            if let Some((ch, cell)) = shown {
                l.put(count, Some(cell), x, y);
                x = x.wrapping_add(px(self.advance(ch)));
            }

            // Text and glyphs from here on move to the next line, `carried` wide in the old one.
            let (mut from, mut first_glyph, mut carried) = (i, count, 0i32);
            if x > right {
                line_ends = true;
                let drawn = |ch: u8| px(self.advance(self.cell(ch).map_or(FALLBACK, |_| ch)));
                while from >= line_start && !matches!(byte(from), SPACE | b'\n') {
                    carried = carried.wrapping_add(drawn(byte(from)));
                    from -= 1;
                }
                if from < line_start {
                    // No gap in the line: cut the word before this character.
                    from = i;
                    first_glyph = count;
                    carried = drawn(ch);
                } else {
                    first_glyph = count - (i - from) + 1;
                    if matches!(ch, SPACE | b'\n') {
                        first_glyph -= 1;
                    }
                }
                while byte(from) == SPACE {
                    from += 1;
                    carried = carried.wrapping_add(px(self.advance(SPACE)));
                }
            }
            if line_ends {
                let width = x.wrapping_sub(at.x_raw).wrapping_sub(carried);
                l.end_line(width, first_glyph);
                line_start = i;
                x = at.x_raw;
                y = y.wrapping_add(self.line_height_raw);
                // The carried text again, each character by its own advance: 1 pixel for a line feed and for one
                // without a glyph. A line feed takes a glyph's turn here, which the next glyph then overwrites or,
                // for a word wider than the line right after a line feed, shifts the word by one (5.2).
                for (glyph, j) in (first_glyph..).zip(from..=i) {
                    l.put(glyph, None, x, y);
                    x = x.wrapping_add(px(self.advance(byte(j))));
                }
            }
            if shown.is_some() {
                count += 1;
            }
        }
        l.glyphs.truncate(usize::try_from(count).unwrap_or(0));
        let placed = l.glyphs.len() as i64;
        l.end_line(x.wrapping_sub(at.x_raw), placed);

        let height = self.line_height_raw.wrapping_add(y.wrapping_sub(at.y_raw));
        let shift = match at.v_align {
            VAlign::FirstLine => 0,
            VAlign::Centre => (height.wrapping_neg() / 2).wrapping_add(self.line_height_raw),
            VAlign::LastLine => self.line_height_raw.wrapping_sub(height),
        };
        for g in &mut l.glyphs {
            g.y_raw = g.y_raw.wrapping_add(shift);
        }
        Ok(TextLayout {
            glyphs: l.glyphs,
            width_raw: l.widest,
            height_raw: height,
        })
    }
}

/// The glyphs of the layout under way.
struct Lines {
    glyphs: Vec<PlacedGlyph>,
    at: TextBox,
    widest: i32,
    /// The first glyph of the line that is not finished.
    line_glyph: i64,
}

impl Lines {
    /// Moves glyph `i`, and sets its cell if given. The game would write past its array where this does nothing.
    fn put(&mut self, i: i64, cell: Option<u8>, x_raw: i32, y_raw: i32) {
        if let Some(g) = usize::try_from(i).ok().and_then(|i| self.glyphs.get_mut(i)) {
            g.cell = cell.unwrap_or(g.cell);
            (g.x_raw, g.y_raw) = (x_raw, y_raw);
        }
    }

    /// Aligns the line's glyphs, up to `end`, for its width.
    fn end_line(&mut self, width: i32, end: i64) {
        self.widest = self.widest.max(width);
        let shift = match self.at.h_align {
            HAlign::Left => 0,
            HAlign::Centre => width.wrapping_neg() / 2,
            HAlign::Right => width.wrapping_neg(),
        };
        if shift != 0 {
            let index = |i: i64| usize::try_from(i).unwrap_or(0).min(self.glyphs.len());
            let (from, to) = (index(self.line_glyph), index(end));
            for g in self.glyphs.get_mut(from..to).unwrap_or_default() {
                g.x_raw = g.x_raw.wrapping_add(shift);
            }
        }
        self.line_glyph = end;
    }
}

/// The bytes before the first NUL.
fn c_str(text: &[u8]) -> &[u8] {
    text.split(|b| *b == 0).next().unwrap_or(text)
}

/// Stands for a character outside Latin-1: none of the game's fonts has a glyph for it.
const NOT_THERE: u8 = 0x7F;

/// A character in Latin-1. A NUL would end the text, so it is treated as one that is not there.
fn latin1_byte(c: char) -> u8 {
    match u8::try_from(u32::from(c)) {
        Ok(0) | Err(_) => NOT_THERE,
        Ok(b) => b,
    }
}

/// The characters of a typed text, with one line feed per line end whatever the system writes.
fn typed_chars(text: &str) -> impl Iterator<Item = char> {
    let mut before = '\0';
    text.chars().filter_map(move |c| {
        let second = before == '\r' && c == '\n';
        before = c;
        (!second).then_some(if c == '\r' { '\n' } else { c })
    })
}

/// A typed text as the game's Latin-1 bytes. A character outside Latin-1 becomes one no font has a glyph for, which the
/// game draws as `1`: [`Font::encode`] tells which those are. Every kind of line end becomes a line feed.
pub fn encode_latin1(text: &str) -> Vec<u8> {
    typed_chars(text).map(latin1_byte).collect()
}

/// A typed text for [`Font::layout`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedText {
    /// As [`encode_latin1`] makes them.
    pub bytes: Vec<u8>,
    /// The characters the font has no glyph for, each once, in the order of the text. Each is drawn as `1`, so "€5" looks
    /// like "15".
    pub unsupported: Vec<char>,
}

/// The five fonts of `config/ui`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSet {
    fonts: Vec<Font>,
}

impl FontSet {
    pub fn from_vfs(vfs: &Vfs<'_>) -> Result<Self, Graphics2dError> {
        let bytes = vfs
            .read_path(FONTS_PATH)
            .map_err(|source| Graphics2dError::Vfs {
                path: FONTS_PATH.to_owned(),
                source,
            })?;
        Self::from_chunk(&bytes)
    }

    /// From the bytes of the compiled script.
    pub fn from_chunk(chunk: &[u8]) -> Result<Self, Graphics2dError> {
        let err = |source| Graphics2dError::Lua {
            path: FONTS_PATH.to_owned(),
            source,
        };
        let ev = lua::evaluate(&lua::Chunk::parse(chunk).map_err(err)?).map_err(err)?;
        let fonts = FONT_NAMES
            .into_iter()
            .map(|name| {
                read_font(&ev, name).map_err(|reason| Graphics2dError::Font {
                    font: format!("{FONTS_PATH}: {name}"),
                    reason,
                })?
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { fonts })
    }

    /// In the game's order: the number the game's code uses is the position.
    pub fn fonts(&self) -> &[Font] {
        &self.fonts
    }

    /// By the script's name.
    pub fn get(&self, name: &str) -> Option<&Font> {
        self.fonts.iter().find(|f| f.name == name)
    }
}

/// Reads one font. The outer error is about the script, the inner one about the font's values.
fn read_font(ev: &Evaluated, name: &'static str) -> Result<Result<Font, Graphics2dError>, String> {
    let Some(Value::Table(font)) = ev.global(name.as_bytes()) else {
        return Err("not a table".to_owned());
    };
    let field = |key: &str| -> Value {
        ev.entries(font)
            .find(|(k, _)| matches!(k, Value::String(s) if ev.str(*s) == key.as_bytes()))
            .map_or(Value::Nil, |(_, v)| v)
    };
    let number = |key: &str| match field(key) {
        Value::Number(n) => Ok(n),
        other => Err(format!("{key} is a {}", other.type_name())),
    };
    let Value::String(resource) = field("resource") else {
        return Err("resource is not a string".to_owned());
    };
    let resource = ev.str(resource);
    if resource.len() > 64 || !resource.iter().all(u8::is_ascii_graphic) {
        return Err("resource is not a plain name".to_owned());
    }
    let upper = match field("upperCaseOnly") {
        Value::Boolean(b) => b,
        Value::Nil => false,
        other => return Err(format!("upperCaseOnly is a {}", other.type_name())),
    };
    let Value::Table(glyphs) = field("glyphs") else {
        return Err("glyphs is not a table".to_owned());
    };
    let list = ev
        .entries(glyphs)
        .take(MAX_GLYPHS + 1)
        .map(|(_, v)| glyph(ev, v))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Font::new(
        name,
        &String::from_utf8_lossy(resource),
        number("height")?,
        number("spaceWidth")?,
        upper,
        &list,
    ))
}

/// A list entry: {character, width}.
fn glyph(ev: &Evaluated, v: Value) -> Result<(u8, u8), String> {
    let Value::Table(t) = v else {
        return Err(format!("a glyph is a {}", v.type_name()));
    };
    let at = |t: TableId, i: i32| {
        ev.entries(t)
            .find(|(k, _)| *k == Value::Number(i << 12))
            .map_or(Value::Nil, |(_, v)| v)
    };
    let (Value::String(ch), Value::Number(width)) = (at(t, 1), at(t, 2)) else {
        return Err("a glyph is not {character, width}".to_owned());
    };
    let ch = ev.str(ch).first().copied().filter(|c| *c != 0);
    let width = u8::try_from(width >> 12).map_err(|_| "a glyph's width is not 0..255")?;
    Ok((ch.ok_or("a glyph without a character")?, width))
}
